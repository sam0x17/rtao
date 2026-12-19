// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_facades.py @ 24e1fc7b12ea7ce9d390925dac602ba961997824 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/sync.py @ a68c6e8c65411a842fbf69269dc385aa13041391 (Apache-2.0); modified by rtao.
//! Compile-time correspondence for the pinned Python facade's async surface.
//!
//! `xtask` compares every public Python coroutine/async-generator signature to
//! these tables. The compiler checks each native blocking signature without
//! opening a connection or executing an operation. The blocking implementation
//! delegates to the native async Client/View/Executor and is compiled with it.
//!
//! Python descriptor tuples split into pallet/item or api/method; owned values
//! cross the worker boundary; historical reads use `at`; typed options replace
//! wallet/keyword arguments. Native results, references and error types remain
//! explicit below. Zero-argument Python properties are Rust methods. `blocks`
//! returns an Iterator, and optional PoW exposes the native solver configuration.
//! Client query block numbers and hashes use `at(BlockRef)` and the snapshot's
//! `query` method. Native-only helpers are outside the Python assertion.

#![cfg(feature = "blocking")]

use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};

use rtao::blocking::{Blocks, EpochEvent, Error, SyncClient, SyncMultisig, SyncSnapshot};
use rtao_client::{BlockHeader, BlockInfo, BlockRef, CallBytes, Finality, UnsignedExtrinsic};
use rtao_core::{DynValue, codec::Value};
use rtao_intents::transfer::Transfer;
use rtao_primitives::{AccountId, AccountMode, Balance, CryptoType, NetUid, Tao};
use rtao_reads::ReadName;
use rtao_runtime::models::CommitmentRegistration;
use rtao_signer::{Coldkey, KeypairSigner, MultiSignature};
use rtao_tx::{
    ExecuteOptions, ExtrinsicResult, IntentPreflight, Plan, PlanOptions, PrepareOptions,
    ShieldOptions,
    wallet_registration::{WalletRegistrationOptions, WalletRegistrationResult},
};

type FacadeResult<T> = Result<T, Error>;
type TestResult = Result<(), Box<dyn std::error::Error>>;
type MapRows = Vec<(Vec<DynValue>, DynValue)>;
type ParamSets = Vec<Vec<Value>>;
type JsonArguments = serde_json::Map<String, serde_json::Value>;
type DynamicKeys = Arc<dyn rtao_signer::DynKeySource>;

// The source signature and the typed witness share one row. Keep the native
// method's name equal to the Python name, with an explicit alias for
// prepare_mldsa_call. xtask rejects omissions and duplicates.
macro_rules! facade_contract {
    ($test:ident; $( $(#[$attr:meta])* $name:literal [$($param:literal),*] => $method:path : $signature:ty; )*) => {
        #[test]
        fn $test() {
            $( $(#[$attr])* let _: $signature = $method; )*
        }
    };
}

// pyt: unit/test_facades.py::test_sync_facade_mirrors_async_surface[client]
facade_contract! {
    client_contract;
    "query" ["item", "params", "block", "block_hash"] => SyncClient::query : fn(&SyncClient, String, String, Vec<Value>) -> FacadeResult<DynValue>;
    "query_map" ["item", "params", "block"] => SyncClient::query_map : fn(&SyncClient, String, String, Vec<Value>) -> FacadeResult<MapRows>;
    "query_batch" ["item", "param_sets", "block"] => SyncClient::query_batch : fn(&SyncClient, String, String, ParamSets) -> FacadeResult<Vec<DynValue>>;
    "runtime" ["method", "params", "block"] => SyncClient::runtime : fn(&SyncClient, String, String, Vec<Value>) -> FacadeResult<DynValue>;
    "constant" ["item"] => SyncClient::constant : fn(&SyncClient, String, String) -> FacadeResult<DynValue>;
    "decode_scale" ["type_string", "data"] => SyncClient::decode_scale : fn(&SyncClient, String, Vec<u8>) -> FacadeResult<DynValue>;
    "decode_commitment_registration" ["data", "block"] => SyncClient::decode_commitment_registration : fn(&SyncClient, Vec<u8>, Option<BlockRef>) -> FacadeResult<CommitmentRegistration>;
    "read" ["name", "params"] => SyncClient::read : fn(&SyncClient, ReadName, JsonArguments) -> FacadeResult<serde_json::Value>;
    "blocks" ["finalized"] => SyncClient::blocks : fn(&SyncClient, Finality) -> FacadeResult<Blocks>;
    #[cfg(feature = "pow")]
    "mine_pow_registration" ["netuid", "hotkey_ss58", "coldkey_ss58", "workers", "max_seconds", "backend", "device_ids"] => SyncClient::mine_pow_registration : fn(&SyncClient, NetUid, AccountId, AccountId, rtao_intents::pow::PowConfig, rtao_intents::pow::CancellationToken) -> FacadeResult<rtao_intents::pow::PowProof>;
    "timestamp" ["block"] => SyncClient::timestamp : fn(&SyncClient, Option<BlockRef>) -> FacadeResult<SystemTime>;
    "block_time" [] => SyncClient::block_time : fn(&SyncClient) -> FacadeResult<f64>;
    "is_fast_blocks" [] => SyncClient::is_fast_blocks : fn(&SyncClient) -> FacadeResult<bool>;
    "block_info" ["block"] => SyncClient::block_info : fn(&SyncClient, Option<u64>) -> FacadeResult<Option<BlockInfo>>;
    "wait_for_block" ["block", "timeout"] => SyncClient::wait_for_block : fn(&SyncClient, Option<u64>, Option<Duration>) -> FacadeResult<BlockHeader>;
    "wait_for_timestamp" ["when", "timeout"] => SyncClient::wait_for_timestamp : fn(&SyncClient, SystemTime, Option<Duration>) -> FacadeResult<BlockHeader>;
    "wait_for_epoch" ["netuid", "timeout"] => SyncClient::wait_for_epoch : fn(&SyncClient, NetUid, Option<Duration>) -> FacadeResult<EpochEvent>;
    "preflight" ["intent", "wallet", "proxy_for", "proxy_type", "shielded", "period"] => SyncClient::preflight::<Transfer, KeypairSigner> : fn(&SyncClient, Transfer, Arc<KeypairSigner>, PlanOptions) -> FacadeResult<IntentPreflight>;
    "estimate_shielded_carrier_fee" ["fee_payer", "call", "period"] => SyncClient::estimate_shielded_carrier_fee : fn(&SyncClient, AccountId, CallBytes, u64) -> FacadeResult<Balance<Tao>>;
    "plan" ["intent", "wallet", "kwargs"] => SyncClient::plan::<Transfer, KeypairSigner> : fn(&SyncClient, Transfer, Arc<KeypairSigner>, PlanOptions) -> FacadeResult<Plan>;
    "execute" ["intent", "wallet", "kwargs"] => SyncClient::execute::<Transfer, KeypairSigner> : fn(&SyncClient, Transfer, Arc<KeypairSigner>, ExecuteOptions) -> FacadeResult<ExtrinsicResult>;
    "execute_tool" ["op", "args", "wallet", "kwargs"] => SyncClient::execute_tool : fn(&SyncClient, String, serde_json::Value, DynamicKeys, ExecuteOptions) -> FacadeResult<ExtrinsicResult>;
    "submit_shielded" ["intent", "wallet", "kwargs"] => SyncClient::submit_shielded::<Transfer, KeypairSigner> : fn(&SyncClient, Transfer, Arc<KeypairSigner>, ShieldOptions) -> FacadeResult<ExtrinsicResult>;
    "submit_call" ["call", "wallet", "kwargs"] => SyncClient::submit_call::<Coldkey, KeypairSigner> : fn(&SyncClient, CallBytes, Arc<KeypairSigner>, ExecuteOptions) -> FacadeResult<ExtrinsicResult>;
    "register_wallet" ["wallet", "payer", "roles", "max_registration_deposit", "on_registration_sponsorship"] => SyncClient::register_wallet : fn(&SyncClient, Arc<dyn rtao_signer::KeyView>, DynamicKeys, WalletRegistrationOptions) -> FacadeResult<WalletRegistrationResult>;
    "prepare_call" ["call", "address", "kwargs"] => SyncClient::prepare_call : fn(&SyncClient, CallBytes, AccountId, PrepareOptions) -> FacadeResult<UnsignedExtrinsic>;
    "prepare_mldsa_call" ["call", "descriptor", "kwargs"] => SyncClient::prepare_pq_call : fn(&SyncClient, CallBytes, Vec<u8>, rtao_client::SubmitOptions) -> FacadeResult<rtao_client::PreparedPqExtrinsic>;
    "prepare_pq_call" ["call", "descriptor", "kwargs"] => SyncClient::prepare_pq_call : fn(&SyncClient, CallBytes, Vec<u8>, rtao_client::SubmitOptions) -> FacadeResult<rtao_client::PreparedPqExtrinsic>;
    "submit_signature" ["unsigned", "signature", "kwargs"] => SyncClient::submit_signature : fn(&SyncClient, UnsignedExtrinsic, MultiSignature, ExecuteOptions) -> FacadeResult<ExtrinsicResult>;
    "compose" ["call"] => SyncClient::compose : fn(&SyncClient, rtao_runtime::Call) -> FacadeResult<CallBytes>;
    "estimate_weight" ["call", "address"] => SyncClient::estimate_weight : fn(&SyncClient, CallBytes, AccountId, CryptoType) -> FacadeResult<rtao_core::ops::fee::FeeEstimate>;
    "multisig" ["signatories", "threshold", "account_mode"] => SyncClient::multisig : fn(&SyncClient, Vec<AccountId>, u16, AccountMode) -> FacadeResult<SyncMultisig>;
    "connect" [] => SyncClient::connect : fn(&SyncClient) -> FacadeResult<()>;
    "close" [] => SyncClient::close : fn(&SyncClient) -> FacadeResult<()>;
    "block" [] => SyncClient::block : fn(&SyncClient) -> FacadeResult<u64>;
    "finalized_block" [] => SyncClient::finalized_block : fn(&SyncClient) -> FacadeResult<u64>;
    "spec_version" [] => SyncClient::spec_version : fn(&SyncClient) -> FacadeResult<u32>;
    "at" ["block"] => SyncClient::at : fn(&SyncClient, BlockRef) -> FacadeResult<SyncSnapshot>;
}

// pyt: unit/test_facades.py::test_sync_facade_mirrors_async_surface[snapshot]
facade_contract! {
    snapshot_contract;
    "query" ["item", "params"] => SyncSnapshot::query : fn(&SyncSnapshot, String, String, Vec<Value>) -> FacadeResult<DynValue>;
    "query_map" ["item", "params"] => SyncSnapshot::query_map : fn(&SyncSnapshot, String, String, Vec<Value>) -> FacadeResult<MapRows>;
    "query_batch" ["item", "param_sets"] => SyncSnapshot::query_batch : fn(&SyncSnapshot, String, String, ParamSets) -> FacadeResult<Vec<DynValue>>;
    "runtime" ["method", "params"] => SyncSnapshot::runtime : fn(&SyncSnapshot, String, String, Vec<Value>) -> FacadeResult<DynValue>;
    "decode_commitment_registration" ["data"] => SyncSnapshot::decode_commitment_registration : fn(&SyncSnapshot, Vec<u8>) -> FacadeResult<CommitmentRegistration>;
    "constant" ["item"] => SyncSnapshot::constant : fn(&SyncSnapshot, String, String) -> FacadeResult<DynValue>;
    "read" ["name", "params"] => SyncSnapshot::read : fn(&SyncSnapshot, ReadName, JsonArguments) -> FacadeResult<serde_json::Value>;
    "spec_version" [] => SyncSnapshot::spec_version : fn(&SyncSnapshot) -> FacadeResult<u32>;
    "timestamp" [] => SyncSnapshot::timestamp : fn(&SyncSnapshot) -> FacadeResult<SystemTime>;
    "block_time" [] => SyncSnapshot::block_time : fn(&SyncSnapshot) -> FacadeResult<f64>;
    "is_fast_blocks" [] => SyncSnapshot::is_fast_blocks : fn(&SyncSnapshot) -> FacadeResult<bool>;
    "block_info" ["block"] => SyncSnapshot::block_info : fn(&SyncSnapshot, Option<u64>) -> FacadeResult<Option<BlockInfo>>;
    "at" ["block"] => SyncSnapshot::at : fn(&SyncSnapshot, Option<BlockRef>) -> FacadeResult<SyncSnapshot>;
}

// pyt: unit/test_facades.py::test_sync_client_constructs_offline
#[test]
fn finney_construction_and_close_stay_cold() -> TestResult {
    let client = SyncClient::for_network("finney")?;
    assert_eq!(client.network().label(), "finney");
    assert!(!client.is_started());
    client.close()?;
    assert!(!client.is_started());
    Ok(())
}

// pyt: unit/test_facades.py::test_sync_snapshot_spec_version_uses_the_snapshots_block
#[test]
fn snapshot_spec_version_reads_pinned_state_at_an_upgrade() -> TestResult {
    use rtao_client::{Client, ClientConfig, Network};
    use rtao_core::runtime::Runtime;
    use rtao_testkit::{FakeChain, FakeState, rpc::RpcClient};

    let mut state = FakeState::try_default()?;
    let previous_spec = state.runtime.spec_version;
    let upgraded_spec = previous_spec + 1;
    let hash = state.block_hash(42).ok_or("snapshot block missing")?;
    let runtime = Runtime::parse(
        &state.runtime.metadata_bytes,
        upgraded_spec,
        state.runtime.transaction_version,
        state.runtime.ss58_format,
    )?;
    state.set_runtime_at(hash.clone(), Arc::new(runtime));
    let chain = FakeChain::from_state(state);
    let rpc = chain.clone();
    let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
    config.track_heads = false;
    config.runtime_cache_dir = None;
    config.config_store = None;
    let client = SyncClient::with_connector(config, move |config| {
        let rpc = rpc.clone();
        async move { Client::from_rpc(RpcClient::new(rpc), config).await }
    });
    let snapshot = client.at(BlockRef::Number(42))?;
    assert_eq!(snapshot.block().runtime.spec_version(), previous_spec);
    assert_eq!(snapshot.spec_version()?, upgraded_spec);
    assert_eq!(
        client.at(BlockRef::Number(41))?.spec_version()?,
        previous_spec
    );
    assert_eq!(client.at(BlockRef::Best)?.spec_version()?, previous_spec);
    assert!(chain.requests().iter().any(|request| {
        request.method == "state_getRuntimeVersion" && request.params == serde_json::json!([hash])
    }));
    client.close()?;
    Ok(())
}

#[test]
fn blocking_commitment_decoders_share_the_selected_runtime() -> TestResult {
    use rtao_client::{Client, ClientConfig, Network};
    use rtao_core::runtime::TypeSpec;
    use rtao_testkit::{FakeChain, FakeState, rpc::RpcClient};

    let state = FakeState::try_default()?;
    let item = state
        .runtime
        .storage_entry("Commitments", "ChannelCommitmentOf");
    assert!(item.is_some());
    let item = item.ok_or("channel storage metadata missing")?;
    let bytes = state.runtime.encode_spec(
        &TypeSpec::Id(item.value_type),
        &Value::record(vec![
            ("deposit".into(), Value::Uint(15)),
            ("block".into(), Value::Uint(80)),
            (
                "info".into(),
                Value::record(vec![("fields".into(), Value::List(vec![]))]),
            ),
        ]),
    )?;
    let chain = FakeChain::from_state(state);
    let rpc = chain.clone();
    let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
    config.track_heads = false;
    config.runtime_cache_dir = None;
    config.config_store = None;
    let client = SyncClient::with_connector(config, move |config| {
        let rpc = rpc.clone();
        async move { Client::from_rpc(RpcClient::new(rpc), config).await }
    });
    let snapshot = client.at(BlockRef::Best)?;
    let reads = chain.requests().len();
    let decoded = snapshot.decode_commitment_registration(bytes.clone())?;
    assert_eq!(decoded.block, 80);
    assert_eq!(decoded.deposit.0, 15);
    assert!(decoded.info.fields.is_empty());
    assert_eq!(reads, chain.requests().len());
    assert_eq!(
        client.decode_commitment_registration(
            bytes.clone(),
            Some(BlockRef::Hash(snapshot.block().hash))
        )?,
        decoded
    );
    assert_eq!(
        client.decode_commitment_registration(bytes.clone(), None)?,
        decoded
    );
    let mut trailing = bytes;
    trailing.push(0);
    assert!(snapshot.decode_commitment_registration(trailing).is_err());
    client.close()?;
    Ok(())
}

/// The blocking facade can express Python's explicit `shielded=False` for the
/// registration Shield default (D-170) without connecting.
#[test]
fn registration_shield_default_is_on_and_can_be_turned_off_cold() -> TestResult {
    let client = SyncClient::for_network("finney")?;
    assert!(client.auto_shield());
    client.set_auto_shield(false);
    assert!(!client.auto_shield());
    client.set_auto_shield(true);
    assert!(client.auto_shield());
    assert!(!client.is_started());
    client.close()?;
    Ok(())
}
