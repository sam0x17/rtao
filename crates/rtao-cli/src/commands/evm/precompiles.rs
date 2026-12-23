// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/evm/precompiles_cmd.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/evm/precompiles.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
//! Native precompile discovery and read-only or signed contract calls.

use std::{future::Future, pin::Pin};

use clap::{Arg, ArgMatches, Command};
use rtao_evm::{ContractArtifact, Precompile};
use serde_json::{Map, Value, json};

use crate::{
    context::AppContext,
    error::CliError,
    globals::{Tier, with_globals},
    output::TableSpec,
};

use super::{
    EvmTxBackend, NativeEvmTx, failure, optional, rpc, submit_evm_tx_with_backend, tao_to_wei,
};

/// Build the three pinned precompile commands.
pub fn commands() -> Vec<Command> {
    vec![
        with_globals(
            Command::new("precompiles").about("List Bittensor's native EVM precompiles."),
            Tier::Read,
        ),
        with_globals(
            Command::new("abi")
                .about("Show a precompile address and its ABI JSON.")
                .arg(Arg::new("name").required(true)),
            Tier::Read,
        ),
        with_globals(
            Command::new("call")
                .about("Call a precompile or contract; views need no signing key.")
                .arg(Arg::new("name").required(true))
                .arg(Arg::new("function"))
                .arg(
                    Arg::new("args")
                        .num_args(0..)
                        .allow_negative_numbers(true)
                        .help("Arguments in declaration order; arrays accept JSON or comma-separated values."),
                )
                .arg(Arg::new("abi_path").long("abi"))
                .arg(Arg::new("value_tao").long("value-tao"))
                .arg(Arg::new("evm_key").long("evm-key"))
                .arg(Arg::new("rpc_url").long("rpc-url")),
            Tier::Tx,
        ),
    ]
}

/// Reserve local fields from global wallet target aliases.
pub fn reserved(name: &str) -> Vec<&'static str> {
    match name {
        "abi" => vec!["name"],
        "call" => vec![
            "name",
            "function",
            "args",
            "abi_path",
            "value_tao",
            "evm_key",
            "rpc_url",
        ],
        _ => Vec::new(),
    }
}

/// A read-only EVM operation, injectable without a network or a keyfile.
pub type ReadFuture<'a> = Pin<Box<dyn Future<Output = Result<Vec<u8>, CliError>> + Send + 'a>>;

/// Boundary used only after a function has been identified as view or pure.
pub trait ReadBackend: Send + Sync {
    /// Execute exactly one `eth_call`; this boundary cannot sign or submit.
    fn eth_call<'a>(
        &'a self,
        ctx: &'a AppContext,
        rpc_url: Option<&'a str>,
        tx: Value,
    ) -> ReadFuture<'a>;
}

struct NativeRead;
impl ReadBackend for NativeRead {
    fn eth_call<'a>(
        &'a self,
        ctx: &'a AppContext,
        rpc_url: Option<&'a str>,
        tx: Value,
    ) -> ReadFuture<'a> {
        Box::pin(async move {
            let (_, rpc) = rpc(ctx, rpc_url).await?;
            rpc.eth_call(&tx).await.map_err(failure)
        })
    }
}

fn input(error: impl std::fmt::Display) -> CliError {
    CliError::input(error.to_string())
}

/// Validate aggregate input before copying large CLI argument lists.
pub(super) fn arguments(leaf: &ArgMatches) -> Result<Vec<Value>, CliError> {
    let Some(args) = leaf.get_many::<String>("args") else {
        return Ok(Vec::new());
    };
    let mut total = 0usize;
    args.map(|raw| {
        total = total
            .checked_add(raw.len())
            .ok_or_else(|| input("ABI arguments exceed 16 MiB limit"))?;
        if total > rtao_evm::precompiles::MAX_ABI_BYTES {
            return Err(input("ABI arguments exceed 16 MiB limit"));
        }
        Ok(Value::String(raw.clone()))
    })
    .collect()
}

struct CallTarget {
    label: String,
    address: String,
    artifact: ContractArtifact,
    precompile: Option<&'static Precompile>,
}

impl CallTarget {
    fn load(name: &str, abi_path: Option<&str>) -> Result<Self, CliError> {
        if name.starts_with("0x")
            || name.starts_with("0X")
            || rtao_evm::is_h160(&format!("0x{name}"))
        {
            let address = rtao_evm::normalize_h160(name).map_err(input)?;
            // Typed validation also refuses a historical text shape containing
            // whitespace rather than twenty actual address bytes.
            rtao_evm::addresses::parse_h160(&address).map_err(input)?;
            let path = abi_path.filter(|path| !path.is_empty()).ok_or_else(|| {
                input(format!(
                    "{address} is a contract address — pass its interface with --abi"
                ))
                .with_help("accepts a Hardhat/Foundry artifact JSON or a bare ABI array")
            })?;
            let artifact = rtao_evm::load_artifact(path).map_err(input)?;
            if artifact.abi.is_none() {
                return Err(input(format!("{path} contains bytecode but no ABI")));
            }
            return Ok(Self {
                label: address.clone(),
                address,
                artifact,
                precompile: None,
            });
        }
        let precompile = rtao_evm::get_precompile(name).map_err(input)?;
        Ok(Self {
            label: precompile.name.into(),
            address: precompile.address(),
            artifact: ContractArtifact::from_text(precompile.abi_json(), precompile.name)
                .map_err(input)?,
            precompile: Some(precompile),
        })
    }

    fn table(&self) -> Result<TableSpec, CliError> {
        let mut functions = self.artifact.functions();
        functions.sort_by(|left, right| left.name.cmp(&right.name));
        let rows = functions
            .into_iter()
            .map(|function| {
                let value = serde_json::to_value(function).map_err(failure)?;
                let mut mutability = value
                    .get("stateMutability")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                if let Some(note) = self.precompile.and_then(|precompile| {
                    rtao_evm::function_deprecation(precompile.name, &function.name)
                }) {
                    mutability = format!("{mutability} (deprecated: {note})");
                }
                let params = |key: &str, names: bool| {
                    value
                        .get(key)
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .map(|param| {
                            let ty = param
                                .get("type")
                                .and_then(Value::as_str)
                                .unwrap_or_default();
                            if names {
                                format!(
                                    "{ty} {}",
                                    param
                                        .get("name")
                                        .and_then(Value::as_str)
                                        .unwrap_or_default()
                                )
                            } else {
                                ty.into()
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                Ok(vec![
                    json!(function.name),
                    json!(params("inputs", true)),
                    json!(params("outputs", false)),
                    json!(mutability),
                ])
            })
            .collect::<Result<Vec<_>, CliError>>()?;
        Ok(TableSpec::new(
            format!("{} at {}", self.label, self.address),
            ["function", "inputs", "outputs", "mutability"]
                .map(str::to_owned)
                .to_vec(),
            rows,
        ))
    }
}

struct PreparedCall {
    target: CallTarget,
    function: String,
    data: Vec<u8>,
    view: bool,
    deprecation: Option<&'static str>,
    caller_role: Option<&'static str>,
    registers_network: bool,
    preview: Map<String, Value>,
    summary: String,
}

impl PreparedCall {
    fn new(target: CallTarget, function: String, args: &[Value]) -> Result<Self, CliError> {
        let function_abi = target.artifact.function(&function).map_err(input)?;
        let function_value = serde_json::to_value(function_abi).map_err(failure)?;
        let view = matches!(
            function_value
                .get("stateMutability")
                .and_then(Value::as_str),
            Some("view" | "pure")
        );
        // Metadata uses the ABI name; encoding and decoding keep the full selection.
        let deprecation = target.precompile.and_then(|precompile| {
            rtao_evm::function_deprecation(precompile.name, &function_abi.name)
        });
        let caller_role = target
            .precompile
            .and_then(|precompile| rtao_evm::caller_role(precompile.name, &function_abi.name));
        let registers_network = target.precompile.is_some_and(|precompile| {
            precompile.name == "subnet" && function_abi.name == "registerNetwork"
        });
        let encoded = match target.precompile {
            Some(precompile) => precompile.encode_call(&function, args),
            None => rtao_evm::encode_call(function_abi, args),
        }
        .map_err(input)?;
        let data = hex::decode(encoded.strip_prefix("0x").unwrap_or(&encoded)).map_err(input)?;
        // Python treats argument descriptions as best-effort human preview.
        // Native amount rejection already happened during precompile encoding.
        let preview = rtao_evm::describe_arguments(function_abi, args)
            .unwrap_or_default()
            .into_iter()
            .map(|(key, value)| (format!("arg {key}"), Value::String(value)))
            .collect();
        let summary = format!(
            "call {}.{function}({})",
            target.label,
            args.iter()
                .map(|value| value.as_str().unwrap_or_default())
                .collect::<Vec<_>>()
                .join(", ")
        );
        Ok(Self {
            target,
            function,
            data,
            view,
            deprecation,
            caller_role,
            registers_network,
            preview,
            summary,
        })
    }

    fn decode(&self, raw: &[u8]) -> Result<Value, CliError> {
        let function = self
            .target
            .artifact
            .function(&self.function)
            .map_err(input)?;
        let mut values =
            rtao_evm::precompiles::decode_result_bytes(function, raw).map_err(failure)?;
        Ok(if values.len() == 1 {
            values.remove(0)
        } else {
            Value::Array(values)
        })
    }
}

fn catalog() -> TableSpec {
    let mut entries = rtao_evm::PRECOMPILES.iter().collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.index);
    let mut records = Vec::new();
    let rows = entries.into_iter().map(|entry| {
        records.push(json!({"name":entry.name,"address":entry.address(),"description":entry.description,"deprecated":entry.deprecated}));
        let description = if entry.deprecated { format!("{} (deprecated)", entry.description) } else { entry.description.into() };
        vec![json!(entry.name), json!(entry.address()), json!(description)]
    }).collect();
    let mut table = TableSpec::new(
        "Bittensor EVM precompiles",
        ["name", "address", "description"]
            .map(str::to_owned)
            .to_vec(),
        rows,
    );
    table.records = Some(Value::Array(records));
    table
}

/// Execute catalog discovery, function listing, read-only calls or signed writes.
pub async fn run(ctx: &AppContext, name: &str, leaf: &ArgMatches) -> Result<(), CliError> {
    run_with_backend(ctx, name, leaf, &NativeRead).await
}

/// Execute with injected read-only RPC, retaining real parsing and ABI handling.
pub async fn run_with_backend(
    ctx: &AppContext,
    name: &str,
    leaf: &ArgMatches,
    backend: &dyn ReadBackend,
) -> Result<(), CliError> {
    run_with_backends(ctx, name, leaf, backend, &NativeEvmTx).await
}

/// Resolve receiving addresses in `bytes32`
/// arguments (and their arrays) to native accounts before the pure ABI
/// encoder, through [`super::native_account`] (a finalized registration for
/// a state-changing call). A wrong argument count is left to the encoder.
async fn native_arguments(
    ctx: &AppContext,
    target: &CallTarget,
    function: &str,
    args: Vec<Value>,
    rpc_url: Option<&str>,
) -> Result<Vec<Value>, CliError> {
    if !args.iter().any(|value| {
        value
            .as_str()
            .is_some_and(|text| text.contains("tao_") || text.contains("bth"))
    }) {
        return Ok(args);
    }
    let Ok(abi) = target.artifact.function(function) else {
        return Ok(args);
    };
    let abi = serde_json::to_value(abi).map_err(failure)?;
    let write = !matches!(
        abi.get("stateMutability").and_then(Value::as_str),
        Some("view" | "pure")
    );
    let inputs = abi
        .get("inputs")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if inputs.len() != args.len() {
        return Ok(args);
    }
    let mut resolved = Vec::with_capacity(args.len());
    for (param, value) in inputs.iter().zip(args) {
        let kind = param
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        resolved.push(native_value(ctx, kind, value, rpc_url, write).await?);
    }
    Ok(resolved)
}

async fn native_value(
    ctx: &AppContext,
    kind: &str,
    value: Value,
    rpc_url: Option<&str>,
    write: bool,
) -> Result<Value, CliError> {
    if let Some(element) = kind.strip_suffix("[]") {
        let items = match &value {
            Value::Array(items) => items.clone(),
            Value::String(text) if text.trim().starts_with('[') => {
                match serde_json::from_str::<Value>(text) {
                    Ok(Value::Array(items)) => items,
                    _ => return Ok(value),
                }
            }
            Value::String(text) => text.split(',').map(|item| json!(item)).collect(),
            _ => return Ok(value),
        };
        if !items.iter().any(|item| {
            item.as_str()
                .is_some_and(rtao_primitives::receiving::is_receiving_address)
        }) {
            return Ok(value);
        }
        let mut resolved = Vec::with_capacity(items.len());
        for item in items {
            resolved.push(Box::pin(native_value(ctx, element, item, rpc_url, write)).await?);
        }
        return Ok(Value::Array(resolved));
    }
    match value.as_str() {
        Some(text)
            if kind == "bytes32" && rtao_primitives::receiving::is_receiving_address(text) =>
        {
            let account = super::native_account(ctx, text, rpc_url, write).await?;
            Ok(json!(account.to_string()))
        }
        _ => Ok(value),
    }
}

// Keep read-only RPC and transaction authorization as separate injectable boundaries.
async fn run_with_backends(
    ctx: &AppContext,
    name: &str,
    leaf: &ArgMatches,
    backend: &dyn ReadBackend,
    tx_backend: &dyn EvmTxBackend,
) -> Result<(), CliError> {
    match name {
        "precompiles" => return ctx.output.table(&catalog()).map_err(failure),
        "abi" => {
            let name = optional(leaf, "name").ok_or_else(|| input("missing precompile name"))?;
            let precompile = rtao_evm::get_precompile(name).map_err(input)?;
            let abi: Value = serde_json::from_str(precompile.abi_json()).map_err(failure)?;
            return ctx
                .output
                .value(&json!({"address":precompile.address(),"abi":abi}))
                .map_err(failure);
        }
        "call" => {}
        _ => return Err(input("unknown EVM precompile command")),
    }
    let name = optional(leaf, "name")
        .ok_or_else(|| input("missing call target"))?
        .to_owned();
    let abi = optional(leaf, "abi_path").map(str::to_owned);
    let target = rtao_core::offload(move || CallTarget::load(&name, abi.as_deref()))
        .await
        .map_err(failure)??;
    let Some(function) = optional(leaf, "function") else {
        let table = rtao_core::offload(move || target.table())
            .await
            .map_err(failure)??;
        return ctx.output.table(&table).map_err(failure);
    };
    let args = arguments(leaf)?;
    let args = native_arguments(ctx, &target, function, args, optional(leaf, "rpc_url")).await?;
    let function_owned = function.to_owned();
    let mut prepared = rtao_core::offload(move || PreparedCall::new(target, function_owned, &args))
        .await
        .map_err(failure)??;
    if let Some(note) = prepared.deprecation {
        ctx.output
            .message(&format!(
                "warning: {}.{function} is deprecated — {note}",
                prepared.target.label
            ))
            .map_err(failure)?;
    }
    if prepared.view {
        let data = if prepared.data.len() > 64 * 1024 {
            let bytes = std::mem::take(&mut prepared.data);
            rtao_core::offload(move || hex::encode(bytes))
                .await
                .map_err(failure)?
        } else {
            hex::encode(&prepared.data)
        };
        let tx = json!({"to":prepared.target.address,"data":format!("0x{data}")});
        let raw = backend.eth_call(ctx, optional(leaf, "rpc_url"), tx).await?;
        let result = rtao_core::offload(move || prepared.decode(&raw))
            .await
            .map_err(failure)??;
        return ctx.output.value(&result).map_err(failure);
    }
    if let Some(role) = prepared.caller_role {
        let info = tx_backend.key_info(ctx, optional(leaf, "evm_key")).await?;
        prepared.preview.insert(
            "caller".into(),
            json!(format!(
                "{}'s runtime-mapped native account acts as the {role}",
                info.address
            )),
        );
    }
    if prepared.registers_network {
        ctx.output.message("warning: the caller's mapped native account becomes the subnet owner, and some owner operations (notably start-call, which activates emissions) have no precompile — they require a native coldkey signature").map_err(failure)?;
    }
    let value = optional(leaf, "value_tao")
        .filter(|value| !value.is_empty())
        .map(tao_to_wei)
        .transpose()?
        .unwrap_or_default();
    submit_evm_tx_with_backend(
        ctx,
        optional(leaf, "evm_key"),
        Some(&prepared.target.address),
        value,
        prepared.data,
        prepared.summary,
        optional(leaf, "rpc_url"),
        prepared.preview,
        tx_backend,
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transfer_target() -> Result<CallTarget, CliError> {
        let artifact = ContractArtifact::from_text(
            r#"[{"type":"function","name":"transfer","inputs":[{"type":"address","name":"to"},{"type":"uint256","name":"amount"}],"outputs":[{"name":"","type":"bool"}],"stateMutability":"nonpayable"}]"#,
            "fixture.json",
        ).map_err(input)?;
        Ok(CallTarget {
            label: "fixture".into(),
            address: "0x1111111111111111111111111111111111111111".into(),
            artifact,
            precompile: None,
        })
    }

    #[test]
    fn generic_contract_amount_keeps_all_256_bits_and_known_erc20_selector() -> Result<(), CliError>
    {
        let prepared = PreparedCall::new(
            transfer_target()?,
            "transfer".into(),
            &[
                json!("0x2222222222222222222222222222222222222222"),
                json!(format!("0x{}", "f".repeat(64))),
            ],
        )?;
        assert!(!prepared.view);
        assert_eq!(prepared.deprecation, None);
        assert_eq!(prepared.caller_role, None);
        assert!(!prepared.registers_network);
        assert_eq!(
            hex::encode(&prepared.data),
            format!(
                "a9059cbb{}{}{}",
                "0".repeat(24),
                "22".repeat(20),
                "f".repeat(64)
            )
        );
        let mut encoded_bool = vec![0; 32];
        encoded_bool[31] = 1;
        assert_eq!(prepared.decode(&encoded_bool)?, json!(true));
        Ok(())
    }

    #[test]
    fn canonical_view_keeps_deprecation_calldata_and_result() -> Result<(), CliError> {
        let args = [json!(1), json!(2)];
        let bare = PreparedCall::new(
            CallTarget::load("metagraph", None)?,
            "getTrust".into(),
            &args,
        )?;
        let signature = "getTrust(uint16,uint16)";
        let canonical = PreparedCall::new(
            CallTarget::load("metagraph", None)?,
            signature.into(),
            &args,
        )?;
        assert_eq!(canonical.function, signature);
        assert_eq!(canonical.data, bare.data);
        assert_eq!(canonical.preview, bare.preview);
        for prepared in [&bare, &canonical] {
            assert!(prepared.view);
            assert_eq!(
                prepared.deprecation,
                Some("always returns 0 on chain; trust is no longer computed")
            );
            assert_eq!(prepared.caller_role, None);
            assert!(!prepared.registers_network);
            assert_eq!(prepared.decode(&[0; 32])?, json!(0));
        }
        Ok(())
    }

    #[test]
    fn canonical_stake_keeps_caller_role_and_calldata() -> Result<(), CliError> {
        let args = [
            json!(format!("0x{}", "11".repeat(32))),
            json!(1_000_000_000),
            json!(1),
        ];
        let bare = PreparedCall::new(
            CallTarget::load("staking-v2", None)?,
            "addStake".into(),
            &args,
        )?;
        let signature = "addStake(bytes32,uint256,uint256)";
        let canonical = PreparedCall::new(
            CallTarget::load("staking-v2", None)?,
            signature.into(),
            &args,
        )?;
        assert_eq!(canonical.function, signature);
        assert_eq!(canonical.data, bare.data);
        assert_eq!(canonical.preview, bare.preview);
        for prepared in [&bare, &canonical] {
            assert!(!prepared.view);
            assert_eq!(prepared.deprecation, None);
            assert_eq!(
                prepared.caller_role,
                Some("coldkey (owns the resulting stake)")
            );
            assert!(!prepared.registers_network);
        }
        Ok(())
    }

    #[test]
    fn canonical_network_overloads_keep_owner_notices_and_selection() -> Result<(), CliError> {
        let mut selectors = Vec::new();
        for (signature, string_count) in [
            ("registerNetwork(bytes32)", 0),
            (
                "registerNetwork(bytes32,string,string,string,string,string,string,string)",
                7,
            ),
            (
                "registerNetwork(bytes32,string,string,string,string,string,string,string,string)",
                8,
            ),
        ] {
            let mut args = vec![json!(format!("0x{}", "11".repeat(32)))];
            args.extend((0..string_count).map(|_| json!("fixture")));
            let prepared =
                PreparedCall::new(CallTarget::load("subnet", None)?, signature.into(), &args)?;
            assert_eq!(prepared.function, signature);
            assert!(!prepared.view);
            assert_eq!(prepared.deprecation, None);
            assert_eq!(
                prepared.caller_role,
                Some("subnet owner coldkey (becomes the owner)")
            );
            assert!(prepared.registers_network);
            selectors.push(prepared.data[..4].to_vec());
            if string_count == 0 {
                let bare = PreparedCall::new(
                    CallTarget::load("subnet", None)?,
                    "registerNetwork".into(),
                    &args,
                )?;
                assert_eq!(prepared.data, bare.data);
                assert_eq!(prepared.preview, bare.preview);
                assert_eq!(prepared.caller_role, bare.caller_role);
                assert_eq!(prepared.registers_network, bare.registers_network);
            }
        }
        selectors.sort();
        selectors.dedup();
        assert_eq!(selectors.len(), 3);
        Ok(())
    }

    #[test]
    fn native_precompile_checks_rao_at_exact_u64_boundary() -> Result<(), CliError> {
        let args = [
            json!(format!("0x{}", "11".repeat(32))),
            json!(u64::MAX.to_string()),
            json!(1),
        ];
        let prepared = PreparedCall::new(
            CallTarget::load("staking-v2", None)?,
            "addStake".into(),
            &args,
        )?;
        // Selector, hotkey, exact native amount, then netuid.
        assert_eq!(prepared.data.len(), 4 + 32 * 3);
        assert_eq!(
            &prepared.data[4 + 32..4 + 64],
            &[
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 255,
                255, 255, 255, 255, 255, 255
            ]
        );
        let mut overflow = args;
        overflow[1] = json!("18446744073709551616");
        assert!(
            PreparedCall::new(
                CallTarget::load("staking-v2", None)?,
                "addStake".into(),
                &overflow
            )
            .is_err()
        );
        Ok(())
    }
}

#[cfg(test)]
mod falsy_option_tests {
    use super::*;
    use crate::{
        application,
        books::Books,
        commands::evm::{self, EvmFuture, EvmTxBackend},
        globals::Globals,
        output::{MemorySink, Output, OutputOptions, Stream},
        prompt::{PromptError, Terminal},
    };
    use rtao_evm::{Address, EvmKeyInfo, EvmTxPreview, U256};
    use secrecy::SecretString;
    use std::{
        error::Error,
        path::Path,
        sync::{Arc, Mutex},
    };

    type TestResult = Result<(), Box<dyn Error>>;
    struct NoTerminal;
    impl Terminal for NoTerminal {
        fn stdin_is_tty(&self) -> bool {
            false
        }
        fn stderr_is_tty(&self) -> bool {
            false
        }
        fn read_line(&mut self, _: &str) -> Result<String, PromptError> {
            Err(PromptError::Unavailable)
        }
        fn read_secret(&mut self, _: &str) -> Result<SecretString, PromptError> {
            Err(PromptError::Unavailable)
        }
        fn message(&mut self, _: &str) -> Result<(), PromptError> {
            Ok(())
        }
    }

    struct Fixture {
        matches: ArgMatches,
        ctx: AppContext,
        sink: MemorySink,
    }
    impl Fixture {
        fn new(
            target: &str,
            function: &str,
            args: &[&str],
            options: &[&str],
        ) -> Result<Self, Box<dyn Error>> {
            let tree = application::command_tree([evm::command()?]);
            let mut argv = vec!["rtao", "evm", "call", target, function];
            argv.extend_from_slice(args);
            argv.extend_from_slice(options);
            argv.extend(["--dry-run", "--json"]);
            let matches = tree.try_get_matches_from(argv)?;
            let leaf = matches
                .subcommand()
                .and_then(|(_, group)| group.subcommand())
                .ok_or("missing call")?
                .1;
            let mut globals =
                Globals::resolve(&matches, &Map::new(), Path::new("/fixture"), |_| None)?;
            globals.apply_with_env(leaf, &reserved("call"), |_| None)?;
            let sink = MemorySink::default();
            let mut ctx = AppContext::new(
                globals,
                Map::new(),
                Books::default(),
                Arc::new(Mutex::new(Box::new(NoTerminal))),
            );
            ctx.output = Output::with_sink(
                OutputOptions {
                    json_mode: true,
                    quiet: false,
                    network: None,
                },
                Arc::new(sink.clone()),
            );
            Ok(Self { matches, ctx, sink })
        }
        fn leaf(&self) -> Result<&ArgMatches, CliError> {
            self.matches
                .subcommand()
                .and_then(|(_, group)| group.subcommand())
                .map(|(_, leaf)| leaf)
                .ok_or_else(|| CliError::input("missing call"))
        }
        async fn run(&self, read: &ReadProbe, tx: &TxProbe) -> Result<(), CliError> {
            run_with_backends(&self.ctx, "call", self.leaf()?, read, tx).await
        }
        fn json(&self) -> Result<Value, Box<dyn Error>> {
            Ok(serde_json::from_slice(&self.sink.bytes(Stream::Stdout)?)?)
        }
    }

    #[derive(Default)]
    struct ReadProbe {
        calls: Mutex<usize>,
        seen: Mutex<Vec<Value>>,
    }
    impl ReadBackend for ReadProbe {
        fn eth_call<'a>(
            &'a self,
            _: &'a AppContext,
            _: Option<&'a str>,
            tx: Value,
        ) -> ReadFuture<'a> {
            Box::pin(async move {
                *self
                    .calls
                    .lock()
                    .map_err(|_| CliError::failure("fixture poisoned"))? += 1;
                self.seen
                    .lock()
                    .map_err(|_| CliError::failure("fixture poisoned"))?
                    .push(tx);
                let mut result = vec![0; 32];
                result[31] = 7;
                Ok(result)
            })
        }
    }

    type Prepared = (Option<Address>, U256, Vec<u8>);

    #[derive(Default)]
    struct TxProbe {
        keys: Mutex<usize>,
        prepared: Mutex<Vec<Prepared>>,
        submitted: Mutex<usize>,
    }
    impl EvmTxBackend for TxProbe {
        fn key_info<'a>(
            &'a self,
            _: &'a AppContext,
            _: Option<&'a str>,
        ) -> EvmFuture<'a, EvmKeyInfo> {
            Box::pin(async move {
                *self
                    .keys
                    .lock()
                    .map_err(|_| CliError::failure("fixture poisoned"))? += 1;
                Ok(EvmKeyInfo {
                    name: "default".into(),
                    address: format!("{:#x}", Address::from([7; 20])),
                    ss58_mirror: "public-mirror".into(),
                    path: "/fixture/default/evmkeys/default".into(),
                })
            })
        }
        fn prepare<'a>(
            &'a self,
            _: &'a AppContext,
            _: Option<&'a str>,
            sender: Address,
            to: Option<Address>,
            value: U256,
            data: Vec<u8>,
        ) -> EvmFuture<'a, EvmTxPreview> {
            Box::pin(async move {
                self.prepared
                    .lock()
                    .map_err(|_| CliError::failure("fixture poisoned"))?
                    .push((to, value, data.clone()));
                Ok(EvmTxPreview {
                    sender,
                    to,
                    value_wei: value,
                    data,
                    gas: 21_000,
                    gas_price_wei: U256::from(20_000_000_000u64),
                    nonce: 9,
                    chain_id: 964,
                })
            })
        }
        fn submit<'a>(
            &'a self,
            _: &'a AppContext,
            _: Option<&'a str>,
            _: Option<&'a str>,
            _: EvmTxPreview,
        ) -> EvmFuture<'a, Value> {
            Box::pin(async move {
                *self
                    .submitted
                    .lock()
                    .map_err(|_| CliError::failure("fixture poisoned"))? += 1;
                Err(CliError::failure("dry-run crossed the private boundary"))
            })
        }
    }

    #[tokio::test]
    async fn omitted_empty_and_zero_call_values_share_the_zero_dry_run_without_signing()
    -> TestResult {
        let key = format!("0x{}", "11".repeat(32));
        for options in [vec![], vec!["--value-tao", ""], vec!["--value-tao", "0"]] {
            let fixture = Fixture::new("staking-v2", "addStake", &[&key, "1", "1"], &options)?;
            if options.get(1) == Some(&"") {
                assert_eq!(
                    fixture
                        .leaf()?
                        .get_one::<String>("value_tao")
                        .map(String::as_str),
                    Some("")
                );
            }
            let read = ReadProbe::default();
            let tx = TxProbe::default();
            fixture.run(&read, &tx).await?;
            let payload = fixture.json()?;
            assert_eq!(payload["value_wei"], json!(0));
            assert_eq!(payload["value_tao"], "0");
            assert_eq!(*read.calls.lock().map_err(|_| "poisoned")?, 0);
            // Role preview and the existing shared submission helper each inspect public key metadata.
            assert_eq!(*tx.keys.lock().map_err(|_| "poisoned")?, 2);
            let prepared = tx.prepared.lock().map_err(|_| "poisoned")?;
            assert_eq!(prepared.len(), 1);
            assert_eq!(prepared[0].1, U256::ZERO);
            let mut target = [0; 20];
            target[18] = 8;
            target[19] = 5;
            assert_eq!(prepared[0].0, Some(Address::from(target)));
            assert_eq!(prepared[0].2.len(), 100);
            assert_eq!(&prepared[0].2[4..36], &[0x11; 32]);
            let mut one = [0; 32];
            one[31] = 1;
            assert_eq!(&prepared[0].2[36..68], &one);
            assert_eq!(&prepared[0].2[68..100], &one);
            assert_eq!(*tx.submitted.lock().map_err(|_| "poisoned")?, 0);
        }
        Ok(())
    }

    #[tokio::test]
    async fn nonempty_call_values_keep_exact_conversion_and_native_refusals() -> TestResult {
        let key = format!("0x{}", "11".repeat(32));
        for (text, expected) in [
            ("0.000000001", U256::from(1_000_000_000u64)),
            (
                "18446744073.709551615",
                U256::from(u64::MAX) * U256::from(1_000_000_000u64),
            ),
        ] {
            let fixture = Fixture::new(
                "staking-v2",
                "addStake",
                &[&key, "1", "1"],
                &["--value-tao", text],
            )?;
            let read = ReadProbe::default();
            let tx = TxProbe::default();
            fixture.run(&read, &tx).await?;
            assert_eq!(tx.prepared.lock().map_err(|_| "poisoned")?[0].1, expected);
            assert_eq!(*tx.submitted.lock().map_err(|_| "poisoned")?, 0);
        }
        for text in ["18446744073.709551616", "garbage", " ", "\t"] {
            let fixture = Fixture::new(
                "staking-v2",
                "addStake",
                &[&key, "1", "1"],
                &["--value-tao", text],
            )?;
            let read = ReadProbe::default();
            let tx = TxProbe::default();
            let error = fixture
                .run(&read, &tx)
                .await
                .err()
                .ok_or("invalid value accepted")?;
            assert_eq!(error.code, 2);
            assert!(tx.prepared.lock().map_err(|_| "poisoned")?.is_empty());
            assert_eq!(*tx.submitted.lock().map_err(|_| "poisoned")?, 0);
            assert_eq!(*read.calls.lock().map_err(|_| "poisoned")?, 0);
        }
        Ok(())
    }

    #[tokio::test]
    async fn liquid_alpha_consensus_getter_and_setter_choose_read_and_write_boundaries()
    -> TestResult {
        let getter = Fixture::new(
            "subnet",
            "getLiquidAlphaConsensusMode",
            &["7"],
            &["--evm-key", ""],
        )?;
        let read = ReadProbe::default();
        let tx = TxProbe::default();
        getter.run(&read, &tx).await?;
        assert_eq!(getter.json()?, json!(7));
        assert_eq!(*read.calls.lock().map_err(|_| "poisoned")?, 1);
        assert_eq!(*tx.keys.lock().map_err(|_| "poisoned")?, 0);
        let setter = Fixture::new("subnet", "setLiquidAlphaConsensusMode", &["7", "2"], &[])?;
        setter.run(&read, &tx).await?;
        assert_eq!(*read.calls.lock().map_err(|_| "poisoned")?, 1);
        let prepared = tx.prepared.lock().map_err(|_| "poisoned")?;
        assert_eq!(prepared.len(), 1);
        let mut target = [0; 20];
        target[18] = 8;
        target[19] = 3;
        assert_eq!(prepared[0].0, Some(Address::from(target)));
        assert_eq!(prepared[0].2.len(), 68);
        let mut word = [0; 32];
        word[31] = 7;
        assert_eq!(&prepared[0].2[4..36], &word);
        word[31] = 2;
        assert_eq!(&prepared[0].2[36..68], &word);
        assert_eq!(*tx.submitted.lock().map_err(|_| "poisoned")?, 0);
        Ok(())
    }

    #[tokio::test]
    async fn view_bytes_arguments_take_the_account_of_a_receiving_address() -> TestResult {
        // Python v488 `_native_arguments`: a read resolves a receiving
        // address in a bytes32 argument to its account, without a chain read.
        let key = rtao_core::keys::Keypair::from_seed(&[22; 32], rtao_core::keys::CRYPTO_HASHED)?;
        let receiving =
            rtao_core::keys::encode_hashed_receiving_address(&key.hashed_descriptor()?)?;
        let account = rtao_primitives::receiving::parse_recipient(&receiving)?.account;
        let coldkey = rtao_primitives::AccountId([3; 32]).to_string();
        let fixture = Fixture::new("staking-v2", "getStake", &[&receiving, &coldkey, "1"], &[])?;
        for kind in ["bytes", "bytes20"] {
            let raw = json!(receiving);
            assert_eq!(
                native_value(&fixture.ctx, kind, raw.clone(), None, false).await?,
                raw
            );
        }
        let read = ReadProbe::default();
        fixture.run(&read, &TxProbe::default()).await?;
        let seen = read.seen.lock().map_err(|_| "poisoned")?;
        let data = seen[0]["data"].as_str().ok_or("call data")?;
        assert!(data.contains(&hex::encode(account.0)), "{data}");
        Ok(())
    }

    #[tokio::test]
    async fn views_ignore_attached_value_and_key_without_the_write_boundary() -> TestResult {
        for value in ["", "not-an-amount"] {
            let fixture = Fixture::new(
                "metagraph",
                "getUidCount",
                &["1"],
                &["--value-tao", value, "--evm-key", ""],
            )?;
            let read = ReadProbe::default();
            let tx = TxProbe::default();
            fixture.run(&read, &tx).await?;
            assert_eq!(fixture.json()?, json!(7));
            assert_eq!(*read.calls.lock().map_err(|_| "poisoned")?, 1);
            assert_eq!(*tx.keys.lock().map_err(|_| "poisoned")?, 0);
            assert!(tx.prepared.lock().map_err(|_| "poisoned")?.is_empty());
            assert_eq!(*tx.submitted.lock().map_err(|_| "poisoned")?, 0);
        }
        Ok(())
    }

    #[tokio::test]
    async fn empty_abi_matches_missing_interface_before_any_backend() -> TestResult {
        for options in [vec![], vec!["--abi", ""]] {
            let fixture = Fixture::new(
                "0X1111111111111111111111111111111111111111",
                "read",
                &[],
                &options,
            )?;
            if options.get(1) == Some(&"") {
                assert_eq!(
                    fixture
                        .leaf()?
                        .get_one::<String>("abi_path")
                        .map(String::as_str),
                    Some("")
                );
            }
            let read = ReadProbe::default();
            let tx = TxProbe::default();
            let error = fixture
                .run(&read, &tx)
                .await
                .err()
                .ok_or("missing ABI accepted")?;
            assert_eq!(error.code, 2);
            assert!(error.message.contains("pass its interface with --abi"));
            assert!(
                error
                    .help
                    .as_deref()
                    .is_some_and(|help| help.contains("Hardhat/Foundry"))
            );
            assert_eq!(*read.calls.lock().map_err(|_| "poisoned")?, 0);
            assert_eq!(*tx.keys.lock().map_err(|_| "poisoned")?, 0);
            assert!(tx.prepared.lock().map_err(|_| "poisoned")?.is_empty());
            assert_eq!(*tx.submitted.lock().map_err(|_| "poisoned")?, 0);
        }
        Ok(())
    }
}
