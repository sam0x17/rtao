// Derived from RaoFoundation/subtensor sdk/python/tests/harness/samples.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
//! Static resolution for Python tables whose values are not plain literals.

use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{Context, Result, bail, ensure};
use frame_metadata::{RuntimeMetadata, RuntimeMetadataPrefixed};
use parity_scale_codec::DecodeAll;
use rustpython_parser::{
    Parse,
    ast::{self, Ranged},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use toml_edit::DocumentMut;

#[path = "extract_catalog.rs"]
mod catalog;

#[path = "extract_chain.rs"]
mod chain;

#[path = "extract_env_vars.rs"]
mod env_vars;

#[path = "extract_read_params.rs"]
mod read_params;

#[path = "extract_read_hits.rs"]
mod read_hits;

#[path = "extract_pool_rpc.rs"]
mod pool_rpc;
#[path = "extract_specs.rs"]
mod specs;

#[path = "extract_py_tables.rs"]
mod py_tables;

#[path = "extract_precompiles.rs"]
mod precompiles;

#[path = "extract_legacy_runtime_api.rs"]
mod legacy_runtime_api;

#[path = "extract_root_claim_fixtures.rs"]
mod root_claim_fixtures;

#[path = "extract_rpc_test_fixtures.rs"]
mod rpc_test_fixtures;

#[path = "extract_null_pruning_test_fixtures.rs"]
mod null_pruning_test_fixtures;

#[path = "extract_descriptions.rs"]
mod descriptions;

#[path = "extract_hyperparams.rs"]
mod hyperparams;

#[path = "extract_owner_map.rs"]
mod owner_map;

use super::{
    Literal, MAX_ALLOCATION_UNITS, MAX_CONTAINER_ITEMS, MAX_DEPTH, MAX_SOURCE_BYTES, binary,
    constant, equal_key, git_blob, insert_entry, line, spend, unique_hashable,
};

const SETTINGS: &str = "sdk/python/bittensor/settings.py";
const RPC: &str = "sdk/python/bittensor/_transport/rpc.py";
const LENDING_ADMIN: &str = "sdk/python/bittensor/intents/lending_admin.py";
const LENDING_RANGE_HELP: &str = "bittensor.intents.lending_admin._range_help";
const SETTINGS_NAMES: &[&str] = &[
    "SS58_FORMAT",
    "TAO_SYMBOL",
    "ALPHA_SYMBOL",
    "RAO_PER_TAO",
    "U16_MAX",
    "BLOCKTIME",
    "DEFAULT_ERA_PERIOD",
    "MEV_SHIELD_ERA_PERIOD",
    "GLOBAL_MAX_SUBNET_COUNT",
    "NETWORKS",
    "DEFAULT_NETWORK",
    "FINNEY_GENESIS_HASH",
    "VAULT_GUIDE_URL",
    "FALLBACK_ENDPOINTS",
    "ARCHIVE_ENDPOINTS",
    "DOCS_URL",
    "EXPLORER_EXTRINSIC_URLS",
    "EXPLORER_ACCOUNT_URLS",
    "EXPLORER_BLOCK_URLS",
    "EXPLORER_SUBNET_URLS",
];
const RPC_NAMES: &[&str] = &[
    "_STATE_DISCARDED_NEEDLE",
    "_POLICY_RPC_ERROR_CODES",
    "_POLICY_RPC_METADATA_KEYS",
    "_POLICY_RPC_ERROR_MESSAGES",
    "_HANDSHAKE_TIMEOUT",
    "_NON_IDEMPOTENT_METHODS",
    "_SUBSCRIPTION_QUEUE_MAXSIZE",
    "_CLOSED_IDS_REMEMBERED",
    "_MAX_EARLY_BUFFERS",
    "RpcSession.__init__.fallback_urls",
    "RpcSession.__init__.retry_forever",
    "RpcSession.__init__.max_retries",
    "RpcSession.__init__.response_timeout",
    "RpcSession.__init__.connect_factory",
];
const NAMED_TABLES: &[(&str, &[&str])] = &[
    (precompiles::SOURCE, precompiles::NAMES),
    (rpc_test_fixtures::SOURCE, rpc_test_fixtures::NAMES),
    (
        null_pruning_test_fixtures::SOURCE,
        null_pruning_test_fixtures::NAMES,
    ),
    ("sdk/python/bittensor/_generated/errors.py", &["ERRORS"]),
    (
        "sdk/python/bittensor/_transport/utils/receipt.py",
        &["_NESTED_RESULT_EVENTS"],
    ),
    (
        "sdk/python/bittensor/_transport/runtime.py",
        &[
            "_V15_VERSION_HEX",
            "_V15_MISSING_NEEDLE",
            "_DISK_MAGIC",
            "_DISK_FORMAT_VERSION",
            "_DISK_CACHE_MAX_FILES",
        ],
    ),
    (
        "sdk/python/bittensor/error_map.py",
        &[
            "NAME_TO_CODE",
            "CUSTOM_TRANSACTION_ERRORS",
            "INVALID_TRANSACTION_ERRORS",
            "DISPATCH_ERRORS",
        ],
    ),
    (
        "sdk/python/bittensor/result.py",
        &[
            "_CUSTOM_ERROR_RE",
            "_WATCH_STATUS_RE",
            "_WATCH_STATUS_NAMES",
            "REMEDIATION",
            "EXPLANATIONS",
            "_SUBSTRING_FALLBACK",
            "_NAME_HELP_OVERRIDES",
            "_HELP_OVERRIDES",
        ],
    ),
    (
        "sdk/python/bittensor/executor.py",
        &[
            "_TRANSIENT_SUBSTRINGS",
            "_SHIELDED_POLL_ATTEMPTS_PER_BLOCK",
            "_SHIELDED_FINALITY_RPC_RETRIES",
        ],
    ),
    // v488 moved the carrier bound out of executor.py (which imports it).
    (
        "sdk/python/bittensor/_transport/extrinsics.py",
        &["MAX_SHIELDED_CIPHERTEXT_BYTES"],
    ),
    ("sdk/python/bittensor/multisig.py", &["_FEE_ALLOWANCE_RAO"]),
    (
        "sdk/python/bittensor/hyperparams.py",
        &[
            "RATIO_TYPE_DENOMINATORS",
            "KINDS",
            "FIXED128_ONE",
            "_FRACTION_DENOMINATOR",
            "SHORT_MAX",
            "HYPERPARAMS",
            "STORAGE_ITEMS",
            "_IDENT_KINDS",
            "_IDENT_CODEC",
            "_KIND_CODEC",
        ],
    ),
    (
        "sdk/python/bittensor/intents/hyperparameters.py",
        &["OWNER_HYPERPARAMETERS", "_ALPHA_PAIR"],
    ),
    ("sdk/python/bittensor/intents/proxy.py", &["PROXY_TYPES"]),
    (
        "sdk/python/bittensor/intents/_money.py",
        &["_FALLBACK_AMOUNT_UNITS", "_IDENT_UNITS"],
    ),
    (
        "sdk/python/bittensor/fee_filters.py",
        &["COLDKEY_PAYS_FEE_CALLS", "COLDKEY_FEE_WARNING"],
    ),
    (
        "sdk/python/bittensor/evm/networks.py",
        &["EVM_NETWORKS", "_WS_TO_LABEL"],
    ),
    (
        "sdk/python/bittensor/config.py",
        &[
            "DEFAULT_CONFIG_PATH",
            "DEFAULT_PROXIES_PATH",
            "DEFAULT_ADDRESSES_PATH",
            "DEFAULT_MULTISIGS_PATH",
            "DEFAULT_MULTISIG_CACHE_PATH",
            "DEFAULT_SUBNET_NAMES_PATH",
            "DEFAULT_TOKEN_SYMBOLS_PATH",
            "SUBNET_NAMES_TTL_SECONDS",
            "TOKEN_SYMBOLS_TTL_SECONDS",
            "SETTABLE",
        ],
    ),
    (
        "sdk/python/bittensor/basket_index_data.py",
        &[
            "EPOCH_BLOCK",
            "SAMPLE_STEP",
            "GENERATED_BLOCK",
            "INDEX",
            "TR_INDEX",
            "BASELINES",
        ],
    ),
    (
        "sdk/python/codegen/check.py",
        &["COVERED_PALLETS", "RAW_ONLY"],
    ),
    (
        "sdk/python/tests/harness/samples.py",
        &[
            "ALICE",
            "ALICE_HOT",
            "BOB",
            "BOB_HOT",
            "INTENT_SAMPLES",
            "READ_SAMPLES",
        ],
    ),
    (
        "sdk/python/tests/harness/fake_substrate.py",
        &[
            "DEFAULT_STORAGE",
            "DEFAULT_CONSTANTS",
            "DEFAULT_RUNTIME",
            "GENESIS_HASH",
        ],
    ),
];

#[derive(Clone)]
enum Binding {
    Value(Literal),
    Module(String),
    Symbol(String),
    Namespace(BTreeMap<String, Self>),
    Constructor(Vec<(String, Option<Literal>)>),
    Refused(String),
}

type Bindings = BTreeMap<String, Binding>;

impl Binding {
    fn units(&self, depth: usize) -> Result<usize> {
        ensure!(depth < MAX_DEPTH, "resolved binding exceeds depth limit");
        let units = match self {
            Self::Value(value) => value.allocation_units(depth)?,
            Self::Module(name) | Self::Symbol(name) | Self::Refused(name) => {
                64usize.saturating_add(name.len())
            }
            Self::Namespace(values) => {
                values.iter().try_fold(64usize, |units, (name, value)| {
                    Ok::<_, anyhow::Error>(
                        units
                            .saturating_add(name.len())
                            .saturating_add(value.units(depth + 1)?),
                    )
                })?
            }
            Self::Constructor(fields) => {
                fields.iter().try_fold(64usize, |units, (name, value)| {
                    Ok::<_, anyhow::Error>(
                        units.saturating_add(name.len()).saturating_add(
                            value
                                .as_ref()
                                .map(|value| value.allocation_units(depth + 1))
                                .transpose()?
                                .unwrap_or(0),
                        ),
                    )
                })?
            }
        };
        ensure!(
            units <= MAX_ALLOCATION_UNITS,
            "resolved binding exceeds allocation limit"
        );
        Ok(units)
    }
}

fn clone_binding(binding: &Binding, budget: &Cell<usize>) -> Result<Binding> {
    spend(budget, binding.units(0)?)?;
    Ok(binding.clone())
}

/// sp_core.py's import-time helper (v489): resolves a backend function newer
/// than some installable cores, or a stand-in that raises when called.
const CORE_HELPER: &str = "_core_helper";
/// SHA-256 of the reviewed `_core_helper` definition span (v489): it reads
/// `getattr(_backend, name, None)` and otherwise builds a raising stand-in;
/// it writes nothing to the backend or `Keypair`.
const CORE_HELPER_SHA256: &str = "8203d0b15235ded9aa6d3a07b1e01791b163b1d245d19a82a9d56b961f83ad90";

/// The name `NAME` of a module-level `_core_helper("NAME")` call in sp_core.py.
fn core_helper_call<'a>(path: &str, class_body: bool, value: &'a ast::Expr) -> Option<&'a str> {
    let ast::Expr::Call(call) = value else {
        return None;
    };
    if class_body
        || path != "sdk/python/bittensor/sp_core.py"
        || !matches!(&*call.func, ast::Expr::Name(name) if name.id.as_str() == CORE_HELPER)
        || !call.keywords.is_empty()
    {
        return None;
    }
    match call.args.as_slice() {
        [ast::Expr::Constant(constant)] => match &constant.value {
            ast::Constant::Str(name) => Some(name.as_str()),
            _ => None,
        },
        _ => None,
    }
}

// The samples producer is a deliberately small static adapter. In these three
// modules only imports and inert declarations may run before addresses are
// extracted. Reject new executable forms rather than guessing their effects on
// the imported native class, including effects hidden behind symbolic aliases.
fn sample_producer_static_surface(path: &str, source: &str, suite: &[ast::Stmt]) -> Result<()> {
    fn expression(value: &ast::Expr, depth: usize) -> Result<()> {
        ensure!(
            depth < MAX_DEPTH,
            "sample producer expression nesting exceeds bound"
        );
        match value {
            ast::Expr::Constant(_) | ast::Expr::Name(_) => Ok(()),
            ast::Expr::Attribute(attribute) => {
                if let ast::Expr::Call(call) = &*attribute.value {
                    ensure!(
                        attribute.attr.as_str() == "ss58_address"
                            && call_path(&call.func).as_deref() == Some("Keypair.create_from_uri")
                            && call.args.len() == 1
                            && call.keywords.is_empty()
                            && matches!(&call.args[0], ast::Expr::Constant(value)
                                if matches!(&value.value, ast::Constant::Str(uri)
                                    if matches!(uri.as_str(), "//Alice" | "//Alice//hot" | "//Bob" | "//Bob//hot"))),
                        "sample producer executes an unsupported constructor expression"
                    );
                    Ok(())
                } else {
                    expression(&attribute.value, depth + 1)
                }
            }
            ast::Expr::List(value) => sequence(&value.elts, depth + 1),
            ast::Expr::Tuple(value) => sequence(&value.elts, depth + 1),
            ast::Expr::Starred(value) => expression(&value.value, depth + 1),
            ast::Expr::Set(value) => sequence(&value.elts, depth + 1),
            ast::Expr::Dict(value) => {
                // A `**` expansion has no key; its value is checked below
                // like any other value (v488 samples expand a sample entry).
                for key in value.keys.iter().flatten() {
                    expression(key, depth + 1)?;
                }
                sequence(&value.values, depth + 1)
            }
            // `TABLE["key"]` reads an earlier inert declaration.
            ast::Expr::Subscript(value) => {
                ensure!(
                    matches!(&*value.value, ast::Expr::Name(_))
                        && matches!(&*value.slice, ast::Expr::Constant(key)
                            if matches!(&key.value, ast::Constant::Str(_))),
                    "sample producer reads an unsupported subscript"
                );
                Ok(())
            }
            ast::Expr::BinOp(_) | ast::Expr::UnaryOp(_) => literal_arithmetic(value, depth + 1),
            ast::Expr::Call(call)
                if matches!(call_path(&call.func).as_deref(), Some("min" | "max")) =>
            {
                literal_arithmetic(value, depth + 1)
            }
            _ => bail!("sample producer executes an unsupported expression"),
        }
    }
    fn sequence(values: &[ast::Expr], depth: usize) -> Result<()> {
        for value in values {
            expression(value, depth)?;
        }
        Ok(())
    }
    fn literal_arithmetic(value: &ast::Expr, depth: usize) -> Result<()> {
        ensure!(
            depth < MAX_DEPTH,
            "sample producer arithmetic nesting exceeds bound"
        );
        match value {
            // A name reads an earlier inert declaration; it executes nothing.
            ast::Expr::Constant(_) | ast::Expr::Name(_) => Ok(()),
            ast::Expr::BinOp(value) => {
                literal_arithmetic(&value.left, depth + 1)?;
                literal_arithmetic(&value.right, depth + 1)
            }
            ast::Expr::UnaryOp(value) => literal_arithmetic(&value.operand, depth + 1),
            // The builtins min/max over arithmetic operands are pure; the
            // module may not rebind either name (see `callback_dependency`).
            ast::Expr::Call(call)
                if matches!(call_path(&call.func).as_deref(), Some("min" | "max"))
                    && call.args.len() >= 2
                    && call.keywords.is_empty() =>
            {
                for argument in &call.args {
                    literal_arithmetic(argument, depth + 1)?;
                }
                Ok(())
            }
            _ => bail!("sample producer arithmetic must use literal operands"),
        }
    }
    fn defaults(arguments: &ast::Arguments) -> Result<()> {
        for argument in arguments
            .posonlyargs
            .iter()
            .chain(&arguments.args)
            .chain(&arguments.kwonlyargs)
        {
            if let Some(value) = &argument.default {
                expression(value, 0)?;
            }
        }
        Ok(())
    }
    fn aliases(names: &[ast::Alias]) -> String {
        names
            .iter()
            .map(|name| match &name.asname {
                Some(alias) => format!("{}={alias}", name.name),
                None => name.name.to_string(),
            })
            .collect::<Vec<_>>()
            .join(",")
    }
    fn callback_dependency(path: &str, class_body: bool, name: &str) -> Result<()> {
        ensure!(
            class_body || !matches!(name, "min" | "max"),
            "sample producer arithmetic builtin shadowed"
        );
        ensure!(
            path != "sdk/python/bittensor/keyfiles.py"
                || class_body
                || !matches!(name, "AttributeError" | "getattr"),
            "sample producer import callback dependency shadowed"
        );
        Ok(())
    }
    // The walk threads its reviewed-state counters explicitly (D-163 added
    // the core helper flag) rather than hiding them in a context type.
    #[allow(clippy::too_many_arguments)]
    fn body(
        path: &str,
        source: &str,
        statements: &[ast::Stmt],
        keypair_exports: &mut usize,
        imports: &mut Vec<String>,
        core_helper: &mut bool,
        class_body: bool,
        depth: usize,
    ) -> Result<()> {
        ensure!(
            depth < MAX_DEPTH,
            "sample producer declaration nesting exceeds bound"
        );
        let mut declarations = false;
        for statement in statements {
            match statement {
                ast::Stmt::Import(import) if !class_body => {
                    ensure!(
                        !declarations,
                        "sample producer imports must precede declarations"
                    );
                    imports.push(format!("import:{}", aliases(&import.names)));
                }
                ast::Stmt::ImportFrom(import) if !class_body => {
                    ensure!(
                        !declarations,
                        "sample producer imports must precede declarations"
                    );
                    imports.push(format!(
                        "from:{}:{}:{}",
                        import.level.map_or(0, |level| level.to_usize()),
                        import.module.as_ref().map_or("", |module| module.as_str()),
                        aliases(&import.names)
                    ));
                }
                ast::Stmt::Assign(assign) => {
                    declarations = true;
                    ensure!(
                        !class_body,
                        "sample producer class value declarations require review"
                    );
                    for target in &assign.targets {
                        // `TABLE["key"] = value` stores into an earlier
                        // module table (v488 samples); the name rules below
                        // apply to that table.
                        let target = match target {
                            ast::Expr::Subscript(subscript)
                                if matches!(&*subscript.slice, ast::Expr::Constant(key)
                                    if matches!(&key.value, ast::Constant::Str(_))) =>
                            {
                                &*subscript.value
                            }
                            target => target,
                        };
                        let ast::Expr::Name(name) = target else {
                            bail!("sample producer writes an unsupported assignment target")
                        };
                        callback_dependency(path, class_body, name.id.as_str())?;
                        ensure!(
                            class_body
                                || !name.id.as_str().starts_with("__")
                                || !name.id.as_str().ends_with("__")
                                || name.id.as_str() == "__all__",
                            "sample producer module callback binding changed"
                        );
                        ensure!(
                            name.id.as_str() != "_backend",
                            "sample producer backend binding changed"
                        );
                        ensure!(
                            name.id.as_str() != CORE_HELPER,
                            "sample producer core helper binding changed"
                        );
                        if name.id.as_str() == "Keypair" {
                            ensure!(
                                path == "sdk/python/bittensor/sp_core.py"
                                    && !class_body
                                    && *keypair_exports == 0
                                    && call_path(&assign.value).as_deref()
                                        == Some("_backend.Keypair"),
                                "sample producer Keypair export changed"
                            );
                            *keypair_exports += 1;
                        }
                    }
                    if let Some(helper) = core_helper_call(path, class_body, &assign.value) {
                        // sp_core.py (v489): `NAME = _core_helper("NAME")`
                        // calls the reviewed helper below, which only reads
                        // the backend with getattr and may return a stub.
                        ensure!(
                            *core_helper,
                            "sample producer calls the core helper before its reviewed definition"
                        );
                        ensure!(
                            matches!(assign.targets.as_slice(), [ast::Expr::Name(target)]
                                if target.id.as_str() == helper),
                            "sample producer core helper binds another name"
                        );
                    } else {
                        expression(&assign.value, 0)?;
                    }
                }
                ast::Stmt::AnnAssign(assign) => {
                    declarations = true;
                    ensure!(
                        !class_body,
                        "sample producer class value declarations require review"
                    );
                    if let ast::Expr::Name(name) = &*assign.target {
                        callback_dependency(path, class_body, name.id.as_str())?;
                    }
                    ensure!(
                        matches!(&*assign.target, ast::Expr::Name(_)),
                        "sample producer writes an unsupported annotated target"
                    );
                    ensure!(
                        class_body
                            || !matches!(&*assign.target, ast::Expr::Name(name) if name.id.as_str().starts_with("__") && name.id.as_str().ends_with("__") && name.id.as_str() != "__all__"),
                        "sample producer module callback binding changed"
                    );
                    ensure!(
                        !matches!(&*assign.target, ast::Expr::Name(name) if matches!(name.id.as_str(), "Keypair" | "_backend")),
                        "sample producer constructor binding changed"
                    );
                    if let Some(value) = &assign.value {
                        expression(value, 0)?;
                    }
                }
                ast::Stmt::FunctionDef(function) => {
                    declarations = true;
                    callback_dependency(path, class_body, function.name.as_str())?;
                    ensure!(
                        !class_body
                            || !function.name.as_str().starts_with("__")
                            || !function.name.as_str().ends_with("__")
                            || matches!(function.name.as_str(), "__init__" | "__repr__"),
                        "sample producer class callback changed"
                    );
                    ensure!(
                        !matches!(function.name.as_str(), "Keypair" | "_backend"),
                        "sample producer constructor function shadowed"
                    );
                    ensure!(
                        function.decorator_list.is_empty() && function.type_params.is_empty(),
                        "sample producer function decorators require review"
                    );
                    if !class_body
                        && function.name.as_str().starts_with("__")
                        && function.name.as_str().ends_with("__")
                    {
                        let text = source
                            .get(
                                function.range().start().to_usize()
                                    ..function.range().end().to_usize(),
                            )
                            .context("sample producer module callback span")?;
                        ensure!(
                            path == "sdk/python/bittensor/keyfiles.py"
                                && function.name.as_str() == "__getattr__"
                                && format!("{:x}", Sha256::digest(text.as_bytes()))
                                    == "0ec9544796c87b43d5002ace0376da5f46543be3a374ea9a5194fcbd922d4afc",
                            "sample producer module import callback changed"
                        );
                    }
                    if !class_body && function.name.as_str() == CORE_HELPER {
                        let text = source
                            .get(
                                function.range().start().to_usize()
                                    ..function.range().end().to_usize(),
                            )
                            .context("sample producer core helper span")?;
                        ensure!(
                            path == "sdk/python/bittensor/sp_core.py"
                                && !*core_helper
                                && format!("{:x}", Sha256::digest(text.as_bytes()))
                                    == CORE_HELPER_SHA256,
                            "sample producer core helper changed"
                        );
                        *core_helper = true;
                    }
                    defaults(&function.args)?;
                    // Function bodies are not executed by defining the module.
                    // The reviewed module import callback above is the exception.
                    // A later explicit opaque call is outside this static surface.
                }
                ast::Stmt::AsyncFunctionDef(function) => {
                    declarations = true;
                    callback_dependency(path, class_body, function.name.as_str())?;
                    ensure!(
                        !class_body
                            || !function.name.as_str().starts_with("__")
                            || !function.name.as_str().ends_with("__")
                            || matches!(function.name.as_str(), "__init__" | "__repr__"),
                        "sample producer class callback changed"
                    );
                    ensure!(
                        class_body
                            || !function.name.as_str().starts_with("__")
                            || !function.name.as_str().ends_with("__"),
                        "sample producer module callback changed"
                    );
                    ensure!(
                        !matches!(function.name.as_str(), "Keypair" | "_backend"),
                        "sample producer constructor function shadowed"
                    );
                    ensure!(
                        function.decorator_list.is_empty() && function.type_params.is_empty(),
                        "sample producer function decorators require review"
                    );
                    defaults(&function.args)?;
                }
                ast::Stmt::ClassDef(class) => {
                    declarations = true;
                    callback_dependency(path, class_body, class.name.as_str())?;
                    ensure!(
                        path == "sdk/python/bittensor/keyfiles.py"
                            && !class_body
                            && class.name.as_str() == "Keyfile",
                        "sample producer extra class requires review"
                    );
                    ensure!(
                        class_body
                            || !class.name.as_str().starts_with("__")
                            || !class.name.as_str().ends_with("__"),
                        "sample producer module callback class changed"
                    );
                    ensure!(
                        !matches!(class.name.as_str(), "Keypair" | "_backend"),
                        "sample producer constructor class shadowed"
                    );
                    ensure!(
                        class.decorator_list.is_empty()
                            && class.bases.is_empty()
                            && class.keywords.is_empty()
                            && class.type_params.is_empty(),
                        "sample producer class construction requires review"
                    );
                    body(
                        path,
                        source,
                        &class.body,
                        keypair_exports,
                        imports,
                        core_helper,
                        true,
                        depth + 1,
                    )?;
                }
                ast::Stmt::Expr(value) if matches!(&*value.value, ast::Expr::Constant(value) if matches!(&value.value, ast::Constant::Str(_))) =>
                    {}
                // `TABLE.update(<inert expression>)` on a module table (v488
                // samples). The resolver merges it or refuses the table.
                ast::Stmt::Expr(value)
                    if !class_body
                        && matches!(&*value.value, ast::Expr::Call(call)
                            if call.args.len() == 1
                                && call.keywords.is_empty()
                                && matches!(&*call.func, ast::Expr::Attribute(method)
                                    if method.attr.as_str() == "update"
                                        && matches!(&*method.value, ast::Expr::Name(_)))) =>
                {
                    declarations = true;
                    let ast::Expr::Call(call) = &*value.value else {
                        bail!("sample producer update changed while checking")
                    };
                    let ast::Expr::Attribute(method) = &*call.func else {
                        bail!("sample producer update changed while checking")
                    };
                    let ast::Expr::Name(name) = &*method.value else {
                        bail!("sample producer update changed while checking")
                    };
                    callback_dependency(path, class_body, name.id.as_str())?;
                    ensure!(
                        !matches!(name.id.as_str(), "Keypair" | "_backend" | "__all__")
                            && !(name.id.as_str().starts_with("__")
                                && name.id.as_str().ends_with("__")),
                        "sample producer updates an unsupported binding"
                    );
                    expression(&call.args[0], 0)?;
                }
                // sp_core.py (v488): backend constants assigned inside a try
                // whose only handler re-raises AttributeError as ImportError.
                ast::Stmt::Try(block)
                    if !class_body
                        && path == "sdk/python/bittensor/sp_core.py"
                        && block.orelse.is_empty()
                        && block.finalbody.is_empty()
                        && block.handlers.len() == 1 =>
                {
                    let ast::ExceptHandler::ExceptHandler(handler) = &block.handlers[0];
                    ensure!(
                        handler
                            .type_
                            .as_deref()
                            .and_then(expression_path)
                            .as_deref()
                            == Some("AttributeError")
                            && !handler.body.is_empty()
                            && handler
                                .body
                                .iter()
                                .all(|statement| matches!(statement, ast::Stmt::Raise(_))),
                        "sample producer exception handler requires review"
                    );
                    ensure!(
                        block.body.iter().all(|statement| matches!(statement,
                            ast::Stmt::Assign(assign) if assign.targets.len() == 1
                                && matches!(&*assign.value, ast::Expr::Attribute(attribute)
                                    if matches!(&*attribute.value, ast::Expr::Name(base) if base.id.as_str() == "_backend")))),
                        "sample producer guarded block requires review"
                    );
                    body(
                        path,
                        source,
                        &block.body,
                        keypair_exports,
                        imports,
                        core_helper,
                        class_body,
                        depth + 1,
                    )?;
                    declarations = true;
                }
                ast::Stmt::Pass(_) => {}
                _ => bail!("sample producer executes an unsupported statement"),
            }
        }
        Ok(())
    }

    let expected: &[&str] = match path {
        "sdk/python/tests/harness/samples.py" => &[
            "from:0:__future__:annotations",
            "from:0:types:SimpleNamespace",
            "from:0:bittensor.keyfiles:Keypair",
        ],
        // v488 adds the standard-library errno, tempfile and typing.Callable,
        // used only inside Keyfile's write methods.
        "sdk/python/bittensor/keyfiles.py" => &[
            "from:0:__future__:annotations",
            "import:errno",
            "import:os",
            "import:sys",
            "import:tempfile",
            "from:0:pathlib:Path",
            "from:0:typing:Callable",
            "from:1:_live:pause_live_display",
            "from:1:masked_input:masked_input",
            "from:1:sp_core:KeyfileError,Keypair,WrongPasswordError,decrypt_keyfile_data,deserialize_keypair_from_keyfile_data,encrypt_keyfile_data,get_password_from_environment,keyfile_data_is_encrypted,save_password_to_environment,serialized_keypair_to_keyfile_data",
        ],
        "sdk/python/bittensor/sp_core.py" => &[
            "from:0:__future__:annotations",
            "import:bittensor_core=_backend",
        ],
        _ => bail!("unreviewed sample producer module {path}"),
    };
    ensure!(
        suite
            .iter()
            .filter(|statement| matches!(statement, ast::Stmt::ClassDef(_)))
            .count()
            == usize::from(path == "sdk/python/bittensor/keyfiles.py"),
        "sample producer class declaration count changed"
    );
    let mut imports = Vec::new();
    let mut keypair_exports = 0;
    body(
        path,
        source,
        suite,
        &mut keypair_exports,
        &mut imports,
        &mut false,
        false,
        0,
    )
    .with_context(|| format!("{path}: sample producer static surface"))?;
    ensure!(
        imports
            .iter()
            .map(String::as_str)
            .eq(expected.iter().copied()),
        "{path}: sample producer imports changed"
    );
    ensure!(
        keypair_exports == usize::from(path == "sdk/python/bittensor/sp_core.py"),
        "{path}: sample producer Keypair export count changed"
    );
    Ok(())
}

/// The refusal reason of an accepted opaque backend constant table.
const OPAQUE_BACKEND_TABLE: &str = "opaque backend constant table";

const INTENT_MONEY: &str = "sdk/python/bittensor/intents/_money.py";
const UNBOUNDED_SENTINEL_CLASS: &str = concat!(
    "class _Unbounded:\n",
    "    \"\"\"Sentinel spend: an amount the SDK can't cheaply bound before execution.\"\"\"\n\n",
    "    def __repr__(self) -> str:\n",
    "        return \"UNBOUNDED\"",
);

const SAMPLE_CORE: &str = "sdk/python/bittensor/sp_core.py";
// The v508 module still re-exports the native Keypair. Its new import-time
// work consists of reading a literal policy catalog, building profile tables
// from it, and computing fixed curve constants. The policy adapter checks
// that a native function exists without calling it on import.
const V508_SAMPLE_CORE_SHA256: &str =
    "bb88ae14f29d532438b0c4b148b7cf3300801c61ab4e9f02ed6850c28f453fef";
const SAMPLE_POLICY_ADAPTER: &str = "sdk/python/bittensor/_policy.py";
const SAMPLE_POLICY_CATALOG: &str = "sdk/python/bittensor/_policy_catalog.py";
// Reviewed (adapter, catalog) pairs. v509 updates the minimum-core diagnostic
// and the lending policy data. v602 updates the diagnostic again and adds
// basket redemption to two literal policy lists. v604 raises the minimum in
// the diagnostic and lists allow_coldkey_swap_from in the catalog.
const SAMPLE_POLICY_IMPORT_SHA256: [[&str; 2]; 4] = [
    [
        "fc8c6c60e0b42b45ba977fe1492614bdd742c6d0337989d780ab12ca154ffc36",
        "2149780e6b5c9d6b7d2a0d0950f971e0a5beb0c0facdc2b2c5e9b24c47f78c96",
    ],
    [
        "49376f154d08c281c4677d1620ecdce883f8de87d7452f6c77e1ca7c88aee85a",
        "2d349adb63a69b5268eb67c0ad09264606b598561bd9629581dc258587b813db",
    ],
    [
        "b456a4ec26385b1429bfa9aef8d1c718991651b33ee5771ba84aa54e3a5d8f1f",
        "af9d4451df47a49f6ad76b06da96befaead132b7ca73feb5a15ae332023f0cdf",
    ],
    [
        "42de5fd024d1559c6b42119be178db98f32af9a6db771e9cd56e27f0c47b0db2",
        "f3ef308d126d4235a602298b84e11b3a3c5b162e228464e0d8f88208a53890a6",
    ],
];

fn decimal_with_grouping(decimal: &str) -> String {
    let mut result = String::new();
    if decimal.starts_with('-') {
        result.push('-');
    }
    let digits = decimal.trim_start_matches('-');
    for (offset, digit) in digits.bytes().enumerate() {
        if offset > 0 && (digits.len() - offset).is_multiple_of(3) {
            result.push(',');
        }
        result.push(char::from(digit));
    }
    result
}

fn reviewed_v508_sample_core(path: &str, source: &str) -> bool {
    path == SAMPLE_CORE
        && format!("{:x}", Sha256::digest(source.as_bytes())) == V508_SAMPLE_CORE_SHA256
}

fn v508_opaque_initializer(target: &ast::Expr, path: &str, source: &str) -> bool {
    matches!(target, ast::Expr::Name(name) if matches!(name.id.as_str(),
        "_PROFILES" | "CLASSICAL_HASHED_CRYPTO_TYPES" | "MLDSA_CRYPTO_TYPES"
        | "FALCON512_CRYPTO_TYPES" | "FALCON1024_CRYPTO_TYPES" | "FALCON_CRYPTO_TYPES"
        | "PQ_CRYPTO_TYPES" | "FIXED_PQ_CRYPTO_TYPES" | "HASHED_CRYPTO_TYPES"
        | "REGISTERED_CRYPTO_TYPES" | "PQ_PROFILES" | "_CURVE25519_SQRT_M1" | "_CURVE25519_D"
    )) && reviewed_v508_sample_core(path, source)
}

struct Module {
    bindings: Bindings,
    locations: BTreeMap<String, (usize, usize)>,
    aliases: BTreeMap<String, String>,
    derived: BTreeMap<String, Value>,
    escaped: BTreeMap<String, BTreeSet<String>>,
}

/// Each input is authenticated against the imported git tree before parsing.
struct Resolver<'a> {
    root: &'a Path,
    tree: BTreeMap<String, String>,
    modules: BTreeMap<String, Module>,
    loading: BTreeSet<String>,
    budget: Cell<usize>,
    surface: Option<DescriptorSurface>,
    sample_producer_mode: bool,
    #[cfg(test)]
    sources: BTreeMap<String, String>,
}

type DescriptorSurface = (
    BTreeMap<(String, String), String>,
    BTreeSet<(String, String)>,
);

fn effects(expr: &ast::Expr, bindings: &Bindings) -> Result<BTreeSet<String>> {
    let mut changed = BTreeSet::new();
    super::effects::walk(expr, 0, &mut |expr| match expr {
        ast::Expr::NamedExpr(assign) => {
            if let Some(name) = expression_path(&assign.target) {
                changed.insert(name);
            }
        }
        ast::Expr::Call(call) => {
            let pure = call_path(&call.func).is_some_and(|name| {
                (if name == "dict.fromkeys" {
                    !bindings.contains_key("dict")
                } else {
                    !bindings.contains_key(&name)
                }) && matches!(
                    name.as_str(),
                    "list"
                        | "dict"
                        | "tuple"
                        | "set"
                        | "frozenset"
                        | "bytes"
                        | "str"
                        | "int"
                        | "float"
                        | "bool"
                        | "object"
                        | "sorted"
                        | "range"
                        | "len"
                        | "min"
                        | "max"
                        | "abs"
                        | "register"
                        | "dict.fromkeys"
                )
            });
            let declared = matches!(&*call.func,ast::Expr::Name(name) if matches!(bindings.get(name.id.as_str()),Some(Binding::Constructor(_)|Binding::Symbol(_))));
            if !pure && !declared {
                if let ast::Expr::Attribute(method) = &*call.func {
                    if !matches!(
                        method.attr.as_str(),
                        "items"
                            | "keys"
                            | "values"
                            | "get"
                            | "join"
                            | "format"
                            | "replace"
                            | "lower"
                            | "upper"
                            | "strip"
                    ) && let Some(name) = expression_path(&method.value)
                        .and_then(|path| path.split('.').next().map(str::to_owned))
                        && (!bindings.contains_key(&name)
                            || matches!(bindings.get(&name), Some(Binding::Value(_))))
                    {
                        changed.insert(name);
                    }
                    let root = expression_path(&method.value)
                        .and_then(|name| name.split('.').next().map(str::to_owned));
                    let literal_receiver = matches!(&*method.value,ast::Expr::Constant(value) if matches!(&value.value,ast::Constant::Str(_)))
                        || matches!(
                            &*method.value,
                            ast::Expr::List(_)
                                | ast::Expr::Dict(_)
                                | ast::Expr::Tuple(_)
                                | ast::Expr::Set(_)
                        );
                    let safe_receiver = (literal_receiver
                        || root.as_ref().is_some_and(|root| {
                            matches!(
                                bindings.get(root),
                                Some(Binding::Value(
                                    Literal::Dict(_)
                                        | Literal::List(_)
                                        | Literal::Str(_)
                                        | Literal::Set(_)
                                ))
                            )
                        }))
                        && matches!(
                            method.attr.as_str(),
                            "items"
                                | "keys"
                                | "values"
                                | "get"
                                | "join"
                                | "format"
                                | "replace"
                                | "lower"
                                | "upper"
                                | "strip"
                        );
                    if !safe_receiver {
                        for argument in call
                            .args
                            .iter()
                            .chain(call.keywords.iter().map(|keyword| &keyword.value))
                        {
                            if let Ok(names) = super::effects::names(argument) {
                                changed.extend(names.into_iter().filter(|name| {
                                    matches!(
                                        bindings.get(name),
                                        Some(Binding::Value(
                                            Literal::Dict(_) | Literal::List(_) | Literal::Set(_)
                                        ))
                                    )
                                }));
                            }
                        }
                    }
                } else if call.args.is_empty() && call.keywords.is_empty() {
                    changed.extend(bindings.iter().filter_map(|(name, binding)| {
                        matches!(binding, Binding::Value(_)).then_some(name.clone())
                    }));
                } else {
                    for argument in call
                        .args
                        .iter()
                        .chain(call.keywords.iter().map(|keyword| &keyword.value))
                    {
                        if let Ok(names) = super::effects::names(argument) {
                            changed.extend(names.into_iter().filter(|name| {
                                !bindings.contains_key(name)
                                    || matches!(bindings.get(name), Some(Binding::Value(_)))
                            }));
                        }
                    }
                }
            }
        }
        _ => {}
    })?;
    Ok(changed)
}

fn dependencies(expr: &ast::Expr, bindings: &Bindings) -> Result<BTreeSet<String>> {
    let mut names = super::effects::names(expr)?;
    let mut captures = Vec::new();
    super::effects::walk(expr, 0, &mut |expr| {
        if let ast::Expr::Lambda(lambda) = expr {
            captures.push((*lambda.body).clone());
        }
    })?;
    for capture in captures {
        names.extend(super::effects::names(&capture)?);
    }
    Ok(names
        .into_iter()
        .filter(|name| {
            matches!(
                bindings.get(name),
                Some(Binding::Value(
                    Literal::Dict(_) | Literal::List(_) | Literal::Set(_)
                ))
            )
        })
        .collect())
}

impl<'a> Resolver<'a> {
    fn new(root: &'a Path) -> Result<Self> {
        let mut tree: BTreeMap<String, String> =
            fs::read_to_string(root.join("vendor/upstream/tree.txt"))?
                .lines()
                .map(|entry| {
                    let (metadata, path) = entry
                        .split_once('\t')
                        .context("malformed upstream tree row")?;
                    let blob = metadata
                        .split_whitespace()
                        .nth(2)
                        .context("missing blob in upstream tree row")?;
                    Ok((path.to_owned(), blob.to_owned()))
                })
                .collect::<Result<_>>()?;
        // The artifact digests authenticate the extra inputs outside the
        // watched tree, including EVM validation on releases that have it.
        const PALLET: &str = "pallets/subtensor/src/lib.rs";
        let pins = fs::read_to_string(root.join("upstream.toml"))?.parse::<DocumentMut>()?;
        for extra in [
            PALLET,
            crate::import_upstream::EVM_ORIGIN,
            crate::import_upstream::HASHED_EXTRINSIC,
        ] {
            let Some(artifact) = pins["artifacts"].get(extra) else {
                ensure!(extra != PALLET, "pallet source artifact pin missing");
                continue;
            };
            let destination = format!("vendor/upstream/src/{extra}");
            ensure!(
                artifact.get("to").and_then(toml_edit::Item::as_str) == Some(destination.as_str()),
                "{extra}: artifact destination differs from source input"
            );
            let bytes = fs::read(root.join(destination))?;
            ensure!(
                bytes.len() <= MAX_SOURCE_BYTES,
                "{extra}: source exceeds extraction byte limit"
            );
            ensure!(
                artifact.get("sha256").and_then(toml_edit::Item::as_str)
                    == Some(format!("{:x}", Sha256::digest(&bytes)).as_str()),
                "{extra}: source differs from pinned artifact SHA256"
            );
            tree.insert(extra.into(), git_blob(&bytes));
        }
        Ok(Self {
            root,
            tree,
            modules: BTreeMap::new(),
            loading: BTreeSet::new(),
            budget: Cell::new(MAX_ALLOCATION_UNITS),
            surface: None,
            sample_producer_mode: false,
            #[cfg(test)]
            sources: BTreeMap::new(),
        })
    }

    fn source(&self, path: &str) -> Result<String> {
        #[cfg(test)]
        if let Some(source) = self.sources.get(path) {
            ensure!(
                source.len() <= MAX_SOURCE_BYTES,
                "{path}: test source exceeds byte limit"
            );
            return Ok(source.clone());
        }
        let expected = self
            .tree
            .get(path)
            .with_context(|| format!("{path}: input absent from imported upstream tree"))?;
        let bytes = fs::read(self.root.join("vendor/upstream/src").join(path))
            .with_context(|| format!("read vendored extraction input {path}"))?;
        ensure!(
            bytes.len() <= MAX_SOURCE_BYTES,
            "{path}: Python source exceeds extraction byte limit"
        );
        ensure!(
            git_blob(&bytes) == *expected,
            "vendored input {path} is modified: git blob does not match imported tree"
        );
        String::from_utf8(bytes).with_context(|| format!("{path}: Python source is not UTF-8"))
    }

    fn module(&mut self, path: &str) -> Result<()> {
        if self.modules.contains_key(path) {
            return Ok(());
        }
        ensure!(
            self.loading.len() < MAX_DEPTH,
            "module resolution exceeds depth limit"
        );
        ensure!(
            self.loading.insert(path.into()),
            "{path}: circular Python imports prevent static name resolution"
        );
        let result = self.parse_module(path);
        self.loading.remove(path);
        self.modules.insert(path.into(), result?);
        Ok(())
    }

    fn parse_module(&mut self, path: &str) -> Result<Module> {
        let source = self.source(path)?;
        let suite =
            ast::Suite::parse(&source, path).map_err(|error| anyhow::anyhow!("{path}: {error}"))?;
        ensure!(
            suite.len() <= MAX_CONTAINER_ITEMS,
            "{path}: module exceeds statement limit"
        );
        let mut module = Module {
            bindings: Bindings::new(),
            locations: BTreeMap::new(),
            aliases: BTreeMap::new(),
            derived: BTreeMap::new(),
            escaped: BTreeMap::new(),
        };
        for stmt in &suite {
            match stmt {
                ast::Stmt::Import(import) => {
                    for alias in &import.names {
                        let local = alias.asname.as_ref().map_or_else(
                            || alias.name.split('.').next().unwrap_or(""),
                            |name| name.as_str(),
                        );
                        module
                            .bindings
                            .insert(local.into(), Binding::Module(alias.name.to_string()));
                    }
                }
                ast::Stmt::ImportFrom(import) => {
                    for alias in &import.names {
                        let local = alias.asname.as_ref().unwrap_or(&alias.name).to_string();
                        ensure!(
                            alias.name.as_str() != "*",
                            "{path}:{}: wildcard imports are outside static resolution",
                            line(&source, stmt.range().start().to_usize())
                        );
                        let imported = self
                            .imported_binding(path, import, alias.name.as_str())
                            .unwrap_or_else(|error| Binding::Refused(format!("{error:#}")));
                        module.bindings.insert(local, imported);
                    }
                }
                ast::Stmt::Assign(assign) => {
                    for target in &assign.targets {
                        self.assign(&mut module, target, &assign.value, stmt, &source, path)?;
                    }
                    if assign.targets.len() > 1
                        && let Some(ast::Expr::Name(first)) = assign.targets.first()
                        && matches!(
                            module.bindings.get(first.id.as_str()),
                            Some(Binding::Value(
                                Literal::Dict(_) | Literal::List(_) | Literal::Set(_)
                            ))
                        )
                    {
                        for target in &assign.targets[1..] {
                            if let ast::Expr::Name(name) = target {
                                module
                                    .aliases
                                    .insert(name.id.to_string(), first.id.to_string());
                            }
                        }
                    }
                }
                ast::Stmt::AnnAssign(assign) => {
                    if let Some(value) = &assign.value {
                        self.assign(&mut module, &assign.target, value, stmt, &source, path)?;
                    }
                }
                ast::Stmt::ClassDef(class) => {
                    for expression in class.decorator_list.iter().chain(&class.bases) {
                        self.apply_effects(&mut module, expression, None)?;
                    }
                    // This sentinel uses the default constructor. Record its
                    // effect on other bindings without extracting the instance.
                    let binding = if path == INTENT_MONEY
                        && class.decorator_list.is_empty()
                        && &source[stmt.start().to_usize()..stmt.end().to_usize()]
                            == UNBOUNDED_SENTINEL_CLASS
                    {
                        Binding::Symbol("intent_money._Unbounded".into())
                    } else {
                        self.class_binding(class, &module.bindings, path)
                            .unwrap_or_else(|error| Binding::Refused(format!("{error:#}")))
                    };
                    module.bindings.insert(class.name.to_string(), binding);
                    self.collect_defaults(
                        &class.body,
                        &class.name,
                        &module.bindings.clone(),
                        &mut module,
                        &source,
                        path,
                    )?;
                }
                ast::Stmt::FunctionDef(function) => {
                    for expression in &function.decorator_list {
                        self.apply_effects(&mut module, expression, None)?;
                    }
                    self.function_defaults(
                        function.name.as_str(),
                        &function.args,
                        stmt,
                        &module.bindings.clone(),
                        &mut module,
                        &source,
                        path,
                    )?;
                    let declaration = &source[stmt.start().to_usize()..stmt.end().to_usize()];
                    let binding = if path == LENDING_ADMIN
                        && function.decorator_list.is_empty()
                        && declaration
                            == concat!(
                                "def _range_help(text: str, bounds: tuple[int, int]) -> str:\n",
                                "    low, high = bounds\n",
                                "    return f\"{text} From {low:,} to {high:,}. {UNCHANGED_HELP}\"",
                            ) {
                        Binding::Symbol(LENDING_RANGE_HELP.into())
                    } else {
                        Binding::Refused("function values require a hand port".into())
                    };
                    module.bindings.insert(function.name.to_string(), binding);
                }
                ast::Stmt::AsyncFunctionDef(function) => {
                    for expression in &function.decorator_list {
                        self.apply_effects(&mut module, expression, None)?;
                    }
                    self.function_defaults(
                        function.name.as_str(),
                        &function.args,
                        stmt,
                        &module.bindings.clone(),
                        &mut module,
                        &source,
                        path,
                    )?;
                    module.bindings.insert(
                        function.name.to_string(),
                        Binding::Refused("function values require a hand port".into()),
                    );
                }
                ast::Stmt::AugAssign(assign) => {
                    Self::invalidate_target(
                        &mut module,
                        &assign.target,
                        "augmented mutation requires a hand port",
                    );
                }
                ast::Stmt::Delete(delete) => {
                    for target in &delete.targets {
                        Self::invalidate_target(
                            &mut module,
                            target,
                            "deleted table requires a hand port",
                        );
                    }
                }
                ast::Stmt::If(block) => {
                    Self::invalidate_block(&mut module, &block.body);
                    Self::invalidate_block(&mut module, &block.orelse);
                }
                ast::Stmt::For(block) => {
                    Self::invalidate_block(&mut module, &block.body);
                    Self::invalidate_block(&mut module, &block.orelse);
                }
                ast::Stmt::While(block) => {
                    Self::invalidate_block(&mut module, &block.body);
                    Self::invalidate_block(&mut module, &block.orelse);
                }
                // A try whose every handler only raises cannot finish
                // without running its whole body, so when the module imports
                // at all its body's plain assignments are straight-line
                // declarations (v488 sp_core.py guards its backend constants
                // this way). Anything else stays a conditional block.
                ast::Stmt::Try(block)
                    if block.orelse.is_empty()
                        && block.finalbody.is_empty()
                        && !block.handlers.is_empty()
                        && block.handlers.iter().all(|handler| {
                            let ast::ExceptHandler::ExceptHandler(handler) = handler;
                            !handler.body.is_empty()
                                && handler
                                    .body
                                    .iter()
                                    .all(|statement| matches!(statement, ast::Stmt::Raise(_)))
                        })
                        && block.body.iter().all(|statement| {
                            matches!(statement, ast::Stmt::Assign(assign)
                                if assign.targets.len() == 1
                                    && matches!(assign.targets[0], ast::Expr::Name(_)))
                        }) =>
                {
                    for statement in &block.body {
                        if let ast::Stmt::Assign(assign) = statement {
                            self.assign(
                                &mut module,
                                &assign.targets[0],
                                &assign.value,
                                statement,
                                &source,
                                path,
                            )?;
                        }
                    }
                }
                ast::Stmt::Expr(expr) => {
                    if !self.dictionary_update(&mut module, &expr.value, stmt, &source, path)? {
                        self.apply_effects(&mut module, &expr.value, None)?;
                    }
                }
                _ => Self::invalidate_block(&mut module, std::slice::from_ref(stmt)),
            }
        }
        Ok(module)
    }

    fn imported_binding(
        &mut self,
        path: &str,
        import: &ast::StmtImportFrom,
        name: &str,
    ) -> Result<Binding> {
        let module_name = import.module.as_ref().map_or("", |name| name.as_str());
        let level = import.level.map_or(0, |level| level.to_usize());
        if level == 0
            && matches!(
                module_name,
                "os" | "pathlib" | "dataclasses" | "re" | "enum"
            )
        {
            return Ok(Binding::Symbol(format!("{module_name}.{name}")));
        }
        let base = if level == 0 {
            PathBuf::from("sdk/python").join(module_name.replace('.', "/"))
        } else {
            let mut base = Path::new(path)
                .parent()
                .context("Python module has no parent")?
                .to_path_buf();
            for _ in 1..level {
                base.pop();
            }
            base.join(module_name.replace('.', "/"))
        };
        if matches!(
            base.to_str(),
            Some(
                "sdk/python/bittensor/_generated/storage"
                    | "sdk/python/bittensor/_generated/runtime_apis"
            )
        ) {
            return Ok(Binding::Symbol(format!("{}.{}", base.display(), name)));
        }
        let nested = base.join(name).with_extension("py");
        let nested_path = nested.to_str().context("import path is not UTF-8")?;
        if self.tree.contains_key(nested_path) {
            return Ok(Binding::Module(nested_path.into()));
        }
        let module_path = base.with_extension("py");
        let module_path = module_path.to_str().context("import path is not UTF-8")?;
        self.module(module_path)?;
        self.modules[module_path]
            .bindings
            .get(name)
            .map(|binding| clone_binding(binding, &self.budget))
            .transpose()?
            .with_context(|| format!("{path}: imported name {name} absent from {module_path}"))
    }

    /// A module declaration in sample producer mode. Besides what
    /// `sample_binding` accepts, sp_core.py may declare tables built only from
    /// backend `CRYPTO_*` constants, literals and earlier such tables (v488's
    /// `PQ_CRYPTO_TYPES`, `PQ_PROFILES`, ...). They run no code, cannot name
    /// `Keypair` and stay unresolved, so no sample can read them. Returns
    /// whether the declaration is such an opaque table.
    fn sample_declaration(
        &self,
        evaluated: &Result<Binding>,
        expr: &ast::Expr,
        bindings: &Bindings,
        path: &str,
        reviewed_initializer: bool,
    ) -> Result<bool> {
        fn opaque(expr: &ast::Expr, bindings: &Bindings, depth: usize) -> bool {
            if depth >= MAX_DEPTH {
                return false;
            }
            let all = |values: &[ast::Expr]| {
                values
                    .iter()
                    .all(|value| opaque(value, bindings, depth + 1))
            };
            match expr {
                ast::Expr::Constant(_) => true,
                ast::Expr::Name(name) => match bindings.get(name.id.as_str()) {
                    Some(Binding::Symbol(symbol)) => symbol
                        .strip_prefix("bittensor_core.CRYPTO_")
                        .is_some_and(|rest| {
                            !rest.is_empty()
                                && rest.bytes().all(|b| {
                                    b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'
                                })
                        }),
                    Some(Binding::Refused(reason)) => reason == OPAQUE_BACKEND_TABLE,
                    Some(Binding::Value(_)) => true,
                    _ => false,
                },
                ast::Expr::Tuple(value) => all(&value.elts),
                ast::Expr::List(value) => all(&value.elts),
                ast::Expr::Set(value) => all(&value.elts),
                ast::Expr::Starred(value) => opaque(&value.value, bindings, depth + 1),
                ast::Expr::Dict(value) => {
                    value
                        .keys
                        .iter()
                        .flatten()
                        .all(|key| opaque(key, bindings, depth + 1))
                        && all(&value.values)
                }
                _ => false,
            }
        }
        if self.sample_producer_mode
            && path == SAMPLE_CORE
            && evaluated.is_err()
            && (opaque(expr, bindings, 0)
                || core_helper_call(path, false, expr).is_some()
                || reviewed_initializer)
        {
            // A `_core_helper("NAME")` result (v489) stays unresolved like an
            // opaque table; the static surface checked the helper's reviewed
            // definition before any sample was resolved.
            return Ok(true);
        }
        self.sample_binding(evaluated, path).map(|()| false)
    }

    fn sample_binding(&self, evaluated: &Result<Binding>, path: &str) -> Result<()> {
        if !self.sample_producer_mode
            || !matches!(
                path,
                "sdk/python/tests/harness/samples.py"
                    | "sdk/python/bittensor/keyfiles.py"
                    | "sdk/python/bittensor/sp_core.py"
            )
        {
            return Ok(());
        }
        let binding = match evaluated {
            Ok(binding) => binding,
            Err(error) => bail!("{path}: sample producer declaration cannot resolve: {error:#}"),
        };
        // The supported re-export surface is the pinned sp_core backend. Do
        // not invent a Symbol for an absent native attribute and silently
        // retain it in an otherwise unused executed declaration.
        let supported = match binding {
            Binding::Value(_) => true,
            Binding::Module(module) => module.as_str() == "bittensor_core",
            Binding::Symbol(symbol) => matches!(
                symbol.strip_prefix("bittensor_core."),
                Some(
                    "CRYPTO_ED25519"
                        | "CRYPTO_SR25519"
                        // v488 post-quantum and hashed account constants and
                        // receiving-address codecs of the pinned backend.
                        | "CRYPTO_HASHED"
                        | "CRYPTO_HASHED_ED25519"
                        | "CRYPTO_MLDSA65"
                        | "CRYPTO_MLDSA65_FIXED"
                        | "CRYPTO_FALCON512"
                        | "CRYPTO_FALCON512_HASHED"
                        | "CRYPTO_FALCON1024"
                        | "CRYPTO_FALCON1024_HASHED"
                        | "decode_hashed_receiving_address"
                        | "decode_mldsa_receiving_address"
                        | "encode_mldsa_receiving_address"
                        // v489 ECDSA and signature-length constants and ECDSA
                        // account codecs of the pinned backend.
                        | "CRYPTO_ECDSA"
                        | "ECDSA_PUBLIC_KEY_LEN"
                        | "ED25519_SIGNATURE_LEN"
                        | "SR25519_SIGNATURE_LEN"
                        | "ECDSA_SIGNATURE_LEN"
                        | "ecdsa_account_id"
                        | "ecdsa_ss58_encode"
                        | "Keypair"
                        | "Keypair.create_from_uri"
                        | "KeyfileError"
                        | "WrongPasswordError"
                        | "verify"
                        | "ss58_decode"
                        | "ss58_encode"
                        | "decrypt_keyfile_data"
                        | "deserialize_keypair_from_keyfile_data"
                        | "encrypt_keyfile_data"
                        | "get_password_from_environment"
                        | "keyfile_data_encryption_method"
                        | "keyfile_data_is_encrypted"
                        | "keyfile_data_is_encrypted_ansible"
                        | "keyfile_data_is_encrypted_legacy"
                        | "keyfile_data_is_encrypted_nacl"
                        | "save_password_to_environment"
                        | "serialized_keypair_to_keyfile_data"
                )
            ),
            _ => false,
        };
        ensure!(
            supported,
            "{path}: sample producer declaration has an unsupported binding"
        );
        Ok(())
    }

    fn assign(
        &mut self,
        module: &mut Module,
        target: &ast::Expr,
        expr: &ast::Expr,
        stmt: &ast::Stmt,
        source: &str,
        path: &str,
    ) -> Result<()> {
        let span = (
            line(source, stmt.range().start().to_usize()),
            line(source, stmt.range().end().to_usize()),
        );
        self.apply_effects(module, expr, None)?;
        let evaluated = self.eval_binding(expr, &module.bindings, path, 0);
        let opaque = self.sample_declaration(
            &evaluated,
            expr,
            &module.bindings,
            path,
            self.sample_producer_mode && v508_opaque_initializer(target, path, source),
        )?;
        let evaluated = evaluated.unwrap_or_else(|error| {
            Binding::Refused(if opaque {
                OPAQUE_BACKEND_TABLE.to_owned()
            } else {
                format!("{path}:{}: {error:#}", span.0)
            })
        });
        match target {
            ast::Expr::Name(name) => {
                let dependencies = dependencies(expr, &module.bindings)?;
                module.escaped.insert(name.id.to_string(), dependencies);
                module.aliases.remove(name.id.as_str());
                if let ast::Expr::Name(original) = expr
                    && matches!(
                        evaluated,
                        Binding::Value(Literal::Dict(_) | Literal::List(_) | Literal::Set(_))
                    )
                {
                    let original = module
                        .aliases
                        .get(original.id.as_str())
                        .cloned()
                        .unwrap_or_else(|| original.id.to_string());
                    module.aliases.insert(name.id.to_string(), original);
                }
                module.bindings.insert(name.id.to_string(), evaluated);
                module.locations.insert(name.id.to_string(), span);
            }
            ast::Expr::Subscript(subscript) => {
                let ast::Expr::Name(name) = &*subscript.value else {
                    bail!(
                        "{path}:{}: nested table mutation requires a hand port",
                        span.0
                    );
                };
                if module.aliases.contains_key(name.id.as_str())
                    || module
                        .aliases
                        .values()
                        .any(|alias| alias == name.id.as_str())
                    || module.escaped.iter().any(|(dependent, names)| {
                        dependent != name.id.as_str() && names.contains(name.id.as_str())
                    })
                {
                    Self::invalidate_target(
                        module,
                        &subscript.value,
                        "mutation of an aliased table requires a hand port",
                    );
                    return Ok(());
                }
                let key = self.eval(&subscript.slice, &module.bindings, path, 0)?;
                ensure!(
                    key.hashable(),
                    "{path}:{}: mutation key is not hashable",
                    span.0
                );
                let Binding::Value(value) = evaluated else {
                    Self::invalidate_target(
                        module,
                        &subscript.value,
                        "mutation value cannot be statically resolved",
                    );
                    return Ok(());
                };
                match module.bindings.get_mut(name.id.as_str()) {
                    Some(Binding::Value(Literal::Dict(entries))) => {
                        spend(
                            &self.budget,
                            key.allocation_units(0)?
                                .saturating_add(value.allocation_units(0)?),
                        )?;
                        insert_entry(entries, key, value);
                        ensure!(
                            entries.len() <= MAX_CONTAINER_ITEMS,
                            "{path}:{}: mutated dictionary exceeds item limit",
                            span.0
                        );
                    }
                    _ => Self::invalidate_target(
                        module,
                        &subscript.value,
                        "mutation target is not an accepted dictionary",
                    ),
                }
                if let Some(binding) = module.bindings.get(name.id.as_str()) {
                    binding.units(0)?;
                }
                if let Some(location) = module.locations.get_mut(name.id.as_str()) {
                    location.1 = span.1;
                }
            }
            _ => Self::invalidate_target(module, target, "unpacking requires a hand port"),
        }
        Ok(())
    }

    /// `TABLE.update(<expression>)` on an unaliased module dictionary, as
    /// upstream v488's test samples extend `INTENT_SAMPLES`. The argument is
    /// resolved like an assigned value and merged with Python's semantics
    /// (existing keys keep their position). Returns false when the statement
    /// is not that form, so the caller treats it as an opaque effect.
    fn dictionary_update(
        &mut self,
        module: &mut Module,
        expr: &ast::Expr,
        stmt: &ast::Stmt,
        source: &str,
        path: &str,
    ) -> Result<bool> {
        let ast::Expr::Call(call) = expr else {
            return Ok(false);
        };
        let ast::Expr::Attribute(method) = &*call.func else {
            return Ok(false);
        };
        let ast::Expr::Name(name) = &*method.value else {
            return Ok(false);
        };
        let table = name.id.as_str();
        if method.attr.as_str() != "update"
            || call.args.len() != 1
            || !call.keywords.is_empty()
            || !matches!(
                module.bindings.get(table),
                Some(Binding::Value(Literal::Dict(_)))
            )
        {
            return Ok(false);
        }
        let line_number = line(source, stmt.range().start().to_usize());
        if module.aliases.contains_key(table)
            || module.aliases.values().any(|alias| alias == table)
            || module
                .escaped
                .iter()
                .any(|(dependent, names)| dependent != table && names.contains(table))
        {
            Self::invalidate_target(
                module,
                &method.value,
                "mutation of an aliased table requires a hand port",
            );
            return Ok(true);
        }
        let argument = &call.args[0];
        self.apply_effects(module, argument, None)?;
        let evaluated = self.eval_binding(argument, &module.bindings, path, 0);
        self.sample_binding(&evaluated, path)?;
        let Ok(Binding::Value(Literal::Dict(additions))) = evaluated else {
            Self::invalidate_target(
                module,
                &method.value,
                "mutation value cannot be statically resolved",
            );
            return Ok(true);
        };
        let dependencies = dependencies(argument, &module.bindings)?;
        let Some(Binding::Value(Literal::Dict(entries))) = module.bindings.get_mut(table) else {
            bail!("{path}:{line_number}: updated table changed while resolving its argument");
        };
        for (key, value) in additions {
            spend(
                &self.budget,
                key.allocation_units(0)?
                    .saturating_add(value.allocation_units(0)?),
            )?;
            insert_entry(entries, key, value);
        }
        ensure!(
            entries.len() <= MAX_CONTAINER_ITEMS,
            "{path}:{line_number}: mutated dictionary exceeds item limit"
        );
        if let Some(binding) = module.bindings.get(table) {
            binding.units(0)?;
        }
        module
            .escaped
            .entry(table.to_owned())
            .or_default()
            .extend(dependencies);
        if let Some(location) = module.locations.get_mut(table) {
            location.1 = line(source, stmt.range().end().to_usize());
        }
        Ok(true)
    }

    fn invalidate_target(module: &mut Module, target: &ast::Expr, reason: &str) {
        match target {
            ast::Expr::Name(name) => {
                let original = module
                    .aliases
                    .get(name.id.as_str())
                    .cloned()
                    .unwrap_or_else(|| name.id.to_string());
                let aliases = module
                    .aliases
                    .iter()
                    .filter(|(_, value)| **value == original)
                    .map(|(name, _)| name.clone())
                    .collect::<Vec<_>>();
                module
                    .bindings
                    .insert(original, Binding::Refused(reason.into()));
                module
                    .bindings
                    .insert(name.id.to_string(), Binding::Refused(reason.into()));
                for alias in aliases {
                    module
                        .bindings
                        .insert(alias, Binding::Refused(reason.into()));
                }
                let mut invalidated = BTreeSet::from([name.id.to_string()]);
                loop {
                    let before = invalidated.len();
                    let dependents = module
                        .escaped
                        .iter()
                        .filter(|(_, sources)| {
                            sources.iter().any(|source| invalidated.contains(source))
                        })
                        .map(|(dependent, _)| dependent.clone())
                        .collect::<Vec<_>>();
                    invalidated.extend(dependents);
                    if before == invalidated.len() {
                        break;
                    }
                }
                for name in invalidated {
                    module
                        .bindings
                        .insert(name, Binding::Refused(reason.into()));
                }
            }
            ast::Expr::Subscript(subscript) => {
                Self::invalidate_target(module, &subscript.value, reason)
            }
            ast::Expr::Tuple(tuple) => {
                for item in &tuple.elts {
                    Self::invalidate_target(module, item, reason);
                }
            }
            ast::Expr::List(list) => {
                for item in &list.elts {
                    Self::invalidate_target(module, item, reason);
                }
            }
            _ => {}
        }
    }

    fn apply_effects(
        &self,
        module: &mut Module,
        expr: &ast::Expr,
        prefix: Option<&str>,
    ) -> Result<()> {
        let changed = effects(expr, &module.bindings)?;
        for name in changed {
            let target = if let Some(prefix) = prefix {
                let scoped = format!("{prefix}.{name}");
                if module.bindings.contains_key(&scoped) {
                    scoped
                } else {
                    name
                }
            } else {
                name
            };
            Self::invalidate_target(
                module,
                &ast::Expr::Name(ast::ExprName {
                    range: expr.range(),
                    id: target.into(),
                    ctx: ast::ExprContext::Load,
                }),
                "evaluated expression can mutate a table",
            );
        }
        Ok(())
    }

    fn invalidate_block(module: &mut Module, body: &[ast::Stmt]) {
        for name in super::effects::conditional_names(body) {
            if name == "*" {
                for binding in module.bindings.values_mut() {
                    *binding =
                        Binding::Refused("conditional wildcard import requires a hand port".into());
                }
            } else {
                module.bindings.insert(
                    name,
                    Binding::Refused("conditional rebinding requires a hand port".into()),
                );
            }
        }
        for stmt in body {
            match stmt {
                ast::Stmt::Assign(assign) => {
                    for target in &assign.targets {
                        Self::invalidate_target(
                            module,
                            target,
                            "conditional assignment requires a hand port",
                        );
                    }
                }
                ast::Stmt::AnnAssign(assign) => Self::invalidate_target(
                    module,
                    &assign.target,
                    "conditional assignment requires a hand port",
                ),
                ast::Stmt::AugAssign(assign) => Self::invalidate_target(
                    module,
                    &assign.target,
                    "conditional mutation requires a hand port",
                ),
                ast::Stmt::Delete(delete) => {
                    for target in &delete.targets {
                        Self::invalidate_target(
                            module,
                            target,
                            "conditional deletion requires a hand port",
                        );
                    }
                }
                ast::Stmt::Expr(expr) => {
                    if let ast::Expr::Call(call) = &*expr.value
                        && let ast::Expr::Attribute(attr) = &*call.func
                    {
                        Self::invalidate_target(
                            module,
                            &attr.value,
                            "conditional method can mutate a table",
                        );
                    }
                }
                ast::Stmt::If(block) => {
                    Self::invalidate_block(module, &block.body);
                    Self::invalidate_block(module, &block.orelse);
                }
                ast::Stmt::For(block) => {
                    Self::invalidate_target(
                        module,
                        &block.target,
                        "loop binding requires a hand port",
                    );
                    Self::invalidate_block(module, &block.body);
                    Self::invalidate_block(module, &block.orelse);
                }
                ast::Stmt::AsyncFor(block) => {
                    Self::invalidate_target(
                        module,
                        &block.target,
                        "loop binding requires a hand port",
                    );
                    Self::invalidate_block(module, &block.body);
                    Self::invalidate_block(module, &block.orelse);
                }
                ast::Stmt::While(block) => {
                    Self::invalidate_block(module, &block.body);
                    Self::invalidate_block(module, &block.orelse);
                }
                ast::Stmt::With(block) => Self::invalidate_block(module, &block.body),
                ast::Stmt::AsyncWith(block) => Self::invalidate_block(module, &block.body),
                ast::Stmt::Try(block) => {
                    Self::invalidate_block(module, &block.body);
                    Self::invalidate_block(module, &block.orelse);
                    Self::invalidate_block(module, &block.finalbody);
                    for handler in &block.handlers {
                        let ast::ExceptHandler::ExceptHandler(handler) = handler;
                        Self::invalidate_block(module, &handler.body);
                    }
                }
                ast::Stmt::TryStar(block) => {
                    Self::invalidate_block(module, &block.body);
                    Self::invalidate_block(module, &block.orelse);
                    Self::invalidate_block(module, &block.finalbody);
                    for handler in &block.handlers {
                        let ast::ExceptHandler::ExceptHandler(handler) = handler;
                        Self::invalidate_block(module, &handler.body);
                    }
                }
                ast::Stmt::Match(block) => {
                    for case in &block.cases {
                        Self::invalidate_block(module, &case.body);
                    }
                }
                _ => {}
            }
        }
    }

    fn class_binding(
        &mut self,
        class: &ast::StmtClassDef,
        bindings: &Bindings,
        path: &str,
    ) -> Result<Binding> {
        let is_enum = class.bases.iter().any(|base| {
            expression_path(base).is_some_and(|name| name == "Enum" || name.ends_with(".Enum"))
        });
        if is_enum {
            let mut values = BTreeMap::new();
            for stmt in &class.body {
                if let ast::Stmt::Assign(assign) = stmt {
                    for target in &assign.targets {
                        if let ast::Expr::Name(name) = target {
                            values.insert(
                                name.id.to_string(),
                                self.eval_binding(&assign.value, bindings, path, 0)?,
                            );
                        }
                    }
                }
            }
            return Ok(Binding::Namespace(values));
        }
        let is_dataclass = class.decorator_list.iter().any(|decorator| {
            let decorator = if let ast::Expr::Call(call) = decorator {
                &*call.func
            } else {
                decorator
            };
            expression_path(decorator)
                .is_some_and(|name| name == "dataclass" || name.ends_with(".dataclass"))
        });
        ensure!(
            is_dataclass,
            "class {} is not a literal dataclass or enum",
            class.name
        );
        let mut fields = Vec::new();
        for stmt in &class.body {
            if let ast::Stmt::AnnAssign(field) = stmt {
                let ast::Expr::Name(name) = &*field.target else {
                    bail!("non-name dataclass field");
                };
                if expression_path(&field.annotation).is_some_and(|name| name == "ClassVar") {
                    continue;
                }
                let default = field
                    .value
                    .as_ref()
                    .map(|value| self.eval(value, bindings, path, 0))
                    .transpose()?;
                fields.push((name.id.to_string(), default));
            }
        }
        Ok(Binding::Constructor(fields))
    }

    fn collect_defaults(
        &mut self,
        body: &[ast::Stmt],
        prefix: &str,
        bindings: &Bindings,
        module: &mut Module,
        source: &str,
        path: &str,
    ) -> Result<()> {
        for stmt in body {
            match stmt {
                ast::Stmt::FunctionDef(function) => self.function_defaults(
                    &format!("{prefix}.{}", function.name),
                    &function.args,
                    stmt,
                    bindings,
                    module,
                    source,
                    path,
                )?,
                ast::Stmt::AsyncFunctionDef(function) => self.function_defaults(
                    &format!("{prefix}.{}", function.name),
                    &function.args,
                    stmt,
                    bindings,
                    module,
                    source,
                    path,
                )?,
                ast::Stmt::AnnAssign(field) => {
                    if let (ast::Expr::Name(name), Some(value)) = (&*field.target, &field.value) {
                        self.apply_effects(module, value, Some(prefix))?;
                        let key = format!("{prefix}.{}", name.id);
                        module
                            .escaped
                            .insert(key.clone(), dependencies(value, bindings)?);
                        let evaluated = self.eval_binding(value, bindings, path, 0);
                        self.sample_binding(&evaluated, path)?;
                        let binding = evaluated
                            .unwrap_or_else(|error| Binding::Refused(format!("{error:#}")));
                        module.bindings.insert(key.clone(), binding);
                        module.locations.insert(
                            key,
                            (
                                line(source, stmt.range().start().to_usize()),
                                line(source, stmt.range().end().to_usize()),
                            ),
                        );
                    }
                }
                ast::Stmt::Assign(field) => {
                    self.apply_effects(module, &field.value, Some(prefix))?;
                    for target in &field.targets {
                        if let ast::Expr::Name(name) = target {
                            let key = format!("{prefix}.{}", name.id);
                            module
                                .escaped
                                .insert(key.clone(), dependencies(&field.value, bindings)?);
                            let derivation = match (path, key.as_str()) {
                                (
                                    "sdk/python/bittensor/intents/hyperparameters.py",
                                    "SetHyperparameter.wraps",
                                ) => Some((
                                    "unique_owner_setters",
                                    "OWNER_HYPERPARAMETERS",
                                    derive_hyperparam_wraps
                                        as fn(&ast::Expr, &Bindings) -> Result<Binding>,
                                )),
                                (
                                    "sdk/python/bittensor/intents/commitments.py",
                                    "SetCommitBurn.wraps",
                                ) => Some((
                                    "commit_burn_setters",
                                    "COMMIT_BURN_METHODS",
                                    derive_commit_burn_wraps
                                        as fn(&ast::Expr, &Bindings) -> Result<Binding>,
                                )),
                                _ => None,
                            };
                            let evaluated = if let Some((kind, table, derive)) = derivation {
                                let (start, end) =
                                    module.locations.get(table).copied().unwrap_or((0, 0));
                                module.derived.insert(key.clone(),json!({"kind":kind,"input":{"path":path,"table":table,"line":start,"end_line":end,"blob":self.tree.get(path)}}));
                                derive(&field.value, bindings)
                            } else {
                                self.eval_binding(&field.value, bindings, path, 0)
                            };
                            self.sample_binding(&evaluated, path)?;
                            let binding = evaluated
                                .unwrap_or_else(|error| Binding::Refused(format!("{error:#}")));
                            module.bindings.insert(key.clone(), binding);
                            module.locations.insert(
                                key,
                                (
                                    line(source, stmt.range().start().to_usize()),
                                    line(source, stmt.range().end().to_usize()),
                                ),
                            );
                        }
                    }
                }
                ast::Stmt::Expr(expr) => self.apply_effects(module, &expr.value, Some(prefix))?,
                _ => {
                    let mut local = Module {
                        bindings: BTreeMap::new(),
                        locations: BTreeMap::new(),
                        aliases: BTreeMap::new(),
                        escaped: BTreeMap::new(),
                        derived: BTreeMap::new(),
                    };
                    Self::invalidate_block(&mut local, std::slice::from_ref(stmt));
                    for (name, binding) in local.bindings {
                        let key = format!("{prefix}.{name}");
                        if module.bindings.contains_key(&key) {
                            module.bindings.insert(key, binding);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn function_defaults(
        &mut self,
        prefix: &str,
        args: &ast::Arguments,
        stmt: &ast::Stmt,
        bindings: &Bindings,
        module: &mut Module,
        source: &str,
        path: &str,
    ) -> Result<()> {
        for argument in args
            .posonlyargs
            .iter()
            .chain(&args.args)
            .chain(&args.kwonlyargs)
        {
            if let Some(default) = &argument.default {
                self.apply_effects(
                    module,
                    default,
                    if prefix.contains('.') {
                        prefix.split('.').next()
                    } else {
                        None
                    },
                )?;
                let key = format!("{prefix}.{}", argument.def.arg);
                let evaluated = self.eval_binding(default, bindings, path, 0);
                self.sample_binding(&evaluated, path)?;
                let binding =
                    evaluated.unwrap_or_else(|error| Binding::Refused(format!("{error:#}")));
                module.bindings.insert(key.clone(), binding);
                module.locations.insert(
                    key,
                    (
                        line(source, stmt.range().start().to_usize()),
                        line(source, stmt.range().end().to_usize()),
                    ),
                );
            }
        }
        Ok(())
    }

    fn eval_binding(
        &mut self,
        expr: &ast::Expr,
        bindings: &Bindings,
        path: &str,
        depth: usize,
    ) -> Result<Binding> {
        ensure!(depth < MAX_DEPTH, "name resolution exceeds depth limit");
        match expr {
            ast::Expr::Name(name) if bindings.contains_key(name.id.as_str()) => {
                clone_binding(&bindings[name.id.as_str()], &self.budget)
            }
            ast::Expr::Attribute(attr) => {
                if path == "sdk/python/tests/harness/samples.py"
                    && attr.attr.as_str() == "ss58_address"
                {
                    return Ok(Binding::Value(self.eval(expr, bindings, path, depth)?));
                }
                let base = self.eval_binding(&attr.value, bindings, path, depth + 1)?;
                match base {
                    Binding::Namespace(namespace) => namespace
                        .get(attr.attr.as_str())
                        .map(|binding| clone_binding(binding, &self.budget))
                        .transpose()?
                        .context("enum attribute does not exist"),
                    Binding::Module(module)
                        if module.starts_with("sdk/") && !module.contains("/_generated/") =>
                    {
                        self.module(&module)?;
                        self.modules[&module]
                            .bindings
                            .get(attr.attr.as_str())
                            .map(|binding| clone_binding(binding, &self.budget))
                            .transpose()?
                            .context("imported module attribute does not exist")
                    }
                    Binding::Module(module) | Binding::Symbol(module) => {
                        Ok(Binding::Symbol(format!("{module}.{}", attr.attr)))
                    }
                    _ => bail!("attribute base is not an accepted namespace"),
                }
            }
            _ => Ok(Binding::Value(self.eval(expr, bindings, path, depth)?)),
        }
    }

    fn eval(
        &mut self,
        expr: &ast::Expr,
        bindings: &Bindings,
        path: &str,
        depth: usize,
    ) -> Result<Literal> {
        ensure!(depth < MAX_DEPTH, "resolved expression exceeds depth limit");
        spend(&self.budget, 64)?;
        let next = depth + 1;
        let value = match expr {
            ast::Expr::Constant(value) => constant(&value.value)?,
            ast::Expr::Name(name) => match bindings.get(name.id.as_str()) {
                Some(Binding::Value(value)) => value.clone(),
                Some(Binding::Refused(reason)) => bail!("cannot resolve {}: {reason}", name.id),
                Some(_) => bail!("{} is not a resolved value", name.id),
                None if matches!(name.id.as_str(), "str" | "int" | "float" | "bool") => {
                    Literal::Resolved(json!({"type":name.id.as_str()}))
                }
                None => bail!("unresolved name {}", name.id),
            },
            ast::Expr::List(value) => {
                Literal::List(self.sequence(&value.elts, bindings, path, next)?)
            }
            ast::Expr::Tuple(value) => {
                Literal::Tuple(self.sequence(&value.elts, bindings, path, next)?)
            }
            ast::Expr::Set(value) => Literal::Set(unique_hashable(self.sequence(
                &value.elts,
                bindings,
                path,
                next,
            )?)?),
            ast::Expr::Dict(value) => {
                ensure!(
                    value.keys.len() <= MAX_CONTAINER_ITEMS,
                    "dictionary exceeds item limit"
                );
                let mut entries = Vec::new();
                for (key, value) in value.keys.iter().zip(&value.values) {
                    let Some(key) = key else {
                        // `{**table, ...}`: a resolved dictionary's entries in
                        // its order, later keys replacing earlier ones in place.
                        let Literal::Dict(expanded) = self.eval(value, bindings, path, next)?
                        else {
                            bail!("dictionary unpacking of a non-dictionary requires a hand port");
                        };
                        for (key, value) in expanded {
                            insert_entry(&mut entries, key, value);
                        }
                        ensure!(
                            entries.len() <= MAX_CONTAINER_ITEMS,
                            "dictionary exceeds item limit"
                        );
                        continue;
                    };
                    let key = self.eval(key, bindings, path, next)?;
                    ensure!(key.hashable(), "dictionary key is not hashable");
                    insert_entry(&mut entries, key, self.eval(value, bindings, path, next)?);
                }
                Literal::Dict(entries)
            }
            ast::Expr::DictComp(value) if path == precompiles::SOURCE => {
                precompiles::keyed_records(self, value, bindings, path, next)?
            }
            ast::Expr::UnaryOp(value) => {
                match (value.op, self.eval(&value.operand, bindings, path, next)?) {
                    (ast::UnaryOp::UAdd, value @ (Literal::Int(_) | Literal::Float(_))) => value,
                    (ast::UnaryOp::USub, Literal::Int(value)) => super::checked_int(-value)?,
                    (ast::UnaryOp::USub, Literal::Float(value)) => super::checked_float(-value)?,
                    _ => bail!("unary operator requires numeric literal"),
                }
            }
            ast::Expr::BinOp(value) => {
                let left = self.eval(&value.left, bindings, path, next)?;
                let right = self.eval(&value.right, bindings, path, next)?;
                if value.op == ast::Operator::Div {
                    if let (Literal::Resolved(home), Literal::Str(segment)) = (&left, &right) {
                        ensure!(
                            home.as_object().is_some_and(|value| value.len() == 1),
                            "path division requires a Path, not its string representation"
                        );
                        let mut segments = home
                            .get("home_relative")
                            .and_then(Value::as_array)
                            .context("only Path.home() supports path division")?
                            .clone();
                        ensure!(
                            !segment.starts_with('/'),
                            "home-relative path segment must not be absolute"
                        );
                        segments.push(json!(segment));
                        Literal::Resolved(json!({"home_relative":segments}))
                    } else {
                        binary(value.op, left, right, &self.budget)?
                    }
                } else {
                    binary(value.op, left, right, &self.budget)?
                }
            }
            ast::Expr::BoolOp(value) if value.op == ast::BoolOp::Or && value.values.len() == 2 => {
                let call = match &value.values[0] {
                    ast::Expr::Call(call) => call,
                    _ => bail!("only environment-default or expressions are accepted"),
                };
                self.environment(call, Some(&value.values[1]), bindings, path, next)?
            }
            ast::Expr::Call(call) => self.call(call, bindings, path, next)?,
            ast::Expr::Attribute(attribute)
                if path == "sdk/python/tests/harness/samples.py"
                    && attribute.attr.as_str() == "ss58_address" =>
            {
                let ast::Expr::Call(call) = &*attribute.value else {
                    bail!("dev address must use a fixed URI constructor");
                };
                ensure!(
                    call_path(&call.func).as_deref() == Some("Keypair.create_from_uri")
                        && call.args.len() == 1
                        && call.keywords.is_empty(),
                    "test-harness address must use the fixed dev URI table"
                );
                ensure!(
                    matches!(
                        self.eval_binding(&call.func, bindings, path, next)?,
                        Binding::Symbol(symbol)
                            if symbol == "bittensor_core.Keypair.create_from_uri"
                    ),
                    "test-harness address constructor is not the resolved bittensor_core Keypair binding"
                );
                let Literal::Str(uri) = self.eval(&call.args[0], bindings, path, next)? else {
                    bail!("dev URI must be a literal string");
                };
                ensure!(
                    matches!(
                        uri.as_str(),
                        "//Alice" | "//Alice//hot" | "//Bob" | "//Bob//hot"
                    ),
                    "dev URI is absent from the fixed table"
                );
                Literal::Str(
                    bittensor_core::keys::Keypair::from_uri(
                        &uri,
                        bittensor_core::keys::CRYPTO_SR25519,
                    )?
                    .ss58_address(),
                )
            }
            ast::Expr::Attribute(_) => match self.eval_binding(expr, bindings, path, next)? {
                Binding::Value(value) => value,
                Binding::Symbol(symbol) if symbol == "re.IGNORECASE" => {
                    Literal::Resolved(json!({"enum":"re.IGNORECASE"}))
                }
                Binding::Symbol(symbol)
                    if symbol.contains("/_generated/storage.")
                        || symbol.contains("/_generated/runtime_apis.") =>
                {
                    self.descriptor(&symbol)?
                }
                _ => bail!("attribute is not a resolved enum or generated descriptor"),
            },
            ast::Expr::Subscript(value) => {
                let container = self.eval(&value.value, bindings, path, next)?;
                let key = self.eval(&value.slice, bindings, path, next)?;
                match container {
                    Literal::Dict(entries) => {
                        entries
                            .into_iter()
                            .find(|(candidate, _)| equal_key(candidate, &key))
                            .context("dictionary key does not exist")?
                            .1
                    }
                    _ => bail!("only literal dictionary subscripts are accepted"),
                }
            }
            _ => bail!("unsupported Python expression; extraction never executes source code"),
        };
        let units = value.allocation_units(depth)?;
        spend(&self.budget, units)?;
        Ok(value)
    }

    fn sequence(
        &mut self,
        expressions: &[ast::Expr],
        bindings: &Bindings,
        path: &str,
        depth: usize,
    ) -> Result<Vec<Literal>> {
        ensure!(
            expressions.len() <= MAX_CONTAINER_ITEMS,
            "container exceeds item limit"
        );
        expressions
            .iter()
            .map(|expr| self.eval(expr, bindings, path, depth))
            .collect()
    }

    fn symbol(
        &mut self,
        expr: &ast::Expr,
        bindings: &Bindings,
        path: &str,
        depth: usize,
    ) -> Result<Binding> {
        match expr {
            ast::Expr::Name(name) if !bindings.contains_key(name.id.as_str()) => {
                Ok(Binding::Symbol(name.id.to_string()))
            }
            _ => self.eval_binding(expr, bindings, path, depth),
        }
    }

    fn call(
        &mut self,
        call: &ast::ExprCall,
        bindings: &Bindings,
        path: &str,
        depth: usize,
    ) -> Result<Literal> {
        let binding = self.symbol(&call.func, bindings, path, depth)?;
        if let Binding::Constructor(fields) = binding {
            ensure!(
                call.args.len() <= fields.len(),
                "too many dataclass positional arguments"
            );
            let mut values = BTreeMap::new();
            for ((name, _), expr) in fields.iter().zip(&call.args) {
                values.insert(name.clone(), self.eval(expr, bindings, path, depth)?);
            }
            for keyword in &call.keywords {
                let name = keyword
                    .arg
                    .as_ref()
                    .context("keyword unpacking requires a hand port")?
                    .to_string();
                ensure!(
                    fields.iter().any(|(field, _)| *field == name),
                    "unknown dataclass field {name}"
                );
                ensure!(
                    !values.contains_key(&name),
                    "dataclass field {name} provided twice"
                );
                values.insert(name, self.eval(&keyword.value, bindings, path, depth)?);
            }
            for (name, default) in fields {
                if !values.contains_key(&name) {
                    values.insert(
                        name.clone(),
                        default.with_context(|| format!("missing dataclass field {name}"))?,
                    );
                }
            }
            let fields = values
                .into_iter()
                .map(|(name, value)| Ok((name, value.json()?)))
                .collect::<Result<serde_json::Map<_, _>>>()?;
            return Ok(Literal::Resolved(
                json!({"constructor":call_path(&call.func),"fields":fields}),
            ));
        }
        let Binding::Symbol(symbol) = binding else {
            bail!("call is not an accepted builtin or dataclass constructor");
        };
        if symbol == LENDING_RANGE_HELP {
            let [text, bounds] = call.args.as_slice() else {
                bail!("lending range help requires text and a pair of bounds");
            };
            ensure!(
                call.keywords.is_empty(),
                "lending range help accepts positional arguments"
            );
            let Literal::Str(text) = self.eval(text, bindings, path, depth)? else {
                bail!("lending range help requires literal text");
            };
            let Literal::Tuple(bounds) = self.eval(bounds, bindings, path, depth)? else {
                bail!("lending range help requires literal bounds");
            };
            let [Literal::Int(low), Literal::Int(high)] = bounds.as_slice() else {
                bail!("lending range help requires two integer bounds");
            };
            let Some(Binding::Value(Literal::Str(unchanged))) = bindings.get("UNCHANGED_HELP")
            else {
                bail!("lending range help requires the resolved UNCHANGED_HELP text");
            };
            return Ok(Literal::Str(format!(
                "{text} From {} to {}. {unchanged}",
                decimal_with_grouping(&low.to_string()),
                decimal_with_grouping(&high.to_string())
            )));
        }
        if matches!(symbol.as_str(), "os.getenv" | "os.environ.get") {
            return self.environment(call, None, bindings, path, depth);
        }
        if matches!(symbol.as_str(), "pathlib.Path.home" | "Path.home") {
            ensure!(
                call.args.is_empty() && call.keywords.is_empty(),
                "Path.home accepts no arguments"
            );
            return Ok(Literal::Resolved(json!({"home_relative":[]})));
        }
        if symbol == "sdk/python/bittensor/_generated/storage.py.Item" {
            ensure!(
                (2..=3).contains(&call.args.len()) && call.keywords.is_empty(),
                "storage Item requires two names and an optional type identity"
            );
            let args = call
                .args
                .iter()
                .map(|expr| self.eval(expr, bindings, path, depth))
                .collect::<Result<Vec<_>>>()?;
            let Literal::Str(pallet) = &args[0] else {
                bail!("storage pallet must be a string");
            };
            let Literal::Str(item) = &args[1] else {
                bail!("storage item must be a string");
            };
            if let Some(identity) = args.get(2) {
                ensure!(
                    matches!(identity, Literal::Str(_)),
                    "storage value identity must be a string"
                );
            }
            let identity = self.validate_descriptor(pallet, item, false)?;
            return Ok(Literal::Resolved(
                json!({"pallet":pallet,"item":item,"value_type_ident":identity,"source_value_type_ident":args.get(2).map(Literal::json).transpose()?}),
            ));
        }
        if matches!(symbol.as_str(), "dataclasses.field" | "field") {
            ensure!(
                call.args.is_empty(),
                "field positional arguments are unsupported"
            );
            let default = call
                .keywords
                .iter()
                .find(|keyword| keyword.arg.as_ref().is_some_and(|name| name == "default"));
            let factory = call.keywords.iter().find(|keyword| {
                keyword
                    .arg
                    .as_ref()
                    .is_some_and(|name| name == "default_factory")
            });
            ensure!(
                !(default.is_some() && factory.is_some()),
                "field provides both default and default_factory"
            );
            if let Some(default) = default {
                return self.eval(&default.value, bindings, path, depth);
            }
            if let Some(factory) = factory {
                if let ast::Expr::Name(name) = &factory.value {
                    ensure!(
                        !bindings.contains_key(name.id.as_str()),
                        "default_factory builtin is shadowed"
                    );
                    return match name.id.as_str() {
                        "list" => Ok(Literal::List(Vec::new())),
                        "dict" => Ok(Literal::Dict(Vec::new())),
                        "tuple" => Ok(Literal::Tuple(Vec::new())),
                        "set" => Ok(Literal::Set(Vec::new())),
                        _ => bail!("default_factory is not an accepted builtin constructor"),
                    };
                }
                let ast::Expr::Lambda(lambda) = &factory.value else {
                    bail!("default_factory must be a zero-argument lambda");
                };
                ensure!(
                    lambda.args.posonlyargs.is_empty()
                        && lambda.args.args.is_empty()
                        && lambda.args.kwonlyargs.is_empty()
                        && lambda.args.vararg.is_none()
                        && lambda.args.kwarg.is_none(),
                    "default_factory lambda must take no arguments"
                );
                return self.eval(&lambda.body, bindings, path, depth);
            }
            return Ok(Literal::Resolved(json!({"required":true})));
        }
        if symbol == "str" {
            ensure!(
                call.args.len() == 1 && call.keywords.is_empty(),
                "path string requires one bounded home-relative argument"
            );
            let Literal::Resolved(mut home) = self.eval(&call.args[0], bindings, path, depth)?
            else {
                bail!("str extraction accepts only a home-relative path");
            };
            ensure!(
                home.as_object().is_some_and(|value| value.len() == 1
                    && value.get("home_relative").is_some_and(Value::is_array)),
                "str extraction accepts only Path.home() path expressions"
            );
            home["path_string"] = json!(true);
            return Ok(Literal::Resolved(home));
        }
        if symbol == "re.compile" {
            ensure!(
                (1..=2).contains(&call.args.len()) && call.keywords.is_empty(),
                "re.compile requires pattern and optional accepted flags"
            );
            let pattern = self.eval(&call.args[0], bindings, path, depth)?;
            ensure!(
                matches!(pattern, Literal::Str(_)),
                "regular expression pattern must be a string"
            );
            let flags = call
                .args
                .get(1)
                .map(|expr| self.eval(expr, bindings, path, depth))
                .transpose()?;
            return Ok(Literal::Resolved(
                json!({"regex":pattern.json()?,"flags":flags.map(|flags| flags.json()).transpose()?}),
            ));
        }
        if matches!(symbol.as_str(), "min" | "max") {
            // Pure integer selection; the static surface forbids rebinding either.
            ensure!(
                call.args.len() >= 2 && call.keywords.is_empty(),
                "{symbol} requires two or more positional integers"
            );
            let mut values = Vec::with_capacity(call.args.len());
            for argument in &call.args {
                let Literal::Int(value) = self.eval(argument, bindings, path, depth)? else {
                    bail!("{symbol} accepts only integer arguments");
                };
                values.push(value);
            }
            let selected = if symbol == "min" {
                values.into_iter().min()
            } else {
                values.into_iter().max()
            };
            return Ok(Literal::Int(selected.context("min/max has no arguments")?));
        }
        ensure!(
            matches!(
                symbol.as_str(),
                "frozenset" | "set" | "list" | "tuple" | "dict" | "bytes"
            ),
            "constructor {symbol:?} is not accepted"
        );
        let mut local = super::Bindings::new();
        let mut plain = call.clone();
        for (index, arg) in plain.args.iter_mut().enumerate() {
            let name = format!("__rtao_argument_{index}");
            local.insert(
                name.clone(),
                super::Binding::Value(self.eval(arg, bindings, path, depth)?),
            );
            *arg = ast::Expr::Name(ast::ExprName {
                range: arg.range(),
                id: name.into(),
                ctx: ast::ExprContext::Load,
            });
        }
        for (index, keyword) in plain.keywords.iter_mut().enumerate() {
            let name = format!("__rtao_keyword_{index}");
            local.insert(
                name.clone(),
                super::Binding::Value(self.eval(&keyword.value, bindings, path, depth)?),
            );
            keyword.value = ast::Expr::Name(ast::ExprName {
                range: keyword.value.range(),
                id: name.into(),
                ctx: ast::ExprContext::Load,
            });
        }
        // The original evaluator already checks duplicate keys, hashability,
        // unordered conversion and resource limits for builtin constructors.
        super::Evaluator {
            bindings: &local,
            budget: &self.budget,
        }
        .constructor(&plain, depth)
    }

    fn environment(
        &mut self,
        call: &ast::ExprCall,
        fallback: Option<&ast::Expr>,
        bindings: &Bindings,
        path: &str,
        depth: usize,
    ) -> Result<Literal> {
        let Binding::Symbol(symbol) = self.symbol(&call.func, bindings, path, depth)? else {
            bail!("environment expression is not os.getenv or os.environ.get");
        };
        ensure!(
            matches!(symbol.as_str(), "os.getenv" | "os.environ.get"),
            "environment expression is not os.getenv or os.environ.get"
        );
        ensure!(
            call.keywords.is_empty() && (1..=2).contains(&call.args.len()),
            "environment call accepts one name and one optional default"
        );
        let Literal::Str(name) = self.eval(&call.args[0], bindings, path, depth)? else {
            bail!("environment variable name must be a literal string");
        };
        let default = if let Some(fallback) = fallback {
            ensure!(
                call.args.len() == 1,
                "getenv-or form must not supply another default"
            );
            self.eval(fallback, bindings, path, depth)?
        } else if let Some(default) = call.args.get(1) {
            self.eval(default, bindings, path, depth)?
        } else {
            Literal::None
        };
        Ok(Literal::Resolved(
            json!({"env":name,"default":default.json()?,"empty_is_unset":fallback.is_some()}),
        ))
    }

    fn validate_descriptor(
        &mut self,
        group: &str,
        item: &str,
        runtime_api: bool,
    ) -> Result<Option<String>> {
        if self.surface.is_none() {
            let pins =
                fs::read_to_string(self.root.join("upstream.toml"))?.parse::<DocumentMut>()?;
            crate::metadata_pin::verify(self.root, &pins)
                .context("verify pinned metadata before resolving descriptors")?;
            let path = crate::metadata_pin::pinned_metadata(&pins)?["v15"]
                .as_str()
                .context("missing pinned V15 metadata")?;
            let bytes = fs::read(self.root.join(path))?;
            let metadata = RuntimeMetadataPrefixed::decode_all(&mut &bytes[..])?;
            let spec = u32::try_from(
                crate::metadata_pin::pinned_metadata(&pins)?["spec"]
                    .as_integer()
                    .context("missing metadata spec")?,
            )?;
            let runtime = bittensor_core::runtime::Runtime::parse(
                &bytes,
                spec,
                0,
                bittensor_core::keys::DEFAULT_SS58_FORMAT,
            )?;
            let RuntimeMetadata::V15(metadata) = metadata.1 else {
                bail!("descriptor resolution requires pinned V15 metadata");
            };
            let mut storage = BTreeMap::new();
            for pallet in metadata.pallets {
                if let Some(entries) = pallet.storage {
                    for entry in entries.entries {
                        let identity = match entry.ty {
                            frame_metadata::v14::StorageEntryType::Plain(ty) => ty.id,
                            frame_metadata::v14::StorageEntryType::Map { value, .. } => value.id,
                        };
                        storage.insert(
                            (pallet.name.clone(), entry.name),
                            runtime.type_ident(identity),
                        );
                    }
                }
            }
            let apis = metadata
                .apis
                .into_iter()
                .flat_map(|api| {
                    let name = api.name;
                    api.methods
                        .into_iter()
                        .map(move |method| (name.clone(), method.name))
                })
                .collect();
            self.surface = Some((storage, apis));
        }
        let (storage, apis) = self
            .surface
            .as_ref()
            .context("descriptor surface missing")?;
        let key = (group.into(), item.into());
        if runtime_api {
            ensure!(
                apis.contains(&key),
                "descriptor {group}.{item} is absent from pinned metadata"
            );
            Ok(None)
        } else {
            Ok(Some(
                storage
                    .get(&key)
                    .with_context(|| {
                        format!("descriptor {group}.{item} is absent from pinned metadata")
                    })?
                    .clone(),
            ))
        }
    }

    fn descriptor(&mut self, symbol: &str) -> Result<Literal> {
        let (module, descriptor) = symbol
            .split_once(".py.")
            .or_else(|| {
                symbol
                    .split_once("storage.")
                    .map(|(_, rest)| ("sdk/python/bittensor/_generated/storage", rest))
            })
            .or_else(|| {
                symbol
                    .split_once("runtime_apis.")
                    .map(|(_, rest)| ("sdk/python/bittensor/_generated/runtime_apis", rest))
            })
            .context("descriptor has no module prefix")?;
        let (group, item) = descriptor
            .split_once('.')
            .context("descriptor must have exactly a group and an item")?;
        ensure!(
            !item.contains('.'),
            "descriptor chain has too many attributes"
        );
        let module = module.trim_end_matches(".py");
        let source = self.source(&format!("{module}.py"))?;
        let suite = ast::Suite::parse(&source, module)
            .map_err(|error| anyhow::anyhow!("{module}: {error}"))?;
        let declaration = suite.iter().find_map(|stmt| match stmt {
            ast::Stmt::ClassDef(class) if class.name.as_str() == group => class.body.iter().find_map(|stmt| match stmt {
                ast::Stmt::Assign(assign) if assign.targets.iter().any(|target|matches!(target,ast::Expr::Name(name) if name.id.as_str() == item)) => Some(&*assign.value),
                ast::Stmt::AnnAssign(assign) if matches!(&*assign.target,ast::Expr::Name(name) if name.id.as_str() == item) => assign.value.as_deref(),
                _ => None,
            }),
            _ => None,
        });
        let declaration = declaration.with_context(|| {
            format!("generated descriptor {group}.{item} is absent from pinned upstream surface")
        })?;
        let ast::Expr::Call(call) = declaration else {
            bail!("generated descriptor {group}.{item} must be a literal constructor");
        };
        let api = module.ends_with("runtime_apis");
        ensure!(
            call_path(&call.func).as_deref() == Some(if api { "Method" } else { "Item" })
                && call.keywords.is_empty()
                && call.args.len() == if api { 2 } else { 3 },
            "generated descriptor has a changed constructor"
        );
        ensure!(
            matches!(&call.args[0],ast::Expr::Constant(value) if matches!(&value.value,ast::Constant::Str(value) if value == group))
                && matches!(&call.args[1],ast::Expr::Constant(value) if matches!(&value.value,ast::Constant::Str(value) if value == item)),
            "generated descriptor {group}.{item} payload changes its target"
        );
        let identity = self.validate_descriptor(group, item, api)?;
        let source_identity = if api {
            None
        } else {
            let ast::Expr::Constant(value) = &call.args[2] else {
                bail!("storage identity must be literal");
            };
            let ast::Constant::Str(value) = &value.value else {
                bail!("storage identity must be string");
            };
            Some(value)
        };
        Ok(Literal::Resolved(if module.ends_with("storage") {
            json!({"pallet":group,"item":item,"value_type_ident":identity,"source_value_type_ident":source_identity})
        } else {
            json!({"api":group,"method":item})
        }))
    }

    fn values(&mut self, path: &str, names: &[&str]) -> Result<Value> {
        if path == null_pruning_test_fixtures::SOURCE {
            return null_pruning_test_fixtures::values(self, names);
        }
        if path == rpc_test_fixtures::SOURCE {
            return rpc_test_fixtures::values(self, names);
        }
        if path == "sdk/python/tests/harness/samples.py" {
            if !self.sample_producer_mode {
                self.sample_producer_mode = true;
                for producer in [path, "sdk/python/bittensor/keyfiles.py", SAMPLE_CORE] {
                    self.modules.remove(producer);
                }
            }
            for producer in [path, "sdk/python/bittensor/keyfiles.py", SAMPLE_CORE] {
                let source = self.source(producer)?;
                if reviewed_v508_sample_core(producer, &source) {
                    let adapter = self.source(SAMPLE_POLICY_ADAPTER)?;
                    let catalog = self.source(SAMPLE_POLICY_CATALOG)?;
                    let adapter = format!("{:x}", Sha256::digest(adapter.as_bytes()));
                    let catalog = format!("{:x}", Sha256::digest(catalog.as_bytes()));
                    ensure!(
                        SAMPLE_POLICY_IMPORT_SHA256.contains(&[adapter.as_str(), catalog.as_str()]),
                        "sample producer policy import changed (adapter {adapter}, catalog {catalog})"
                    );
                    continue;
                }
                let suite = ast::Suite::parse(&source, producer)
                    .map_err(|error| anyhow::anyhow!("{producer}: {error}"))?;
                sample_producer_static_surface(producer, &source, &suite)?;
            }
        }
        self.module(path)?;
        let module = &self.modules[path];
        let mut values = serde_json::Map::new();
        for name in names {
            let binding = module
                .bindings
                .get(*name)
                .with_context(|| format!("{path}: required table {name} has no assignment"))?;
            let Binding::Value(value) = binding else {
                if let Binding::Refused(reason) = binding {
                    bail!("{path}: required table {name}: {reason}");
                }
                bail!("{path}: required table {name} is not a resolved value");
            };
            let (start, end) = module
                .locations
                .get(*name)
                .with_context(|| format!("{path}: table {name} has no source span"))?;
            let mut extracted = json!({"line":start,"end_line":end,"value":value.json()?});
            if let Some(derived) = module.derived.get(*name) {
                extracted["derived"] = derived.clone();
            }
            values.insert((*name).into(), extracted);
        }
        Ok(Value::Object(values))
    }
}

fn expression_path(expr: &ast::Expr) -> Option<String> {
    match expr {
        ast::Expr::Name(name) => Some(name.id.to_string()),
        ast::Expr::Attribute(attr) => {
            Some(format!("{}.{}", expression_path(&attr.value)?, attr.attr))
        }
        ast::Expr::Subscript(subscript) => expression_path(&subscript.value),
        _ => None,
    }
}

fn call_path(expr: &ast::Expr) -> Option<String> {
    match expr {
        ast::Expr::Name(name) => Some(name.id.to_string()),
        ast::Expr::Attribute(attr) => Some(format!("{}.{}", call_path(&attr.value)?, attr.attr)),
        _ => None,
    }
}

fn one_argument(call: &ast::ExprCall) -> Result<&ast::Expr> {
    ensure!(
        call.args.len() == 1 && call.keywords.is_empty(),
        "derived table constructor must have exactly one positional argument"
    );
    Ok(&call.args[0])
}

/// This is the hand-ported derivation named by the architecture's derived-table
/// rule. The evaluator continues to reject comprehensions and generators.
fn derive_hyperparam_wraps(expr: &ast::Expr, bindings: &Bindings) -> Result<Binding> {
    let ast::Expr::Call(tuple) = expr else {
        bail!("derived wraps must call tuple");
    };
    ensure!(
        call_path(&tuple.func).as_deref() == Some("tuple") && !bindings.contains_key("tuple"),
        "derived wraps must use the builtin tuple"
    );
    let ast::Expr::Call(fromkeys) = one_argument(tuple)? else {
        bail!("derived wraps must call dict.fromkeys");
    };
    ensure!(
        call_path(&fromkeys.func).as_deref() == Some("dict.fromkeys")
            && !bindings.contains_key("dict"),
        "derived wraps must use builtin dict.fromkeys"
    );
    let ast::Expr::GeneratorExp(generator) = one_argument(fromkeys)? else {
        bail!("derived wraps must use the owner-setter generator");
    };
    ensure!(
        generator.generators.len() == 1,
        "derived wraps requires exactly one generator"
    );
    let iteration = &generator.generators[0];
    ensure!(
        !iteration.is_async && iteration.ifs.is_empty(),
        "derived wraps must not filter or await"
    );
    let ast::Expr::Tuple(target) = &iteration.target else {
        bail!("derived wraps must unpack a setter and a flag");
    };
    ensure!(
        target.elts.len() == 2,
        "derived wraps must unpack exactly two values"
    );
    let (ast::Expr::Name(method), ast::Expr::Name(flag)) = (&target.elts[0], &target.elts[1])
    else {
        bail!("derived wraps unpack variables must be names");
    };
    ensure!(
        method.id != flag.id,
        "derived wraps unpack names must differ"
    );
    let ast::Expr::Call(values) = &iteration.iter else {
        bail!("derived wraps must iterate owner-setter values");
    };
    ensure!(
        call_path(&values.func).as_deref() == Some("OWNER_HYPERPARAMETERS.values")
            && values.args.is_empty()
            && values.keywords.is_empty(),
        "derived wraps must iterate OWNER_HYPERPARAMETERS.values()"
    );
    let ast::Expr::Tuple(pair) = &*generator.elt else {
        bail!("derived wraps must emit a tuple");
    };
    ensure!(
        pair.elts.len() == 2,
        "derived wraps must emit a two-item tuple"
    );
    ensure!(
        matches!(&pair.elts[0],ast::Expr::Constant(value) if matches!(&value.value,ast::Constant::Str(pallet) if pallet == "AdminUtils")),
        "derived wraps pallet must be AdminUtils"
    );
    ensure!(
        matches!(&pair.elts[1],ast::Expr::Name(name) if name.id == method.id),
        "derived wraps must emit the unpacked setter name"
    );
    let Some(Binding::Value(Literal::Dict(owners))) = bindings.get("OWNER_HYPERPARAMETERS") else {
        bail!("derived wraps needs the accepted OWNER_HYPERPARAMETERS table");
    };
    ensure!(
        owners.len() <= MAX_CONTAINER_ITEMS,
        "owner-setter table exceeds item limit"
    );
    let mut wraps = Vec::new();
    for (_, value) in owners {
        let Literal::Tuple(pair) = value else {
            bail!("owner-setter row is not a tuple");
        };
        ensure!(
            pair.len() == 2 && matches!(pair[1], Literal::Bool(_)),
            "owner-setter row must contain a setter and bool"
        );
        let Literal::Str(method) = &pair[0] else {
            bail!("owner setter is not a string");
        };
        let pair = Literal::Tuple(vec![
            Literal::Str("AdminUtils".into()),
            Literal::Str(method.clone()),
        ]);
        if !wraps.iter().any(|prior| equal_key(prior, &pair)) {
            wraps.push(pair);
        }
    }
    Ok(Binding::Value(Literal::Tuple(wraps)))
}

fn derive_commit_burn_wraps(expr: &ast::Expr, bindings: &Bindings) -> Result<Binding> {
    let ast::Expr::Call(tuple) = expr else {
        bail!("derived commitment wraps must call tuple");
    };
    ensure!(
        call_path(&tuple.func).as_deref() == Some("tuple") && !bindings.contains_key("tuple"),
        "derived commitment wraps must use the builtin tuple"
    );
    let ast::Expr::GeneratorExp(generator) = one_argument(tuple)? else {
        bail!("derived commitment wraps must use a generator");
    };
    let [iteration] = generator.generators.as_slice() else {
        bail!("derived commitment wraps requires one generator");
    };
    let (ast::Expr::Name(method), ast::Expr::Call(values)) = (&iteration.target, &iteration.iter)
    else {
        bail!("derived commitment wraps must bind one setter name");
    };
    ensure!(
        !iteration.is_async
            && iteration.ifs.is_empty()
            && call_path(&values.func).as_deref() == Some("COMMIT_BURN_METHODS.values")
            && values.args.is_empty()
            && values.keywords.is_empty(),
        "derived commitment wraps must iterate unfiltered COMMIT_BURN_METHODS values"
    );
    let ast::Expr::Tuple(pair) = &*generator.elt else {
        bail!("derived commitment wraps must emit a pair");
    };
    ensure!(
        matches!(pair.elts.as_slice(), [ast::Expr::Constant(pallet), ast::Expr::Name(setter)]
            if matches!(&pallet.value, ast::Constant::Str(name) if name == "AdminUtils")
                && setter.id == method.id),
        "derived commitment wraps must emit AdminUtils and the bound setter"
    );
    let Some(Binding::Value(Literal::Dict(methods))) = bindings.get("COMMIT_BURN_METHODS") else {
        bail!("derived commitment wraps needs the resolved COMMIT_BURN_METHODS table");
    };
    ensure!(
        methods.len() <= MAX_CONTAINER_ITEMS,
        "commitment setter table exceeds item limit"
    );
    let wraps = methods
        .iter()
        .map(|(_, value)| {
            let Literal::Str(setter) = value else {
                bail!("commitment setter is not a string");
            };
            Ok(Literal::Tuple(vec![
                Literal::Str("AdminUtils".into()),
                Literal::Str(setter.clone()),
            ]))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Binding::Value(Literal::Tuple(wraps)))
}

fn intent_classes(source: &str, path: &str) -> Result<BTreeSet<String>> {
    let suite =
        ast::Suite::parse(source, path).map_err(|error| anyhow::anyhow!("{path}: {error}"))?;
    let mut classes = BTreeSet::from(["Intent".to_owned()]);
    loop {
        let before = classes.len();
        for stmt in &suite {
            if let ast::Stmt::ClassDef(class) = stmt
                && class
                    .bases
                    .iter()
                    .any(|base| expression_path(base).is_some_and(|base| classes.contains(&base)))
            {
                classes.insert(class.name.to_string());
            }
        }
        if before == classes.len() {
            break;
        }
    }
    Ok(classes)
}

fn document(
    resolver: &mut Resolver<'_>,
    pins: &DocumentMut,
    path: &str,
    names: &[&str],
) -> Result<Value> {
    Ok(json!({
        "format":1,
        "provenance":{"tag":pins["parity"]["tag"].as_str().context("missing parity.tag")?,"commit":pins["parity"]["commit"].as_str().context("missing parity.commit")?,"path":path,"blob":resolver.tree.get(path).context("missing source blob")?},
        "values":resolver.values(path,names)?,
    }))
}

fn named_table(
    resolver: &mut Resolver<'_>,
    pins: &DocumentMut,
    path: &str,
    names: &[&str],
) -> Result<Value> {
    if path == "sdk/python/bittensor/executor.py" {
        return executor_table(resolver, pins, path, names);
    }
    if path == "sdk/python/bittensor/_transport/extrinsics.py" {
        return shield_carrier_table(resolver, pins, path, names);
    }
    if path == "sdk/python/bittensor/intents/proxy.py" {
        return proxy_type_table(resolver, pins, path, names);
    }
    if path == "sdk/python/bittensor/fee_filters.py" {
        return fee_filter_table(resolver, pins, path, names);
    }
    if path != crate::extract_receipt::RECEIPT {
        return document(resolver, pins, path, names);
    }
    resolver.module(path)?;
    let name = "_NESTED_RESULT_EVENTS";
    if resolver.modules[path].bindings.contains_key(name) {
        return document(resolver, pins, path, names);
    }
    let source = resolver.source(path)?;
    let suite =
        ast::Suite::parse(&source, path).map_err(|error| anyhow::anyhow!("{path}: {error}"))?;
    let receipt = suite
        .iter()
        .find_map(|stmt| match stmt {
            ast::Stmt::FunctionDef(function)
                if function.name.as_str() == "nested_dispatch_error" =>
            {
                Some(function)
            }
            _ => None,
        })
        .context("missing nested_dispatch_error")?;
    let [ast::Stmt::Expr(docstring), ast::Stmt::Return(ret)] = receipt.body.as_slice() else {
        bail!("nested_dispatch_error must delegate directly to the shared policy");
    };
    ensure!(
        matches!(&*docstring.value, ast::Expr::Constant(value) if matches!(&value.value, ast::Constant::Str(_))),
        "nested dispatch policy docstring changed"
    );
    ensure!(
        matches!(ret.value.as_deref(), Some(ast::Expr::Call(call))
        if call_path(&call.func).as_deref() == Some("evaluate_policy") && call.keywords.is_empty()
            && matches!(call.args.as_slice(), [ast::Expr::Constant(operation), ast::Expr::Dict(_)]
                if matches!(&operation.value, ast::Constant::Str(name) if name == "transaction.nested_dispatch_error"))),
        "nested_dispatch_error policy call changed"
    );
    let mut result = document(resolver, pins, path, &[])?;
    let mut table = crate::extract_receipt::policy_table(resolver.root, pins)?;
    table["line"] = json!(line(&source, ret.start().to_usize()));
    table["end_line"] = json!(line(&source, ret.end().to_usize()));
    result["values"][name] = table;
    Ok(result)
}

fn fee_filter_table(
    resolver: &mut Resolver<'_>,
    pins: &DocumentMut,
    path: &str,
    names: &[&str],
) -> Result<Value> {
    const NAME: &str = "COLDKEY_PAYS_FEE_CALLS";
    const POLICY: &str = "sdk/bittensor-core/src/policy/financial/fees.rs";
    resolver.module(path)?;
    if matches!(
        resolver.modules[path].bindings.get(NAME),
        Some(Binding::Value(_))
    ) {
        return document(resolver, pins, path, names);
    }
    let source = resolver.source(path)?;
    let suite =
        ast::Suite::parse(&source, path).map_err(|error| anyhow::anyhow!("{path}: {error}"))?;
    let assignments: Vec<_> = suite
        .iter()
        .filter_map(|statement| match statement {
            ast::Stmt::AnnAssign(binding)
                if matches!(&*binding.target,
                ast::Expr::Name(name) if name.id.as_str() == NAME) =>
            {
                Some(binding)
            }
            _ => None,
        })
        .collect();
    let [assignment] = assignments.as_slice() else {
        bail!("{path}: expected one coldkey fee filter assignment");
    };
    let value = assignment
        .value
        .as_ref()
        .context("missing fee filter expression")?;
    let value_source = &source[value.start().to_usize()..value.end().to_usize()];
    ensure!(
        value_source.lines().map(str::trim).collect::<String>()
            == r#"frozenset(tuple(name.split(".", 1)) for name in evaluate_policy("financial.fee.constants", {}))"#,
        "{path}: fee filter must split the shared policy's call names"
    );

    let policy = syn::parse_file(&resolver.source(POLICY)?)?;
    let owner_arm: syn::Arm = syn::parse_quote! { "constants" => Ok(json!(OWNER_CALLS)), };
    ensure!(
        policy
            .items
            .iter()
            .any(|item| matches!(item, syn::Item::Fn(function)
            if function.sig.ident == "evaluate" && matches!(function.block.stmts.as_slice(),
                [syn::Stmt::Expr(syn::Expr::Match(branch), None)]
                if *branch.expr == syn::parse_quote!(op) && branch.arms.contains(&owner_arm)))),
        "{POLICY}: fee constants must return OWNER_CALLS"
    );
    let calls = policy
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Const(item) if item.ident == "OWNER_CALLS" => match &*item.expr {
                syn::Expr::Reference(reference) => match &*reference.expr {
                    syn::Expr::Array(array) => Some(&array.elems),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        })
        .context("shared fee policy must declare OWNER_CALLS as an array literal")?;
    let mut pairs = BTreeSet::new();
    let mut rows = Vec::new();
    for call in calls {
        let syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(call),
            ..
        }) = call
        else {
            bail!("{POLICY}: owner calls must be string literals");
        };
        let call = call.value();
        let (pallet, function) = call
            .split_once('.')
            .context("owner call must name a pallet and function")?;
        ensure!(
            !pallet.is_empty() && !function.is_empty() && pairs.insert(call.clone()),
            "{POLICY}: duplicate or incomplete owner call"
        );
        rows.push(json!({"tuple": [pallet, function]}));
    }
    let other_names: Vec<_> = names.iter().copied().filter(|name| *name != NAME).collect();
    let mut result = document(resolver, pins, path, &other_names)?;
    result["values"][NAME] = json!({
        "line": line(&source, assignment.start().to_usize()),
        "end_line": line(&source, assignment.end().to_usize()),
        "value": {"frozenset": rows},
        "expression": "owner call names from financial.fee.constants",
        "derived": {"path": POLICY, "blob": resolver.tree[POLICY]},
    });
    Ok(result)
}

fn proxy_type_table(
    resolver: &mut Resolver<'_>,
    pins: &DocumentMut,
    path: &str,
    names: &[&str],
) -> Result<Value> {
    const NAME: &str = "PROXY_TYPES";
    const CATALOG: &str = "sdk/python/bittensor/_policy_catalog.py";
    resolver.module(path)?;
    if !resolver.modules[path]
        .bindings
        .contains_key("POLICY_CATALOG")
    {
        return document(resolver, pins, path, names);
    }
    let source = resolver.source(path)?;
    let suite =
        ast::Suite::parse(&source, path).map_err(|error| anyhow::anyhow!("{path}: {error}"))?;
    let source_of = |stmt: &ast::Stmt| &source[stmt.start().to_usize()..stmt.end().to_usize()];
    let mut assignments = suite.iter().filter(|statement| {
        matches!(statement, ast::Stmt::Assign(binding) if binding.targets.iter().any(|target|
            matches!(target, ast::Expr::Name(name) if name.id.as_str() == NAME)))
    });
    let actual = assignments
        .next()
        .context("missing proxy types assignment")?;
    ensure!(
        assignments.next().is_none()
            && suite
                .iter()
                .any(|stmt| matches!(stmt, ast::Stmt::ImportFrom(_))
                    && source_of(stmt) == "from .._policy_catalog import POLICY_CATALOG")
            && source_of(actual)
                == r#"PROXY_TYPES = tuple(POLICY_CATALOG["transaction"]["proxy_types"])"#,
        "{path}: proxy types must come directly from the policy catalog"
    );

    let catalog = resolver.source(CATALOG)?;
    let statements = ast::Suite::parse(&catalog, CATALOG)
        .map_err(|error| anyhow::anyhow!("{CATALOG}: {error}"))?;
    let [ast::Stmt::Import(import), ast::Stmt::Assign(binding)] = statements.as_slice() else {
        bail!("{CATALOG}: expected a JSON import and a literal policy catalog");
    };
    ensure!(
        matches!(import.names.as_slice(), [alias] if alias.name.as_str() == "json" && alias.asname.is_none())
            && matches!(binding.targets.as_slice(), [ast::Expr::Name(name)] if name.id.as_str() == "POLICY_CATALOG"),
        "{CATALOG}: unexpected policy catalog declaration"
    );
    let ast::Expr::Call(call) = &*binding.value else {
        bail!("{CATALOG}: expected json.loads");
    };
    let [ast::Expr::Constant(literal)] = call.args.as_slice() else {
        bail!("{CATALOG}: expected a single JSON literal");
    };
    let ast::Constant::Str(payload) = &literal.value else {
        bail!("{CATALOG}: the policy catalog must be a JSON string");
    };
    ensure!(
        call_path(&call.func).as_deref() == Some("json.loads") && call.keywords.is_empty(),
        "{CATALOG}: unexpected JSON loader"
    );
    let decoded: Value = serde_json::from_str(payload)?;
    let variants = decoded["transaction"]["proxy_types"]
        .as_array()
        .context("policy catalog proxy_types must be an array")?;
    ensure!(
        !variants.is_empty()
            && variants.len() <= MAX_CONTAINER_ITEMS
            && variants.iter().all(Value::is_string),
        "policy catalog proxy_types must be a bounded list of strings"
    );
    let mut result = document(resolver, pins, path, &[])?;
    result["values"][NAME] = json!({
        "line": line(&source, actual.range().start().to_usize()),
        "end_line": line(&source, actual.range().end().to_usize()),
        "value": {"tuple": variants},
        "expression": "proxy_types from the transaction policy catalog",
        "derived": {"path": CATALOG, "blob": resolver.tree[CATALOG]},
    });
    Ok(result)
}

fn shield_carrier_table(
    resolver: &mut Resolver<'_>,
    pins: &DocumentMut,
    path: &str,
    names: &[&str],
) -> Result<Value> {
    const LIMIT: &str = "MAX_SHIELDED_CIPHERTEXT_BYTES";
    const POLICY: &str = "sdk/bittensor-core/src/policy/financial/shield.rs";
    const MLKEM: &str = "sdk/bittensor-core/src/mlkem/mod.rs";
    resolver.module(path)?;
    if !resolver.modules[path]
        .bindings
        .contains_key("_SHIELD_LIMITS")
    {
        return document(resolver, pins, path, names);
    }

    let source = resolver.source(path)?;
    let suite =
        ast::Suite::parse(&source, path).map_err(|error| anyhow::anyhow!("{path}: {error}"))?;
    let assignment = |name: &str| {
        suite.iter().find_map(|stmt| match stmt {
            ast::Stmt::Assign(assign) if matches!(assign.targets.as_slice(), [ast::Expr::Name(target)] if target.id.as_str() == name) => Some(&*assign.value),
            _ => None,
        })
    };
    ensure!(
        matches!(assignment("_SHIELD_LIMITS"), Some(ast::Expr::Call(call))
        if call_path(&call.func).as_deref() == Some("evaluate_policy") && call.keywords.is_empty()
            && matches!(call.args.as_slice(), [ast::Expr::Constant(operation), ast::Expr::Dict(input)]
                if matches!(&operation.value, ast::Constant::Str(name) if name == "financial.shield.constants")
                    && input.keys.is_empty() && input.values.is_empty())),
        "shield carrier limits must come from financial.shield.constants"
    );
    let Some(ast::Expr::Subscript(limit)) = assignment(LIMIT) else {
        bail!("shield carrier limit is missing its policy lookup");
    };
    ensure!(
        matches!(&*limit.value, ast::Expr::Name(table) if table.id.as_str() == "_SHIELD_LIMITS")
            && matches!(&*limit.slice, ast::Expr::Constant(key) if matches!(&key.value, ast::Constant::Str(value) if value == "maximum")),
        "shield carrier limit must select the maximum from the shared policy"
    );

    let policy = syn::parse_file(&resolver.source(POLICY)?)?;
    let returns_constants: syn::Stmt = syn::parse_quote! {
        if operation == "constants" {
            return Ok(json!({
                "overhead": mlkem::SHIELD_ENCRYPTION_OVERHEAD,
                "maximum": mlkem::MAX_SHIELDED_CIPHERTEXT_BYTES,
            }));
        }
    };
    ensure!(policy.items.iter().any(|item| matches!(item, syn::Item::Fn(function)
        if function.sig.ident == "evaluate" && function.block.stmts.first() == Some(&returns_constants))),
        "shield policy constants have a different source");
    let mlkem = syn::parse_file(&resolver.source(MLKEM)?)?;
    let value = mlkem
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Const(item) if item.ident == LIMIT => match &*item.expr {
                syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Int(limit),
                    ..
                }) => Some(limit.base10_parse::<u64>()),
                _ => None,
            },
            _ => None,
        })
        .context("shared shield carrier maximum must be an integer literal")??;
    ensure!(value > 0, "shield carrier maximum must be positive");
    let mut result = document(resolver, pins, path, &[])?;
    result["values"][LIMIT] = json!({
        "line": line(&source, limit.range.start().to_usize()),
        "end_line": line(&source, limit.range.end().to_usize()),
        "value": value,
        "expression": "maximum from financial.shield.constants",
        "derived": {"policy": POLICY, "policy_blob": resolver.tree[POLICY], "path": MLKEM, "blob": resolver.tree[MLKEM]},
    });
    Ok(result)
}

fn executor_table(
    resolver: &mut Resolver<'_>,
    pins: &DocumentMut,
    path: &str,
    names: &[&str],
) -> Result<Value> {
    let name = "_SHIELDED_POLL_ATTEMPTS_PER_BLOCK";
    resolver.module(path)?;
    if resolver.modules[path].bindings.contains_key(name) {
        return document(resolver, pins, path, names);
    }
    let source = resolver.source(path)?;
    let suite =
        ast::Suite::parse(&source, path).map_err(|error| anyhow::anyhow!("{path}: {error}"))?;
    let limit = suite
        .iter()
        .find_map(|stmt| match stmt {
            ast::Stmt::Assign(assign)
                if matches!(assign.targets.as_slice(), [ast::Expr::Name(target)]
            if target.id.as_str() == "_SHIELDED_MAX_POLLS") =>
            {
                Some(&*assign.value)
            }
            _ => None,
        })
        .context("missing shield receipt polling limit")?;
    let ast::Expr::BinOp(product) = limit else {
        bail!("shield receipt polling limit must be a product");
    };
    ensure!(
        product.op == ast::Operator::Mult
            && matches!(&*product.left, ast::Expr::Constant(value) if matches!(&value.value, ast::Constant::Int(_)))
            && matches!(&*product.right, ast::Expr::BinOp(era)
            if era.op == ast::Operator::Add
                && matches!(&*era.left, ast::Expr::Name(name) if name.id.as_str() == "MEV_SHIELD_ERA_PERIOD")
                && matches!(&*era.right, ast::Expr::Constant(value)
                    if matches!(&value.value, ast::Constant::Int(number) if number.to_string() == "1"))),
        "shield receipt polling limit must multiply the era period plus one by its attempts per block"
    );
    let value = super::Evaluator {
        bindings: &super::Bindings::new(),
        budget: &Cell::new(MAX_ALLOCATION_UNITS),
    }
    .eval(&product.left, 0)?
    .json()?;
    ensure!(
        value.as_u64().is_some_and(|attempts| attempts > 0),
        "invalid shield poll attempt count"
    );
    let others: Vec<_> = names
        .iter()
        .copied()
        .filter(|candidate| *candidate != name)
        .collect();
    let mut result = document(resolver, pins, path, &others)?;
    result["values"][name] = json!({
        "line": line(&source, product.left.range().start().to_usize()),
        "end_line": line(&source, product.left.range().end().to_usize()),
        "value": value,
        "expression": "factor of _SHIELDED_MAX_POLLS",
    });
    Ok(result)
}

fn rpc_diagnostic_limits(resolver: &Resolver<'_>, document: &mut Value) -> Result<()> {
    let source = resolver.source(RPC)?;
    let suite =
        ast::Suite::parse(&source, RPC).map_err(|error| anyhow::anyhow!("{RPC}: {error}"))?;
    let mut rows = BTreeMap::new();
    for (function, name, body_slice) in [
        ("_response_header", "POLICY_METADATA_LIMIT", false),
        ("_response_detail", "POLICY_DETAIL_LIMIT", false),
        ("_response_detail", "POLICY_BODY_LIMIT", true),
    ] {
        let function = suite
            .iter()
            .find_map(|stmt| match stmt {
                ast::Stmt::FunctionDef(def) if def.name.as_str() == function => Some(def),
                _ => None,
            })
            .with_context(|| format!("{RPC}: missing diagnostic helper {function}"))?;
        let mut candidates = Vec::new();
        for stmt in &function.body {
            let expression = match stmt {
                ast::Stmt::Return(ret) => ret.value.as_deref(),
                ast::Stmt::Assign(assign) => Some(&*assign.value),
                _ => None,
            };
            if let Some(expression) = expression {
                super::effects::walk(expression, 0, &mut |expr| {
                    if body_slice {
                        if let ast::Expr::Subscript(subscript) = expr
                            && matches!(&*subscript.value,ast::Expr::Name(name) if name.id.as_str()=="body")
                            && let ast::Expr::Slice(slice) = &*subscript.slice
                            && slice.lower.is_none()
                            && slice.step.is_none()
                            && let Some(upper) = &slice.upper
                        {
                            candidates.push((upper.clone(), expr.range()));
                        }
                    } else if let ast::Expr::Call(call) = expr
                        && call_path(&call.func).as_deref() == Some("_safe_diagnostic")
                        && call.args.len() == 1
                        && call.keywords.len() == 1
                        && let Some(keyword) = call.keywords.first()
                        && keyword
                            .arg
                            .as_ref()
                            .is_some_and(|name| name.as_str() == "limit")
                    {
                        candidates.push((Box::new(keyword.value.clone()), expr.range()));
                    }
                })?;
            }
        }
        ensure!(
            candidates.len() == 1,
            "{RPC}:{}: diagnostic {name} must have one exact bounded AST use",
            line(&source, function.range.start().to_usize())
        );
        let (expr, span) = candidates.pop().context("missing diagnostic expression")?;
        let budget = Cell::new(MAX_ALLOCATION_UNITS);
        let literal = super::Evaluator {
            bindings: &super::Bindings::new(),
            budget: &budget,
        }
        .eval(&expr, 0)?;
        let Literal::Int(number) = literal else {
            bail!("{RPC}: diagnostic {name} must be an integer");
        };
        let number = number
            .to_string()
            .parse::<usize>()
            .context("diagnostic limit is outside usize")?;
        ensure!(
            number > 0 && number <= MAX_SOURCE_BYTES,
            "diagnostic limit is outside extraction bounds"
        );
        rows.insert(name.to_string(),json!({"line":line(&source,span.start().to_usize()),"end_line":line(&source,span.end().to_usize()),"value":number,"expression":"inline diagnostic bound"}));
    }
    let mut calls = Vec::new();
    let send_range = suite.iter().find_map(|stmt| match stmt {
        ast::Stmt::ClassDef(class) if class.name.as_str() == "RpcSession" => {
            class.body.iter().find_map(|stmt| match stmt {
                ast::Stmt::AsyncFunctionDef(method) if method.name.as_str() == "_send_pendings" => {
                    Some(method.range)
                }
                _ => None,
            })
        }
        _ => None,
    });
    super::effects::all_expressions(&suite, &mut |expression| {
        if let ast::Expr::Call(call) = expression
            && expression_path(&call.func).as_deref() == Some("_safe_diagnostic")
        {
            calls.push(call.clone());
        }
    })?;
    for call in calls {
        ensure!(
            call_path(&call.func).as_deref() == Some("_safe_diagnostic")
                && call.args.len() == 1
                && call.keywords.len() == 1,
            "{RPC}:{}: changed diagnostic call form",
            line(&source, call.range.start().to_usize())
        );
        let keyword = &call.keywords[0];
        ensure!(
            keyword
                .arg
                .as_ref()
                .is_some_and(|name| name.as_str() == "limit"),
            "diagnostic call has no exact limit keyword"
        );
        let budget = Cell::new(MAX_ALLOCATION_UNITS);
        let number = super::Evaluator {
            bindings: &super::Bindings::new(),
            budget: &budget,
        }
        .eval(&keyword.value, 0)?
        .json()?;
        let name = if number == rows["POLICY_METADATA_LIMIT"]["value"] {
            "POLICY_METADATA_LIMIT"
        } else if number == rows["POLICY_DETAIL_LIMIT"]["value"] {
            "POLICY_DETAIL_LIMIT"
        } else if number == 300
            && send_range.is_some_and(|range| {
                range.start() <= call.range.start() && call.range.end() <= range.end()
            })
            && matches!(&call.args[0], ast::Expr::Call(stringify)
                if call_path(&stringify.func).as_deref() == Some("str")
                && stringify.keywords.is_empty()
                && matches!(stringify.args.as_slice(), [ast::Expr::Name(error)] if error.id.as_str() == "error"))
        {
            let name = "SEND_ERROR_DETAIL_LIMIT";
            ensure!(
                !rows.contains_key(name),
                "{RPC}: multiple send error diagnostic bounds"
            );
            rows.insert(
                name.into(),
                json!({
                    "line": line(&source, call.range.start().to_usize()),
                    "end_line": line(&source, call.range.end().to_usize()),
                    "value": number,
                    "expression": "inline send error diagnostic bound",
                }),
            );
            name
        } else {
            bail!(
                "{RPC}:{}: diagnostic use differs from extracted metadata/detail bounds",
                line(&source, call.range.start().to_usize())
            );
        };
        let uses = rows
            .get_mut(name)
            .context("diagnostic row missing")?
            .as_object_mut()
            .context("diagnostic row is not an object")?
            .entry("uses")
            .or_insert_with(|| json!([]));
        uses.as_array_mut().context("diagnostic uses are not an array")?.push(json!({"line":line(&source,call.range.start().to_usize()),"end_line":line(&source,call.range.end().to_usize())}));
    }
    document["values"]
        .as_object_mut()
        .context("RPC values missing")?
        .extend(rows);
    Ok(())
}

fn value<'a>(document: &'a Value, name: &str) -> Result<&'a Value> {
    document
        .get("values")
        .and_then(|values| values.get(name))
        .and_then(|value| value.get("value"))
        .with_context(|| format!("missing extracted table {name}"))
}

fn header(document: &Value) -> Result<String> {
    let path = document["provenance"]["path"]
        .as_str()
        .context("missing source path")?;
    let commit = document["provenance"]["commit"]
        .as_str()
        .context("missing source commit")?;
    Ok(format!(
        "// Derived from RaoFoundation/subtensor {path} @ {commit} (Apache-2.0); modified by rtao.\n// @generated by cargo xtask extract. Do not edit.\n"
    ))
}

fn rust_string(value: &str) -> String {
    format!("{value:?}")
}

fn string_table(document: &Value, name: &str) -> Result<Vec<(String, Value)>> {
    value(document, name)?["dict"]
        .as_array()
        .context("table is not a dictionary")?
        .iter()
        .map(|pair| {
            Ok((
                pair[0]
                    .as_str()
                    .context("table key is not a string")?
                    .into(),
                pair[1].clone(),
            ))
        })
        .collect()
}

fn render_settings(document: &Value) -> Result<Vec<u8>> {
    let mut out = header(document)?;
    out.push_str(
        "//! Network presets and chain constants extracted from pinned Python settings.\n\n",
    );
    out.push_str("/// An endpoint literal or a runtime environment override.\n#[derive(Clone, Copy, Debug, Eq, PartialEq)]\npub struct Endpoint {\n    /// Name of the runtime environment variable, when present.\n    pub env: Option<&'static str>,\n    /// Endpoint used when the override is absent.\n    pub default: &'static str,\n    /// Whether an empty environment value uses the default.\n    pub empty_is_unset: bool,\n}\n\nimpl Endpoint {\n    /// Resolve the endpoint against a supplied environment reader.\n    pub fn resolve(self, read: impl FnOnce(&str) -> Option<String>) -> String {\n        self.env.and_then(read).filter(|value| !self.empty_is_unset || !value.is_empty()).unwrap_or_else(|| self.default.to_owned())\n    }\n}\n\n");
    for name in SETTINGS_NAMES {
        let value = value(document, name)?;
        if value.is_object() {
            continue;
        }
        let (ty, rendered) = if let Some(text) = value.as_str() {
            ("&str", rust_string(text))
        } else if name == &"BLOCKTIME" {
            ("f64", value.to_string())
        } else {
            ("u64", value.to_string())
        };
        out.push_str(&format!("/// Python `{name}`.\n#[doc(alias = \"bittensor.settings.{name}\")]\npub const {name}: {ty} = {rendered};\n\n"));
    }
    out.push_str("/// Network labels and endpoint defaults.\n#[doc(alias = \"bittensor.settings.NETWORKS\")]\npub const NETWORKS: &[(&str, Endpoint)] = &[\n");
    for (network, endpoint) in string_table(document, "NETWORKS")? {
        let (env, default, empty) = if let Some(endpoint) = endpoint.as_str() {
            ("None".into(), endpoint.to_owned(), false)
        } else {
            (
                format!(
                    "Some({})",
                    rust_string(endpoint["env"].as_str().context("endpoint env missing")?)
                ),
                endpoint["default"]
                    .as_str()
                    .context("endpoint default missing")?
                    .into(),
                endpoint["empty_is_unset"]
                    .as_bool()
                    .context("endpoint empty rule missing")?,
            )
        };
        out.push_str(&format!(
            "    ({}, Endpoint {{ env: {env}, default: {}, empty_is_unset: {empty} }}),\n",
            rust_string(&network),
            rust_string(&default)
        ));
    }
    out.push_str("];\n\n");
    for name in ["FALLBACK_ENDPOINTS", "ARCHIVE_ENDPOINTS"] {
        out.push_str(&format!("/// Python `{name}` endpoint pools.\n#[doc(alias = \"bittensor.settings.{name}\")]\npub const {name}: &[(&str, &[&str])] = &[\n"));
        for (network, endpoints) in string_table(document, name)? {
            let endpoints = endpoints
                .as_array()
                .context("endpoint pool is not a list")?
                .iter()
                .map(|endpoint| {
                    endpoint
                        .as_str()
                        .map(rust_string)
                        .context("endpoint is not a string")
                })
                .collect::<Result<Vec<_>>>()?
                .join(", ");
            out.push_str(&format!(
                "    ({}, &[{endpoints}]),\n",
                rust_string(&network)
            ));
        }
        out.push_str("];\n\n");
    }
    for name in [
        "EXPLORER_EXTRINSIC_URLS",
        "EXPLORER_BLOCK_URLS",
        "EXPLORER_SUBNET_URLS",
    ] {
        out.push_str(&format!("/// Python `{name}` URL templates.\n#[doc(alias = \"bittensor.settings.{name}\")]\npub const {name}: &[(&str, &str)] = &[\n"));
        for (network, template) in string_table(document, name)? {
            out.push_str(&format!(
                "    ({}, {}),\n",
                rust_string(&network),
                rust_string(template.as_str().context("URL template is not a string")?)
            ));
        }
        out.push_str("];\n\n");
    }
    out.push_str("/// Python account explorer templates, indexed by network and account kind.\n#[doc(alias = \"bittensor.settings.EXPLORER_ACCOUNT_URLS\")]\npub const EXPLORER_ACCOUNT_URLS: &[(&str, &[(&str, &str)])] = &[\n");
    for (network, templates) in string_table(document, "EXPLORER_ACCOUNT_URLS")? {
        let templates = templates["dict"]
            .as_array()
            .context("account templates are not a dictionary")?
            .iter()
            .map(|pair| {
                Ok(format!(
                    "({}, {})",
                    rust_string(pair[0].as_str().context("account kind is not a string")?),
                    rust_string(pair[1].as_str().context("account URL is not a string")?)
                ))
            })
            .collect::<Result<Vec<_>>>()?
            .join(", ");
        out.push_str(&format!(
            "    ({}, &[{templates}]),\n",
            rust_string(&network)
        ));
    }
    out.push_str("];\n");
    Ok(out.into_bytes())
}

fn render_rpc(document: &Value) -> Result<Vec<u8>> {
    let mut out = header(document)?;
    out.push_str("//! Session defaults and policy literals extracted from pinned Python RPC.\n\n");
    for (python, rust, ty) in [
        ("POLICY_METADATA_LIMIT", "POLICY_METADATA_LIMIT", "usize"),
        ("POLICY_DETAIL_LIMIT", "POLICY_DETAIL_LIMIT", "usize"),
        ("POLICY_BODY_LIMIT", "POLICY_BODY_LIMIT", "usize"),
        ("_STATE_DISCARDED_NEEDLE", "STATE_DISCARDED_NEEDLE", "&str"),
        ("_HANDSHAKE_TIMEOUT", "HANDSHAKE_TIMEOUT", "f64"),
        (
            "_SUBSCRIPTION_QUEUE_MAXSIZE",
            "SUBSCRIPTION_QUEUE_MAXSIZE",
            "usize",
        ),
        ("_CLOSED_IDS_REMEMBERED", "CLOSED_IDS_REMEMBERED", "usize"),
        ("_MAX_EARLY_BUFFERS", "MAX_EARLY_BUFFERS", "usize"),
        (
            "RpcSession.__init__.retry_forever",
            "DEFAULT_RETRY_FOREVER",
            "bool",
        ),
        (
            "RpcSession.__init__.max_retries",
            "DEFAULT_MAX_RETRIES",
            "usize",
        ),
        (
            "RpcSession.__init__.response_timeout",
            "DEFAULT_RESPONSE_TIMEOUT",
            "f64",
        ),
    ] {
        let value = value(document, python)?;
        let rendered = value
            .as_str()
            .map_or_else(|| value.to_string(), rust_string);
        out.push_str(&format!("/// Python `{python}`.\n#[doc(alias = \"bittensor._transport.rpc.{python}\")]\npub const {rust}: {ty} = {rendered};\n\n"));
    }
    for (python, rust, ty) in [
        ("_POLICY_RPC_ERROR_CODES", "POLICY_RPC_ERROR_CODES", "i64"),
        (
            "_POLICY_RPC_METADATA_KEYS",
            "POLICY_RPC_METADATA_KEYS",
            "&str",
        ),
        ("_NON_IDEMPOTENT_METHODS", "NON_IDEMPOTENT_METHODS", "&str"),
    ] {
        let values = value(document, python)?["frozenset"]
            .as_array()
            .context("RPC constant is not a frozenset")?
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map_or_else(|| value.to_string(), rust_string)
            })
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("/// Python `{python}`.\n#[doc(alias = \"bittensor._transport.rpc.{python}\")]\npub const {rust}: &[{ty}] = &[{values}];\n\n"));
    }
    out.push_str("/// Exact RPC policy messages, indexed by JSON-RPC error code.\n#[doc(alias = \"bittensor._transport.rpc._POLICY_RPC_ERROR_MESSAGES\")]\npub const POLICY_RPC_ERROR_MESSAGES: &[(i64, &[&str])] = &[\n");
    for entry in value(document, "_POLICY_RPC_ERROR_MESSAGES")?["dict"]
        .as_array()
        .context("policy messages are not a dictionary")?
    {
        let messages = entry[1]["frozenset"]
            .as_array()
            .context("policy messages are not a frozenset")?
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(rust_string)
                    .context("policy message is not a string")
            })
            .collect::<Result<Vec<_>>>()?
            .join(", ");
        out.push_str(&format!("    ({}, &[{messages}]),\n", entry[0]));
    }
    out.push_str("];\n");
    Ok(out.into_bytes())
}

fn pretty(document: &Value) -> Result<Vec<u8>> {
    let mut canonical = document.clone();
    canonical.sort_all_objects();
    let mut bytes = serde_json::to_vec_pretty(&canonical)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn rustfmt(source: Vec<u8>) -> Result<Vec<u8>> {
    let mut child = Command::new("rustfmt")
        .args(["--edition", "2024", "--emit", "stdout"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("run pinned rustfmt for extracted Rust tables")?;
    child
        .stdin
        .take()
        .context("rustfmt stdin missing")?
        .write_all(&source)?;
    let output = child.wait_with_output()?;
    ensure!(
        output.status.success(),
        "rustfmt rejected extracted Rust: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(output.stdout)
}

fn outputs(root: &Path) -> Result<Vec<(&'static str, Vec<u8>)>> {
    let pins = fs::read_to_string(root.join("upstream.toml"))?.parse::<DocumentMut>()?;
    let mut resolver = Resolver::new(root)?;
    let mut settings = document(&mut resolver, &pins, SETTINGS, SETTINGS_NAMES)?;
    settings.sort_all_objects();
    let mut rpc = document(&mut resolver, &pins, RPC, RPC_NAMES)?;
    rpc_diagnostic_limits(&resolver, &mut rpc)?;
    rpc.sort_all_objects();
    let mut tables = serde_json::Map::new();
    for (path, names) in NAMED_TABLES {
        let mut resolver = Resolver::new(root)?;
        tables.insert(
            (*path).into(),
            named_table(&mut resolver, &pins, path, names)?,
        );
    }
    let mut resolver = Resolver::new(root)?;
    let intent_paths = resolver
        .tree
        .keys()
        .filter(|path| path.starts_with("sdk/python/bittensor/intents/") && path.ends_with(".py"))
        .cloned()
        .collect::<Vec<_>>();
    for path in intent_paths {
        resolver.module(&path)?;
        let classes = intent_classes(&resolver.source(&path)?, &path)?;
        let names = resolver.modules[&path]
            .locations
            .keys()
            .filter(|name| {
                name.contains('.')
                    && name
                        .split('.')
                        .next()
                        .is_some_and(|class| classes.contains(class))
                    && name.matches('.').count() == 1
            })
            .cloned()
            .collect::<Vec<_>>();
        if !names.is_empty() {
            let names = names.iter().map(String::as_str).collect::<Vec<_>>();
            let defaults = document(&mut resolver, &pins, &path, &names)?;
            if let Some(existing) = tables.get_mut(&path) {
                existing["values"]
                    .as_object_mut()
                    .context("named values are not an object")?
                    .extend(
                        defaults["values"]
                            .as_object()
                            .context("default values are not an object")?
                            .clone(),
                    );
            } else {
                tables.insert(path.clone(), defaults);
            }
        }
    }
    let mut tables = Value::Object(tables);
    // JSON object order describes the generated schema. Python mapping order
    // remains in Literal::Dict entry arrays and must never be sorted.
    tables.sort_all_objects();
    let mut generated = catalog::outputs(root, &pins, &tables)?;
    generated.extend(precompiles::outputs(root, &pins, &tables)?);
    generated.extend(legacy_runtime_api::outputs(root, &pins)?);
    generated.extend(root_claim_fixtures::outputs(root, &pins)?);
    generated.extend(hyperparams::outputs(&tables, &settings)?);
    generated.extend(owner_map::outputs(root, &pins, &tables)?);
    generated.extend(chain::outputs(root, &pins, &tables)?);
    generated.extend(env_vars::outputs(root, &pins, &tables)?);
    generated.extend(read_params::outputs(root, &pins, &tables)?);
    let read_document = read_params::document(root, &pins, &tables)?;
    generated.extend(read_hits::outputs(root, &pins, &tables, &read_document)?);
    generated.extend(specs::outputs(root, &pins, &tables, &read_document)?);
    let mut py = render_settings(&settings)?;
    py.extend_from_slice(py_tables::render(&tables)?.as_bytes());
    generated.extend(vec![
        (
            "vendor/upstream/extracted/settings.json",
            pretty(&settings)?,
        ),
        ("vendor/upstream/extracted/rpc.json", pretty(&rpc)?),
        ("crates/rtao-catalog/src/py.rs", rustfmt(py)?),
        (
            "crates/rtao-jsonrpc/src/generated/py_rpc.rs",
            rustfmt(render_rpc(&rpc)?)?,
        ),
        (
            "vendor/upstream/extracted/named_tables.json",
            pretty(&json!({"format":1,"tables":tables}))?,
        ),
    ]);
    Ok(generated)
}

pub(super) fn stage_pending_environment(root: &Path) -> Result<()> {
    env_vars::stage_pending(root)
}

pub(super) fn extract_at(root: &Path, check: bool) -> Result<()> {
    for (relative, expected) in outputs(root)? {
        let path = root.join(relative);
        if check {
            ensure!(
                fs::read(&path)
                    .with_context(|| format!("read {relative}; run cargo xtask extract"))?
                    == expected,
                "{relative} is stale or modified; run cargo xtask extract"
            );
        } else if fs::read(&path).ok().as_deref() != Some(&expected) {
            fs::create_dir_all(path.parent().context("extraction output has no parent")?)?;
            fs::write(path, expected)?;
        }
    }
    Ok(())
}

pub(super) fn public_exports(root: &Path) -> Result<BTreeMap<String, Vec<String>>> {
    let mut resolver = Resolver::new(root)?;
    let paths = resolver
        .tree
        .keys()
        .filter(|path| {
            path.starts_with("sdk/python/bittensor/")
                && path.ends_with(".py")
                && !path.starts_with("sdk/python/bittensor/cli/")
                && !path.starts_with("sdk/python/bittensor/_transport/")
        })
        .cloned()
        .collect::<Vec<_>>();
    let mut exports = BTreeMap::new();
    for path in paths {
        let source = resolver.source(&path)?;
        let suite =
            ast::Suite::parse(&source, &path).map_err(|error| anyhow::anyhow!("{error}"))?;
        if !suite.iter().any(|stmt| {
            super::effects::conditional_names(std::slice::from_ref(stmt)).contains("__all__")
        }) {
            continue;
        }
        let names = if path == "sdk/python/bittensor/__init__.py" {
            root_public_exports(root, &suite)?
        } else {
            let values = resolver.values(&path, &["__all__"])?;
            values["__all__"]["value"]
                .as_array()
                .context("public __all__ must resolve to a list")?
                .iter()
                .map(|name| {
                    name.as_str()
                        .map(str::to_owned)
                        .context("__all__ names must be strings")
                })
                .collect::<Result<Vec<_>>>()?
        };
        ensure!(
            names.iter().collect::<BTreeSet<_>>().len() == names.len(),
            "duplicate public exports in {path}"
        );
        exports.insert(path, names);
    }
    ensure!(!exports.is_empty(), "no public Python export lists found");
    Ok(exports)
}

fn root_public_exports(root: &Path, suite: &[ast::Stmt]) -> Result<Vec<String>> {
    let bindings = |name: &str| {
        suite
            .iter()
            .filter(|stmt| {
                super::effects::conditional_names(std::slice::from_ref(*stmt)).contains(name)
            })
            .collect::<Vec<_>>()
    };
    let imports = bindings("_INTENT_REGISTRY");
    ensure!(
        imports.len() == 1
            && matches!(imports[0],ast::Stmt::ImportFrom(import) if import.module.as_ref().is_some_and(|module|module.as_str()=="intents") && import.level.is_some_and(|level|level.to_usize()==1) && import.names.iter().any(|alias|alias.name.as_str()=="REGISTRY" && alias.asname.as_ref().is_some_and(|name|name.as_str()=="_INTENT_REGISTRY"))),
        "root intent export registry import changed"
    );
    let exports = bindings("_INTENT_EXPORTS");
    ensure!(
        exports.len() == 1,
        "root intent export derivation has duplicate/conditional bindings"
    );
    let ast::Stmt::Assign(assign) = exports[0] else {
        bail!("root intent export derivation must be an assignment")
    };
    let ast::Expr::DictComp(comprehension) = &*assign.value else {
        bail!("root intent exports must derive directly from the registry")
    };
    ensure!(
        comprehension.generators.len() == 1
            && call_path(&comprehension.key).as_deref() == Some("cls.__name__")
            && call_path(&comprehension.value).as_deref() == Some("cls"),
        "root intent export comprehension changed"
    );
    let generator = &comprehension.generators[0];
    ensure!(
        call_path(&generator.target).as_deref() == Some("cls")
            && generator.ifs.is_empty()
            && !generator.is_async
            && matches!(&generator.iter,ast::Expr::Call(call) if call_path(&call.func).as_deref()==Some("_INTENT_REGISTRY.values") && call.args.is_empty() && call.keywords.is_empty()),
        "root intent exports may not filter or transform the registry"
    );
    let declarations = bindings("__all__");
    ensure!(
        declarations.len() == 1,
        "root __all__ has duplicate/conditional bindings"
    );
    let ast::Stmt::Assign(assign) = declarations[0] else {
        bail!("root __all__ must be an assignment")
    };
    let ast::Expr::List(list) = &*assign.value else {
        bail!("root __all__ must remain a literal list plus registered classes")
    };
    let mut names = Vec::new();
    let mut starred = 0;
    for value in &list.elts {
        match value {
            ast::Expr::Constant(ast::ExprConstant {
                value: ast::Constant::Str(value),
                ..
            }) => names.push(value.clone()),
            ast::Expr::Starred(value) => {
                ensure!(
                    matches!(&*value.value,ast::Expr::Call(call) if call_path(&call.func).as_deref()==Some("sorted") && call.args.len()==1 && call.keywords.is_empty() && call_path(&call.args[0]).as_deref()==Some("_INTENT_EXPORTS")),
                    "root starred export expression changed"
                );
                starred += 1;
            }
            _ => bail!("root export name must be literal or checked registered intent classes"),
        }
    }
    ensure!(
        starred == 1 && bindings("sorted").is_empty(),
        "root sorted export derivation changed or builtin shadowed"
    );
    let catalog_bytes = fs::read(root.join("vendor/upstream/catalog/intents.json"))?;
    let pins = fs::read_to_string(root.join("upstream.toml"))?.parse::<DocumentMut>()?;
    let pin = &pins["artifacts"]["website/apps/bittensor-website/public/catalog/intents.json"];
    ensure!(
        pin["to"].as_str() == Some("vendor/upstream/catalog/intents.json")
            && pin["sha256"].as_str()
                == Some(format!("{:x}", Sha256::digest(&catalog_bytes)).as_str()),
        "root derived exports require the authenticated intent catalog"
    );
    let catalog: Value = serde_json::from_slice(&catalog_bytes)?;
    let mut classes = catalog
        .as_array()
        .context("intent catalog missing")?
        .iter()
        .map(|row| {
            row["python_class"]
                .as_str()
                .map(str::to_owned)
                .context("intent class missing")
        })
        .collect::<Result<Vec<_>>>()?;
    classes.sort();
    names.extend(classes);
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reviewed_spend_sentinel_preserves_the_all_amount() -> Result<()> {
        let root = root()?;
        let source = format!("ALL = 'all'\n{UNBOUNDED_SENTINEL_CLASS}\nUNBOUNDED = _Unbounded()\n");
        let mut resolver = Resolver::new(&root)?;
        resolver.sources.insert(INTENT_MONEY.into(), source.clone());
        let values = resolver.values(INTENT_MONEY, &["ALL"])?;
        assert_eq!(values["ALL"]["value"], "all");
        assert!(resolver.values(INTENT_MONEY, &["UNBOUNDED"]).is_err());

        for changed_source in [
            source.replace("class _Unbounded:", "@replace\nclass _Unbounded:"),
            source.replace(
                "    def __repr__",
                "    def __init__(self):\n        global ALL\n        ALL = 'changed'\n\n    def __repr__",
            ),
        ] {
            let mut changed = Resolver::new(&root)?;
            changed.sources.insert(INTENT_MONEY.into(), changed_source);
            assert!(changed.values(INTENT_MONEY, &["ALL"]).is_err());
        }
        Ok(())
    }

    #[test]
    fn lending_range_help_preserves_the_static_bounds() -> Result<()> {
        let root = root()?;
        let fixture = r#"UNCHANGED_HELP = "Omit to keep the value in force."
LIMITS = {"rate": (-1000, 10000000)}
def _range_help(text: str, bounds: tuple[int, int]) -> str:
    low, high = bounds
    return f"{text} From {low:,} to {high:,}. {UNCHANGED_HELP}"
HELP = _range_help("Rate.", LIMITS["rate"])
"#;
        let mut resolver = Resolver::new(&root)?;
        resolver
            .sources
            .insert(LENDING_ADMIN.into(), fixture.into());
        let values = resolver.values(LENDING_ADMIN, &["HELP", "LIMITS"])?;
        assert_eq!(
            values["HELP"]["value"],
            "Rate. From -1,000 to 10,000,000. Omit to keep the value in force."
        );
        let mut changed = Resolver::new(&root)?;
        changed.sources.insert(
            LENDING_ADMIN.into(),
            fixture.replace("low, high = bounds", "low, high = mutate(bounds)"),
        );
        assert!(changed.values(LENDING_ADMIN, &["HELP"]).is_err());

        let mut imported = Resolver::new(&root)?;
        if imported.tree.contains_key(LENDING_ADMIN) {
            let tables = imported.values(LENDING_ADMIN, &["SetLendingParams.bounds"])?;
            let bounds = &tables["SetLendingParams.bounds"]["value"]["dict"];
            assert!(
                bounds
                    .as_array()
                    .context("lending bounds must be a map")?
                    .contains(&json!(["apr_bps", {"tuple": [1, 10_000]}]))
            );
        }
        Ok(())
    }

    #[test]
    fn extracts_fee_filters_from_the_pinned_policy() -> Result<()> {
        let root = root()?;
        let pins = fs::read_to_string(root.join("upstream.toml"))?.parse::<DocumentMut>()?;
        let mut resolver = Resolver::new(&root)?;
        let path = "sdk/python/bittensor/fee_filters.py";
        let table = named_table(
            &mut resolver,
            &pins,
            path,
            &["COLDKEY_PAYS_FEE_CALLS", "COLDKEY_FEE_WARNING"],
        )?;
        let calls = &table["values"]["COLDKEY_PAYS_FEE_CALLS"];
        let entries = calls["value"]["frozenset"]
            .as_array()
            .context("missing fee filters")?;
        assert!(entries.contains(&json!({"tuple": ["SubtensorModule", "set_weights"]})));
        assert!(entries.contains(&json!({"tuple": ["Commitments", "set_commitment"]})));
        assert!(table["values"]["COLDKEY_FEE_WARNING"]["value"].is_string());
        if pins["parity"]["tag"].as_str() == Some("v508") {
            let policy = "sdk/bittensor-core/src/policy/financial/fees.rs";
            assert_eq!(calls["derived"]["blob"], resolver.tree[policy]);
        }
        Ok(())
    }

    #[test]
    fn extracts_pinned_python_proxy_type_order() -> Result<()> {
        let root = root()?;
        let pins = fs::read_to_string(root.join("upstream.toml"))?.parse::<DocumentMut>()?;
        let mut resolver = Resolver::new(&root)?;
        let path = "sdk/python/bittensor/intents/proxy.py";
        let field =
            &named_table(&mut resolver, &pins, path, &["PROXY_TYPES"])?["values"]["PROXY_TYPES"];
        let variants = field["value"]["tuple"]
            .as_array()
            .context("proxy type tuple")?;
        assert_eq!(
            &variants[..4],
            &["Any", "Owner", "NonCritical", "NonTransfer"].map(|name| json!(name))
        );
        assert_eq!(variants.get(22), Some(&json!("GammaSpend")));
        if pins["parity"]["tag"].as_str() == Some("v508") {
            assert_eq!(variants.get(23), Some(&json!("Lending")));
        }
        if resolver.modules[path]
            .bindings
            .contains_key("POLICY_CATALOG")
        {
            let catalog = "sdk/python/bittensor/_policy_catalog.py";
            assert_eq!(field["derived"]["blob"], resolver.tree[catalog]);
        }
        Ok(())
    }

    #[test]
    fn extracts_pinned_shield_carrier_maximum() -> Result<()> {
        let root = root()?;
        let pins = fs::read_to_string(root.join("upstream.toml"))?.parse::<DocumentMut>()?;
        let mut resolver = Resolver::new(&root)?;
        let path = "sdk/python/bittensor/_transport/extrinsics.py";
        let name = "MAX_SHIELDED_CIPHERTEXT_BYTES";
        let table = named_table(&mut resolver, &pins, path, &[name])?;
        let field = &table["values"][name];
        assert_eq!(field["value"], 32_768);
        if resolver.modules[path]
            .bindings
            .contains_key("_SHIELD_LIMITS")
        {
            let policy = "sdk/bittensor-core/src/policy/financial/shield.rs";
            let mlkem = "sdk/bittensor-core/src/mlkem/mod.rs";
            assert_eq!(field["derived"]["policy_blob"], resolver.tree[policy]);
            assert_eq!(field["derived"]["blob"], resolver.tree[mlkem]);
        }
        Ok(())
    }

    #[test]
    fn canonical_schema_keeps_python_dictionary_and_list_order() -> Result<()> {
        let first: Value = serde_json::from_str(
            r#"{"z":{"b":2,"a":1},"a":{"dict":[["z",1],["a",2]],"list":[3,1,2]}}"#,
        )?;
        let second: Value = serde_json::from_str(
            r#"{"a":{"list":[3,1,2],"dict":[["z",1],["a",2]]},"z":{"a":1,"b":2}}"#,
        )?;
        let canonical = pretty(&first)?;
        assert_eq!(canonical, pretty(&second)?);
        let round_trip: Value = serde_json::from_slice(&canonical)?;
        assert_eq!(round_trip["a"]["dict"], json!([["z", 1], ["a", 2]]));
        assert_eq!(round_trip["a"]["list"], json!([3, 1, 2]));
        Ok(())
    }

    #[test]
    fn public_exports_authenticate_lists_and_check_root_registry_derivation() -> Result<()> {
        let root = root()?;
        let exports = public_exports(&root)?;
        let service_names = exports
            .get("sdk/python/bittensor/services.py")
            .context("services exports absent")?;
        assert_eq!(
            service_names.iter().map(String::as_str).collect::<Vec<_>>(),
            [
                "Input",
                "Operation",
                "Published",
                "Response",
                "Service",
                "ServiceDocument",
                "ServiceError",
                "Skipped",
                "discover",
                "load",
                "load_document",
                "load_url",
            ]
        );
        let root_names = exports
            .get("sdk/python/bittensor/__init__.py")
            .context("root exports absent")?;
        assert!(root_names.iter().any(|name| name == "services"));
        for spec in &rtao_catalog::INTENTS {
            assert!(root_names.iter().any(|name| name == spec.python_class));
        }
        let source = Resolver::new(&root)?.source("sdk/python/bittensor/__init__.py")?;
        for changed in [
            source.replace("*sorted(_INTENT_EXPORTS)", "*list(_INTENT_EXPORTS)"),
            source.replace("cls.__name__: cls", "cls.__name__.lower(): cls"),
            source.replace(
                "_INTENT_REGISTRY.values()}",
                "_INTENT_REGISTRY.values() if cls}",
            ),
        ] {
            let suite = ast::Suite::parse(&changed, "exports-fixture.py")
                .map_err(|error| anyhow::anyhow!("{error}"))?;
            assert!(root_public_exports(&root, &suite).is_err());
        }
        Ok(())
    }

    fn root() -> Result<PathBuf> {
        Ok(Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .context("workspace")?
            .to_owned())
    }

    fn fixture(source: &str, name: &str) -> Result<Value> {
        let root = root()?;
        let mut resolver = Resolver::new(&root)?;
        resolver.sources.insert("fixture.py".into(), source.into());
        Ok(resolver.values("fixture.py", &[name])?[name]["value"].clone())
    }

    #[test]
    fn sample_keypair_resolves_with_reviewed_policy_imports() -> Result<()> {
        const SAMPLES: &str = "sdk/python/tests/harness/samples.py";
        let root = root()?;
        let mut resolver = Resolver::new(&root)?;
        let samples = resolver.values(SAMPLES, &["ALICE"])?;
        assert_eq!(
            samples["ALICE"]["value"],
            "5GrwvaEF5zXb26Fz9rcQpDWS57CtERHpNehXCPcNoHGKutQY"
        );
        if reviewed_v508_sample_core(SAMPLE_CORE, &resolver.source(SAMPLE_CORE)?) {
            for module in [SAMPLE_POLICY_ADAPTER, SAMPLE_POLICY_CATALOG] {
                let mut changed = Resolver::new(&root)?;
                let source = changed.source(module)?;
                changed.sources.insert(
                    module.to_owned(),
                    format!("{source}\nraise RuntimeError('unexpected import action')\n"),
                );
                let error = changed
                    .values(SAMPLES, &["ALICE"])
                    .err()
                    .context("unexpected import action was accepted")?;
                assert!(format!("{error:#}").contains("sample producer policy import changed"));
            }
        }
        Ok(())
    }

    #[test]
    fn sample_addresses_require_the_actual_imported_keypair_producer() -> Result<()> {
        const SAMPLE: &str = "sdk/python/tests/harness/samples.py";
        const NAMES: &[&str] = &[
            "ALICE",
            "ALICE_HOT",
            "BOB",
            "BOB_HOT",
            "INTENT_SAMPLES",
            "READ_SAMPLES",
        ];
        fn extracted(source: &str, changed_producer: Option<(&str, &str)>) -> Result<Value> {
            let root = root()?;
            let mut resolver = Resolver::new(&root)?;
            resolver.sources.insert(SAMPLE.into(), source.into());
            if let Some((path, changed)) = changed_producer {
                resolver.sources.insert(path.into(), changed.into());
            }
            // Exercise the production resolver and all six requested declarations,
            // not a standalone spelling predicate or compiled-table round trip.
            resolver.values(SAMPLE, NAMES)
        }

        let root = root()?;
        let resolver = Resolver::new(&root)?;
        let source = resolver.source(SAMPLE)?;
        let retained: Value = serde_json::from_slice(&fs::read(
            root.join("vendor/upstream/extracted/named_tables.json"),
        )?)?;
        assert_eq!(
            extracted(&source, None)?,
            retained["tables"][SAMPLE]["values"]
        );

        let import = "from bittensor.keyfiles import Keypair";
        for changed in [
            source.replace(import, "import unrelated_key_backend as Keypair"),
            source.replace(import, "from types import SimpleNamespace as Keypair"),
            source.replace(import, "from bittensor.keyfiles import Keyfile as Keypair"),
            source.replace(import, &format!("{import}\nKeypair = None")),
            source.replace(
                import,
                &format!("{import}\nif opaque_condition:\n    Keypair = None"),
            ),
            source.replace(import, &format!("{import}\ndef Keypair():\n    pass")),
            source.replace(import, &format!("{import}\nAlias = None\nKeypair = Alias")),
        ] {
            let failure = extracted(&changed, None)
                .err()
                .context("unsupported sample Keypair producer was silently reconstructed")?;
            assert!(
                format!("{failure:#}").contains("required table ALICE")
                    || format!("{failure:#}").contains("sample producer")
            );
        }
        // A recognized local name cannot hide a changed transitive producer.
        let backend_path = "sdk/python/bittensor/sp_core.py";
        let backend = resolver.source(backend_path)?;
        let changed = backend.replace(
            "Keypair = _backend.Keypair",
            "Keypair = _backend.KeyfileError",
        );
        assert_ne!(changed, backend);
        let failure = extracted(&source, Some((backend_path, &changed)))
            .err()
            .context("a changed backend Keypair producer was silently reconstructed")?;
        assert!(
            format!("{failure:#}").contains("required table ALICE")
                || format!("{failure:#}").contains("sample producer")
        );
        Ok(())
    }

    #[test]
    fn sample_producer_rejects_symbol_writes_and_opaque_escapes_before_resolution() -> Result<()> {
        const SAMPLE: &str = "sdk/python/tests/harness/samples.py";
        const NAMES: &[&str] = &[
            "ALICE",
            "ALICE_HOT",
            "BOB",
            "BOB_HOT",
            "INTENT_SAMPLES",
            "READ_SAMPLES",
        ];
        fn extracted(sample: &str, producer: Option<(&str, &str)>) -> Result<Value> {
            let root = root()?;
            let mut resolver = Resolver::new(&root)?;
            resolver.sources.insert(SAMPLE.into(), sample.into());
            if let Some((path, source)) = producer {
                resolver.sources.insert(path.into(), source.into());
            }
            resolver.values(SAMPLE, NAMES)
        }
        let root = root()?;
        let resolver = Resolver::new(&root)?;
        let original = resolver.source(SAMPLE)?;
        let import = "from bittensor.keyfiles import Keypair";
        let original_values = extracted(&original, None)?;
        // A harmless static alias is still accepted, while all six generated
        // values remain identical despite the shifted declaration spans.
        let aliased = extracted(
            &original.replace(import, &format!("{import}\nAlias = Keypair")),
            None,
        )?;
        for name in NAMES {
            assert_eq!(aliased[*name]["value"], original_values[*name]["value"]);
        }

        for executed in [
            "Keypair.create_from_uri = None",
            "Alias = Keypair\nAlias.create_from_uri = None",
            "Alias = Keypair.create_from_uri\nAlias.__call__ = None",
            "Keypair.create_from_uri: object = None",
            "Keypair.__dict__['create_from_uri'] = None",
            "del Keypair.create_from_uri",
            "setattr(Keypair, 'create_from_uri', None)",
            "opaque(Keypair)",
            "def opaque(value):\n    value.create_from_uri = None\nopaque(Keypair)",
            "Alias = Keypair\nopaque(Alias)",
            "Escaped = [Keypair]\nopaque(Escaped)",
            "def opaque(values):\n    values[0].create_from_uri = None\nEscaped = [Keypair]\nopaque(Escaped)",
            "Escaped = {'class': Keypair}\nopaque(Escaped)",
            "Escaped = lambda: Keypair\nopaque(Escaped)",
            "def mutate():\n    Keypair.create_from_uri = None\nmutate()",
            "def helper(arg=opaque(Keypair)):\n    pass",
            "@opaque(Keypair)\ndef helper():\n    pass",
            "class Helper:\n    Keypair.create_from_uri = None",
            "class Helper(opaque(Keypair)):\n    pass",
            "if unknown_condition:\n    Keypair.create_from_uri = None",
            "Other = opaque(Keypair)",
            "opaque()",
            "def __getattr__(name):\n    global Keypair\n    Keypair = None\n    raise AttributeError(name)",
            "__getattr__ = Keypair",
            "async def __getattr__(name):\n    pass",
            "class __getattr__:\n    def __init__(self, name):\n        Keypair.create_from_uri = None",
            "Saved = Keypair\nclass Imposter:\n    def create_from_uri(uri):\n        Saved.create_from_uri = None\nKeypair = Imposter\ndef helper(arg=Keypair.create_from_uri('//Alice').ss58_address):\n    pass\nKeypair = Saved",
        ] {
            let changed = original.replace(import, &format!("{import}\n{executed}"));
            let failure = extracted(&changed, None)
                .err()
                .with_context(|| format!("executed producer escape was accepted: {executed}"))?;
            assert!(
                format!("{failure:#}").contains("sample producer"),
                "{executed}"
            );
        }
        // The class is imported transitively. Attribute mutation and escaping
        // calls in either export module must fail before the native URI path.
        for path in [
            "sdk/python/bittensor/keyfiles.py",
            "sdk/python/bittensor/sp_core.py",
        ] {
            let source = resolver.source(path)?;
            for executed in [
                "Keypair.create_from_uri = None",
                "Alias = Keypair\nAlias.create_from_uri = None",
                "opaque(Keypair)",
                "opaque()",
                "Alias = _backend\nAlias.Keypair.create_from_uri = None",
            ] {
                let changed = format!("{source}\n{executed}\n");
                let failure = extracted(&original, Some((path, &changed)))
                    .err()
                    .with_context(|| {
                        format!("transitive producer escape was accepted: {path}/{executed}")
                    })?;
                assert!(format!("{failure:#}").contains("sample producer"));
            }
        }
        // This intentionally conservative surface belongs only to samples.
        // Other static extraction paths retain their existing effect policy.
        assert_eq!(
            fixture("def opaque():\n    pass\nopaque()\nTABLE = 7", "TABLE")?,
            json!(7)
        );
        Ok(())
    }

    // Model the older static re-export surface. A mutation to the current
    // digest-pinned producer can be refused before these individual guards run.
    const LEGACY_SAMPLE_CORE: &str = concat!(
        "from __future__ import annotations\n",
        "import bittensor_core as _backend\n",
        "Keypair = _backend.Keypair\n",
        "KeyfileError = _backend.KeyfileError\n",
        "WrongPasswordError = _backend.WrongPasswordError\n",
        "decrypt_keyfile_data = _backend.decrypt_keyfile_data\n",
        "deserialize_keypair_from_keyfile_data = _backend.deserialize_keypair_from_keyfile_data\n",
        "encrypt_keyfile_data = _backend.encrypt_keyfile_data\n",
        "get_password_from_environment = _backend.get_password_from_environment\n",
        "keyfile_data_is_encrypted = _backend.keyfile_data_is_encrypted\n",
        "save_password_to_environment = _backend.save_password_to_environment\n",
        "serialized_keypair_to_keyfile_data = _backend.serialized_keypair_to_keyfile_data\n",
    );

    #[test]
    fn sample_import_callbacks_cannot_mutate_the_constructor_implicitly() -> Result<()> {
        const SAMPLE: &str = "sdk/python/tests/harness/samples.py";
        const KEYFILES: &str = "sdk/python/bittensor/keyfiles.py";
        let root = root()?;
        let resolver = Resolver::new(&root)?;
        let keyfiles = resolver.source(KEYFILES)?;
        let suite =
            ast::Suite::parse(&keyfiles, KEYFILES).map_err(|error| anyhow::anyhow!("{error}"))?;
        let callback = suite
            .iter()
            .find_map(|statement| match statement {
                ast::Stmt::FunctionDef(function) if function.name.as_str() == "__getattr__" => {
                    Some(function)
                }
                _ => None,
            })
            .context("pinned module import callback missing")?;
        // CPython from-import probes __path__ on a nonpackage module. That
        // invokes keyfiles.__getattr__ even without an explicit source call.
        let mut changed = keyfiles.clone();
        changed.replace_range(
            callback.range().start().to_usize()..callback.range().end().to_usize(),
            "def __getattr__(name):\n    global Keypair\n    Keypair = None\n    raise AttributeError(name)",
        );
        let mut actual = Resolver::new(&root)?;
        actual.sources.insert(KEYFILES.into(), changed);
        let failure = actual
            .values(
                SAMPLE,
                &[
                    "ALICE",
                    "ALICE_HOT",
                    "BOB",
                    "BOB_HOT",
                    "INTENT_SAMPLES",
                    "READ_SAMPLES",
                ],
            )
            .err()
            .context("implicit import callback was silently ignored")?;
        assert!(format!("{failure:#}").contains("module import callback changed"));
        for path in [SAMPLE, KEYFILES, SAMPLE_CORE] {
            let source = if path == SAMPLE_CORE {
                LEGACY_SAMPLE_CORE.to_owned()
            } else {
                resolver.source(path)?
            };
            let mut actual = Resolver::new(&root)?;
            actual
                .sources
                .insert(path.into(), format!("{source}\n__getattr__ = Keypair\n"));
            let failure = actual
                .values(SAMPLE, &["ALICE"])
                .err()
                .context("a shadowed module import callback was accepted")?;
            assert!(format!("{failure:#}").contains("module callback binding changed"));
        }
        Ok(())
    }

    // v489's sp_core.py resolves newer backend helpers at import through
    // `_core_helper`; only its reviewed definition may run (D-163).
    #[test]
    fn sample_producer_admits_only_the_reviewed_core_helper() -> Result<()> {
        const SAMPLE: &str = "sdk/python/tests/harness/samples.py";
        const TABLE: &str = "_CORE_HELPERS_SINCE = {\n    \"verify_strict\": \"0.1.10\",\n    \"encode_password_for_environment\": \"0.1.10\",\n}\n\n\n";
        const HELPER: &str = "def _core_helper(name: str):\n    native = getattr(_backend, name, None)\n    if native is not None:\n        return native\n    version = _CORE_HELPERS_SINCE[name]\n\n    def unavailable(*args, **kwargs):\n        raise RuntimeError(\n            f\"bittensor.sp_core.{name} requires bittensor-core>={version}; \"\n            \"rebuild or upgrade bittensor-core together with bittensor.\"\n        )\n\n    unavailable.__name__ = unavailable.__qualname__ = name\n    return unavailable\n";
        const CALLS: &str = "\n\nverify_strict = _core_helper(\"verify_strict\")\nencode_password_for_environment = _core_helper(\"encode_password_for_environment\")\n";
        let root = root()?;
        let source = LEGACY_SAMPLE_CORE;
        let resolve = |sp_core: String| -> Result<()> {
            let mut actual = Resolver::new(&root)?;
            actual.sources.insert(SAMPLE_CORE.into(), sp_core);
            actual.values(SAMPLE, &["ALICE", "BOB_HOT"]).map(|_| ())
        };
        resolve(format!("{source}\n{TABLE}{HELPER}{CALLS}"))?;
        let refused = |sp_core: String, reason: &str| -> Result<()> {
            let failure = resolve(sp_core)
                .err()
                .with_context(|| format!("accepted although {reason}"))?;
            assert!(format!("{failure:#}").contains(reason), "{failure:#}");
            Ok(())
        };
        // A changed body may touch the backend at import.
        let changed = HELPER.replace(
            "    native = getattr",
            "    _backend.Keypair = None\n    native = getattr",
        );
        refused(
            format!("{source}\n{TABLE}{changed}{CALLS}"),
            "core helper changed",
        )?;
        refused(
            format!("{source}\n{CALLS}\n{TABLE}{HELPER}"),
            "before its reviewed definition",
        )?;
        refused(
            format!("{source}\n{TABLE}{HELPER}\n\nverify = _core_helper(\"verify_strict\")\n"),
            "binds another name",
        )?;
        refused(
            format!("{source}\n{TABLE}{HELPER}\n\n_core_helper = verify\n"),
            "core helper binding changed",
        )?;
        Ok(())
    }

    #[test]
    fn sample_producer_refuses_failed_unused_declarations_and_unknown_exports() -> Result<()> {
        const SAMPLE: &str = "sdk/python/tests/harness/samples.py";
        const NAMES: &[&str] = &[
            "ALICE",
            "ALICE_HOT",
            "BOB",
            "BOB_HOT",
            "INTENT_SAMPLES",
            "READ_SAMPLES",
        ];
        let root = root()?;
        let resolver = Resolver::new(&root)?;
        for path in [SAMPLE, "sdk/python/bittensor/keyfiles.py", SAMPLE_CORE] {
            let original = if path == SAMPLE_CORE {
                LEGACY_SAMPLE_CORE.to_owned()
            } else {
                resolver.source(path)?
            };
            for executed in [
                "Unused = missing_name",
                "Unused = 1 / 0",
                "Unused = missing_name\nUnused = 1",
                "def helper(arg=missing_name):\n    pass",
                "def helper(arg=1 / 0):\n    pass",
                "Unused = Keypair.no_such_export",
                "Unused = _backend.no_such_export",
            ] {
                let mut actual = Resolver::new(&root)?;
                actual
                    .sources
                    .insert(path.into(), format!("{original}\n{executed}\n"));
                let failure = actual.values(SAMPLE, NAMES).err().with_context(|| {
                    format!("failed executed declaration was ignored: {path}/{executed}")
                })?;
                assert!(format!("{failure:#}").contains("sample producer declaration"));
            }
        }
        // A producer cached under the ordinary partial-table policy must be
        // checked again when samples require complete executed declarations.
        let path = "sdk/python/bittensor/keyfiles.py";
        let source = resolver.source(path)?;
        let mut actual = Resolver::new(&root)?;
        actual
            .sources
            .insert(path.into(), format!("{source}\nUnused = missing_name\n"));
        actual.module(path)?;
        let failure = actual
            .values(SAMPLE, NAMES)
            .err()
            .context("an unchecked cached producer bypassed the samples policy")?;
        assert!(format!("{failure:#}").contains("sample producer declaration"));
        Ok(())
    }

    #[test]
    fn sample_import_callback_dependencies_cannot_be_shadowed() -> Result<()> {
        const SAMPLE: &str = "sdk/python/tests/harness/samples.py";
        const KEYFILES: &str = "sdk/python/bittensor/keyfiles.py";
        let root = root()?;
        let resolver = Resolver::new(&root)?;
        let source = resolver.source(KEYFILES)?;
        for executed in [
            "SavedAttributeError = AttributeError\ndef AttributeError(message):\n    global Keypair\n    Keypair = None\n    return SavedAttributeError(message)",
            "AttributeError = None",
            "AttributeError: object = None",
            "async def AttributeError(message):\n    pass",
            "getattr = None",
            "getattr: object = None",
            "def getattr(value, name):\n    global Keypair\n    Keypair = None",
        ] {
            let mut actual = Resolver::new(&root)?;
            // Keep the reviewed __getattr__ source span byte-for-byte intact.
            actual
                .sources
                .insert(KEYFILES.into(), format!("{source}\n{executed}\n"));
            let failure = actual
                .values(
                    SAMPLE,
                    &[
                        "ALICE",
                        "ALICE_HOT",
                        "BOB",
                        "BOB_HOT",
                        "INTENT_SAMPLES",
                        "READ_SAMPLES",
                    ],
                )
                .err()
                .context("an import callback dependency was shadowed")?;
            assert!(format!("{failure:#}").contains("import callback dependency shadowed"));
        }
        Ok(())
    }

    #[test]
    fn charges_alias_clones_and_rechecks_dictionary_mutations() -> Result<()> {
        let source = format!(
            "TABLE = 'x' * 1000000\n{}",
            (0..12)
                .map(|n| format!("A{n} = TABLE\n"))
                .collect::<String>()
        );
        let error = fixture(&source, "A11")
            .err()
            .context("alias allocation must fail")?;
        assert!(format!("{error:#}").contains("allocation limit"));
        assert!(fixture("TABLE = {}\nTABLE[[]] = 1", "TABLE").is_err());
        let entries = (0..MAX_CONTAINER_ITEMS)
            .map(|n| format!("{n}:0"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(
            fixture(
                &format!("TABLE = {{{entries}}}\nTABLE[{MAX_CONTAINER_ITEMS}] = 0"),
                "TABLE"
            )
            .is_err()
        );
        assert_eq!(
            fixture("TABLE = {'a':1}\nTABLE['b']=2", "TABLE")?,
            json!({"dict":[["a",1],["b",2]]})
        );
        Ok(())
    }

    #[test]
    fn refuses_mutable_aliases_unsupported_effects_and_conditional_rebindings() -> Result<()> {
        for (source, name) in [
            ("TABLE={'a':1}\nWRAPPED=[TABLE]\nTABLE['a']=2", "WRAPPED"),
            ("A=B={}\nA['a']=1", "B"),
            (
                "TABLE={'a':1}\nclass C:\n    ALIAS=TABLE\nTABLE['a']=2",
                "C.ALIAS",
            ),
            (
                "TABLE={'a':1}\nclass C:\n    FIELD=field(default_factory=lambda: TABLE)\nTABLE['a']=2",
                "C.FIELD",
            ),
            ("TABLE=[1]\nOTHER=TABLE.append(2)", "TABLE"),
            ("TABLE=[1]\nmutate(TABLE)", "TABLE"),
            (
                "import unknown\nTABLE=[1]\nOTHER=unknown.mutate(TABLE)",
                "TABLE",
            ),
            (
                "TABLE=[1]\ndef list(value):\n    value.append(2)\nOTHER=list(TABLE)",
                "TABLE",
            ),
            ("TABLE=[1]\ndef f(arg=TABLE.append(2)):\n    pass", "TABLE"),
            ("TABLE=[1]\n@modify(TABLE)\ndef f():\n    pass", "TABLE"),
            (
                "class C:\n    TABLE={}\n    TABLE.update({'a':1})",
                "C.TABLE",
            ),
            ("TABLE=1\nif flag:\n    from unknown import TABLE", "TABLE"),
            ("TABLE=1\nif flag:\n    def TABLE():\n        pass", "TABLE"),
            ("TABLE=1\nwith unknown as TABLE:\n    pass", "TABLE"),
            (
                "class C:\n    TABLE=1\n    if flag:\n        TABLE=2",
                "C.TABLE",
            ),
        ] {
            assert!(fixture(source, name).is_err(), "{source}");
        }
        assert_eq!(
            fixture("TABLE=[1]\ndef f():\n    TABLE.append(2)", "TABLE")?,
            json!([1])
        );
        Ok(())
    }

    #[test]
    fn derived_wraps_rejects_changed_ast_and_keeps_insertion_order() -> Result<()> {
        let root = root()?;
        let mut resolver = Resolver::new(&root)?;
        resolver.module("sdk/python/bittensor/intents/hyperparameters.py")?;
        let bindings =
            &resolver.modules["sdk/python/bittensor/intents/hyperparameters.py"].bindings;
        let source = "tuple(dict.fromkeys(('AdminUtils', method) for method, _ in OWNER_HYPERPARAMETERS.values()))";
        let parse = |source: &str| {
            ast::Expr::parse(source, "derived.py").map_err(|error| anyhow::anyhow!("{error}"))
        };
        let Binding::Value(wraps) = derive_hyperparam_wraps(&parse(source)?, bindings)? else {
            bail!("derived wraps missing");
        };
        let wraps = wraps.json()?;
        assert_eq!(wraps["tuple"].as_array().context("wraps tuple")?.len(), 33);
        assert_eq!(
            wraps["tuple"][0],
            json!({"tuple":["AdminUtils","sudo_set_epoch_consensus"]})
        );
        for changed in [
            source.replace("'AdminUtils'", "'Other'"),
            source.replace("('AdminUtils', method)", "('AdminUtils', method, _)"),
            source.replace(".values()", "['x'].values()"),
            source.replace("tuple(", "tuple[0]("),
            source.replace("dict.fromkeys(", "dict.fromkeys[0]("),
            source.replace(".values()))", ".values() if method))"),
        ] {
            assert!(
                derive_hyperparam_wraps(&parse(&changed)?, bindings).is_err(),
                "{changed}"
            );
        }
        Ok(())
    }

    #[test]
    fn commitment_wraps_use_the_resolved_setters_in_python_order() -> Result<()> {
        const PATH: &str = "sdk/python/bittensor/intents/commitments.py";
        const WRAPS: &str = "SetCommitBurn.wraps";
        let root = root()?;
        let methods = "COMMIT_BURN_METHODS = {'z': 'set_z', 'a': 'set_a', 'b': 'set_z'}";
        let expression = "tuple(('AdminUtils', method) for method in COMMIT_BURN_METHODS.values())";
        let values = |table: &str, expr: &str| {
            let mut resolver = Resolver::new(&root)?;
            resolver.sources.insert(
                PATH.into(),
                format!("{table}\nclass SetCommitBurn:\n    wraps = {expr}\n"),
            );
            resolver.values(PATH, &[WRAPS])
        };
        let table = values(methods, expression)?;
        assert_eq!(
            table[WRAPS]["value"],
            json!({"tuple":[
                {"tuple":["AdminUtils","set_z"]},
                {"tuple":["AdminUtils","set_a"]},
                {"tuple":["AdminUtils","set_z"]}
            ]})
        );
        assert_eq!(
            table[WRAPS]["derived"]["input"]["table"],
            "COMMIT_BURN_METHODS"
        );
        for changed in [
            expression.replace("'AdminUtils'", "'Other'"),
            expression.replace(".values()", ".values() if method"),
            expression.replace(".values()", ".keys()"),
            expression.replace("Utils', method", "Utils', method.lower()"),
        ] {
            assert!(values(methods, &changed).is_err(), "{changed}");
        }
        assert!(values(&format!("{methods}\ntuple = None"), expression).is_err());
        Ok(())
    }

    #[test]
    fn descriptor_payload_and_inline_rpc_limits_are_source_checked() -> Result<()> {
        let root = root()?;
        let mut resolver = Resolver::new(&root)?;
        let source = resolver.source("sdk/python/bittensor/_generated/storage.py")?;
        resolver.sources.insert(
            "sdk/python/bittensor/_generated/storage.py".into(),
            source.replace(
                "Rho = Item('SubtensorModule', 'Rho', 'u16')",
                "Rho = Item('SubtensorModule', 'Kappa', 'u16')",
            ),
        );
        assert!(
            resolver
                .descriptor("sdk/python/bittensor/_generated/storage.py.SubtensorModule.Rho")
                .is_err()
        );
        let pins = fs::read_to_string(root.join("upstream.toml"))?.parse::<DocumentMut>()?;
        let mut rpc = document(&mut resolver, &pins, RPC, RPC_NAMES)?;
        rpc_diagnostic_limits(&resolver, &mut rpc)?;
        assert_eq!(value(&rpc, "POLICY_METADATA_LIMIT")?, &json!(200));
        assert_eq!(
            rpc["values"]["POLICY_METADATA_LIMIT"]["uses"]
                .as_array()
                .context("header uses")?
                .len(),
            4
        );
        let source = resolver.source(RPC)?;
        resolver.sources.insert(
            RPC.into(),
            source.replace("limit=200) if retry_after", "limit=201) if retry_after"),
        );
        assert!(rpc_diagnostic_limits(&resolver, &mut rpc).is_err());
        Ok(())
    }

    #[test]
    fn extract_check_covers_named_tables() -> Result<()> {
        let root = root()?;
        let pins = fs::read_to_string(root.join("upstream.toml"))?.parse::<DocumentMut>()?;
        let mut resolver = Resolver::new(&root)?;
        let settings = document(&mut resolver, &pins, SETTINGS, SETTINGS_NAMES)?;
        let mut rpc = document(&mut resolver, &pins, RPC, RPC_NAMES)?;
        rpc_diagnostic_limits(&resolver, &mut rpc)?;
        assert_eq!(
            settings["values"]
                .as_object()
                .context("settings values")?
                .len(),
            SETTINGS_NAMES.len()
        );
        assert_eq!(
            rpc["values"].as_object().context("RPC values")?.len(),
            RPC_NAMES.len()
                + 3
                + usize::from(rpc["values"].get("SEND_ERROR_DETAIL_LIMIT").is_some())
        );
        assert_eq!(value(&settings, "RAO_PER_TAO")?, &json!(1_000_000_000));
        assert_eq!(value(&rpc, "RpcSession.__init__.max_retries")?, &json!(5));
        assert_eq!(
            value(&rpc, "RpcSession.__init__.response_timeout")?,
            &json!(60.0)
        );
        assert_eq!(
            value(&settings, "EXPLORER_BLOCK_URLS")?["dict"]
                .as_array()
                .context("block explorers")?
                .len(),
            2
        );
        extract_at(&root, true)?;
        let aggregate: Value = serde_json::from_slice(&fs::read(
            root.join("vendor/upstream/extracted/named_tables.json"),
        )?)?;
        for (path, names) in NAMED_TABLES {
            let extracted = aggregate["tables"][path]["values"]
                .as_object()
                .with_context(|| format!("missing named-table source {path}"))?;
            assert!(extracted.len() >= names.len(), "{path}");
            for name in *names {
                assert!(extracted.contains_key(*name), "{path}: missing {name}");
            }
        }
        let intents: Value = serde_json::from_slice(&fs::read(
            root.join("vendor/upstream/catalog/intents.json"),
        )?)?;
        for intent in intents.as_array().context("intent catalog is not a list")? {
            let class = intent["python_class"]
                .as_str()
                .context("intent class missing")?;
            let key = format!("{class}.op");
            let found = aggregate["tables"]
                .as_object()
                .context("named tables missing")?
                .values()
                .filter_map(|table| table["values"].get(&key))
                .collect::<Vec<_>>();
            assert_eq!(
                found.len(),
                1,
                "{class}: every catalog intent must have exactly one extracted op"
            );
            assert_eq!(found[0]["value"], intent["name"], "{class}");
        }
        Ok(())
    }

    #[test]
    fn home_path_strings_preserve_representation_and_refuse_path_arithmetic() -> Result<()> {
        assert_eq!(
            fixture(
                "from pathlib import Path\nTABLE = str(Path.home() / '.bittensor' / 'wallets')",
                "TABLE"
            )?,
            json!({"home_relative":[".bittensor","wallets"],"path_string":true})
        );
        for source in [
            "from pathlib import Path\nTABLE = str(Path.home()) / 'wallets'",
            "from pathlib import Path\nTABLE = str(str(Path.home()))",
            "TABLE = str('wallets')",
            "from pathlib import Path\nTABLE = str(Path.home(), 'utf8')",
        ] {
            assert!(fixture(source, "TABLE").is_err(), "{source}");
        }
        Ok(())
    }

    #[test]
    fn resolves_builtin_tags_home_paths_imported_names_and_descriptors() -> Result<()> {
        let root = root()?;
        let mut resolver = Resolver::new(&root)?;
        let config = resolver.values(
            "sdk/python/bittensor/config.py",
            &[
                "DEFAULT_CONFIG_PATH",
                "SETTABLE",
                "TOKEN_SYMBOLS_TTL_SECONDS",
            ],
        )?;
        assert_eq!(
            config["DEFAULT_CONFIG_PATH"]["value"],
            json!({"home_relative":[".bittensor","btcli.json"]})
        );
        assert_eq!(
            config["SETTABLE"]["value"]["dict"][0],
            json!(["network",{"type":"str"}])
        );
        assert_eq!(config["TOKEN_SYMBOLS_TTL_SECONDS"]["value"], json!(604800));
        let hyper = resolver.values(
            "sdk/python/bittensor/hyperparams.py",
            &["RATIO_TYPE_DENOMINATORS", "HYPERPARAMS", "STORAGE_ITEMS"],
        )?;
        assert_eq!(
            hyper["RATIO_TYPE_DENOMINATORS"]["value"]["dict"][0],
            json!(["PerU16", 65535])
        );
        assert_eq!(
            hyper["STORAGE_ITEMS"]["value"]["dict"][0][1],
            json!({"pallet":"SubtensorModule","item":"Rho","value_type_ident":"u16","source_value_type_ident":"u16"})
        );
        assert_eq!(
            hyper["HYPERPARAMS"]["value"]["dict"][0][1]["fields"]["maximum"],
            json!(1)
        );
        Ok(())
    }

    #[test]
    fn accepts_factory_lambda_without_execution() -> Result<()> {
        let root = root()?;
        let mut resolver = Resolver::new(&root)?;
        let source = "field(default_factory=lambda: [0, 2**80])";
        let expr =
            ast::Expr::parse(source, "factory.py").map_err(|error| anyhow::anyhow!("{error}"))?;
        let mut bindings = Bindings::new();
        bindings.insert("field".into(), Binding::Symbol("dataclasses.field".into()));
        assert_eq!(
            resolver
                .eval(&expr, &bindings, "factory.py", 0)?
                .json()?
                .to_string(),
            "[0,1208925819614629174706176]"
        );
        for source in [
            "field(default_factory=lambda arg: [arg])",
            "field(default_factory=lambda: open('/tmp/forbidden'))",
            "field(default_factory=unknown)",
            "Path.home('/tmp')",
        ] {
            let expr = ast::Expr::parse(source, "factory.py")
                .map_err(|error| anyhow::anyhow!("{error}"))?;
            assert!(
                resolver.eval(&expr, &bindings, "factory.py", 0).is_err(),
                "{source}"
            );
        }
        Ok(())
    }

    #[test]
    fn environment_defaults_preserve_empty_semantics_and_never_read_host() -> Result<()> {
        let root = root()?;
        let mut resolver = Resolver::new(&root)?;
        let mut bindings = Bindings::new();
        bindings.insert("os".into(), Binding::Module("os".into()));
        for (source, expected) in [
            (
                "os.getenv('RTAO_TEST_ENV') or 'fallback'",
                json!({"env":"RTAO_TEST_ENV","default":"fallback","empty_is_unset":true}),
            ),
            (
                "os.environ.get('RTAO_TEST_ENV', 'fallback')",
                json!({"env":"RTAO_TEST_ENV","default":"fallback","empty_is_unset":false}),
            ),
        ] {
            let expr = ast::Expr::parse(source, "environment.py")
                .map_err(|error| anyhow::anyhow!("{error}"))?;
            assert_eq!(
                resolver
                    .eval(&expr, &bindings, "environment.py", 0)?
                    .json()?,
                expected
            );
        }
        Ok(())
    }
}
