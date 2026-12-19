//! Portable receipt tables from the authenticated Rust-only named-table corpus.

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};
use toml_edit::DocumentMut;

pub(crate) const RECEIPT: &str = "sdk/python/bittensor/_transport/utils/receipt.py";
const POLICY: &str = "sdk/bittensor-core/src/policy/transaction.rs";
const ERRORS: &str = "sdk/python/bittensor/error_map.py";
const OUTPUT: &str = "crates/rtao-core-ext/src/ops/receipt_tables.rs";
const DISPATCH_OUTPUT: &str = "crates/rtao-core-ext/src/ops/dispatch_error_tables.rs";

fn format_source(source: &str) -> Result<String> {
    let mut child = Command::new("rustfmt")
        .args(["--edition", "2024", "--emit", "stdout"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .context("rustfmt stdin missing")?
        .write_all(source.as_bytes())?;
    let output = child.wait_with_output()?;
    ensure!(
        output.status.success(),
        "rustfmt rejected receipt tables: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?)
}

fn string(value: &Value) -> Result<&str> {
    value
        .as_str()
        .context("receipt table value is not a string")
}

pub(crate) fn policy_table(root: &Path, pins: &DocumentMut) -> Result<Value> {
    let source = fs::read(root.join("vendor/upstream/src").join(POLICY))?;
    let sha = hex::encode(Sha256::digest(&source));
    ensure!(
        pins["artifacts"][POLICY]["sha256"].as_str() == Some(sha.as_str()),
        "nested result policy SHA256 differs from pin"
    );
    let entries = policy_entries(std::str::from_utf8(&source)?)?;
    Ok(json!({
        "value": {"dict": entries},
        "expression": "Rust nested_result_field match",
        "derived": {"path": POLICY, "sha256": sha},
    }))
}

fn policy_entries(source: &str) -> Result<Vec<Value>> {
    use syn::{Expr, Item, Pat, Stmt, parse_quote};

    let parsed = syn::parse_file(source)?;
    let matcher = parsed
        .items
        .iter()
        .find_map(|item| match item {
            Item::Fn(function) if function.sig.ident == "nested_result_field" => Some(function),
            _ => None,
        })
        .context("missing nested_result_field policy")?;
    let [Stmt::Expr(Expr::Match(branches), None)] = matcher.block.stmts.as_slice() else {
        anyhow::bail!("nested result policy must consist of one match");
    };
    ensure!(
        *branches.expr == parse_quote!((module, name)),
        "nested result policy match input changed"
    );
    let (fallback, arms) = branches
        .arms
        .split_last()
        .context("nested result policy is empty")?;
    ensure!(
        matches!(fallback.pat, Pat::Wild(_))
            && fallback.guard.is_none()
            && *fallback.body == parse_quote!(None),
        "nested result policy fallback changed"
    );
    let mut entries = Vec::new();
    for arm in arms {
        ensure!(arm.guard.is_none(), "nested result policy arm has a guard");
        let Expr::Call(value) = &*arm.body else {
            anyhow::bail!("nested result arm must return Some")
        };
        ensure!(
            *value.func == parse_quote!(Some) && value.args.len() == 1,
            "nested result arm must return one field"
        );
        let Some(Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(field),
            ..
        })) = value.args.first()
        else {
            anyhow::bail!("nested result field must be a string literal");
        };
        for pattern in alternatives(&arm.pat) {
            let Pat::Tuple(pair) = pattern else {
                anyhow::bail!("nested result arm must match a tuple")
            };
            ensure!(
                pair.elems.len() == 2,
                "nested result arm must match two fields"
            );
            let module = pattern_string(&pair.elems[0])?;
            for event in alternatives(&pair.elems[1]) {
                entries.push(json!([{"tuple":[module,pattern_string(event)?]},field.value()]));
            }
        }
    }
    ensure!(
        !entries.is_empty(),
        "nested result policy contains no recognized events"
    );
    Ok(entries)
}

fn alternatives(pattern: &syn::Pat) -> Vec<&syn::Pat> {
    match pattern {
        syn::Pat::Or(choices) => choices.cases.iter().collect(),
        other => vec![other],
    }
}

fn pattern_string(pattern: &syn::Pat) -> Result<String> {
    match pattern {
        syn::Pat::Lit(syn::ExprLit {
            lit: syn::Lit::Str(value),
            ..
        }) => Ok(value.value()),
        _ => anyhow::bail!("nested result pattern must be a string literal"),
    }
}

fn authenticated<'a>(
    root: &Path,
    pins: &DocumentMut,
    tables: &'a Value,
    path: &str,
) -> Result<(&'a Value, String)> {
    let source = fs::read(root.join("vendor/upstream/src").join(path))?;
    let sha = hex::encode(Sha256::digest(&source));
    ensure!(
        pins["artifacts"][path]["sha256"].as_str() == Some(sha.as_str()),
        "receipt extraction source SHA256 differs from pin: {path}"
    );
    let module = &tables["tables"][path];
    ensure!(
        module["provenance"]["commit"].as_str() == pins["parity"]["commit"].as_str(),
        "receipt table commit differs from pin"
    );
    ensure!(
        module["provenance"]["path"].as_str() == Some(path),
        "receipt table path differs from source"
    );
    Ok((module, sha))
}

pub(crate) fn extract_at(root: &Path, check: bool) -> Result<()> {
    // The caller runs resolved::extract_at first, authenticating the complete
    // corpus against its Python AST inputs before this rendering step.
    let pins = fs::read_to_string(root.join("upstream.toml"))?.parse::<DocumentMut>()?;
    let tables: Value = serde_json::from_slice(&fs::read(
        root.join("vendor/upstream/extracted/named_tables.json"),
    )?)?;
    let (receipt, receipt_sha) = authenticated(root, &pins, &tables, RECEIPT)?;
    let (errors, errors_sha) = authenticated(root, &pins, &tables, ERRORS)?;
    let header = format!(
        "// @generated by cargo xtask extract; do not edit.\n// Python receipt source SHA256 {receipt_sha}.\n// Python error-map source SHA256 {errors_sha}.\n// Upstream commit {}.\n\n",
        pins["parity"]["commit"]
            .as_str()
            .context("parity commit missing")?
    );
    let mut output = header.clone();
    output.push_str("/// Python's ordered nested dispatch-result event fields.\npub(super) const NESTED_RESULT_EVENTS: &[(&str, &str, &str)] = &[\n");
    let entries = receipt["values"]["_NESTED_RESULT_EVENTS"]["value"]["dict"]
        .as_array()
        .context("nested receipt table missing; run resolved extraction first")?;
    ensure!(!entries.is_empty(), "nested receipt table is empty");
    let mut seen = BTreeSet::new();
    for entry in entries {
        let tuple = entry[0]["tuple"]
            .as_array()
            .context("nested event key is not a tuple")?;
        ensure!(tuple.len() == 2, "nested event key tuple differs");
        let module = string(&tuple[0])?;
        let event = string(&tuple[1])?;
        let field = string(&entry[1])?;
        ensure!(seen.insert((module, event)), "duplicate nested event key");
        output.push_str(&format!("    ({module:?}, {event:?}, {field:?}),\n"));
    }
    output.push_str("];\n");
    let receipt_output = format_source(&output)?;
    let mut output = header;
    output.push_str("/// Exact Python system-dispatch descriptions.\npub(super) const DISPATCH_ERROR_DOCS: &[(&str, &str)] = &[\n");
    let entries = errors["values"]["DISPATCH_ERRORS"]["value"]["dict"]
        .as_array()
        .context("dispatch error table is missing")?;
    let mut seen = BTreeSet::new();
    for entry in entries {
        let name = string(&entry[0])?;
        let tuple = entry[1]["tuple"]
            .as_array()
            .context("dispatch error row is not a tuple")?;
        ensure!(tuple.len() == 2, "dispatch error row tuple differs");
        let docs = string(&tuple[1])?;
        ensure!(seen.insert(name), "duplicate dispatch error name");
        output.push_str(&format!("    ({name:?}, {docs:?}),\n"));
    }
    output.push_str("];\n");
    let output = format_source(&output)?;
    for (relative, output) in [(OUTPUT, receipt_output), (DISPATCH_OUTPUT, output)] {
        let path = root.join(relative);
        if check {
            ensure!(
                fs::read_to_string(path)? == output,
                "portable table {relative} is stale; run cargo xtask extract"
            );
        } else if fs::read_to_string(&path).ok().as_deref() != Some(output.as_str()) {
            fs::write(path, output)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_policy_expands_match_alternatives_and_refuses_guarded_arms() -> Result<()> {
        let source = r#"
            fn nested_result_field(module: &str, name: &str) -> Option<&'static str> {
                match (module, name) {
                    ("Sudo", "Sudid" | "SudoAsDone") => Some("sudo_result"),
                    ("Proxy", "ProxyExecuted") | ("Multisig", "MultisigExecuted") => Some("result"),
                    _ => None,
                }
            }
        "#;
        assert_eq!(
            policy_entries(source)?,
            vec![
                json!([{"tuple": ["Sudo", "Sudid"]}, "sudo_result"]),
                json!([{"tuple": ["Sudo", "SudoAsDone"]}, "sudo_result"]),
                json!([{"tuple": ["Proxy", "ProxyExecuted"]}, "result"]),
                json!([{"tuple": ["Multisig", "MultisigExecuted"]}, "result"]),
            ]
        );
        assert!(
            policy_entries(&source.replace("=> Some(\"result\")", "if false => Some(\"result\")"))
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn portable_receipt_tables_match_authenticated_named_corpus() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .context("workspace root missing")?;
        extract_at(root, true)
    }
}
