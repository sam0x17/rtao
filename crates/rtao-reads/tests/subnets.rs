// Derived from RaoFoundation/subtensor sdk/python/bittensor/reads/subnets.py @ d967d13588834f4f5aaa8ef4c8fc1a865d581462 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_emission_weights.py @ d967d13588834f4f5aaa8ef4c8fc1a865d581462 (Apache-2.0); modified by rtao.
//! First catalog reads through the public client and real SCALE fixtures.

#![allow(clippy::unwrap_used)] // Assertions must fail when fake-chain fixtures or responses are invalid.

use rtao_client::{Client, ClientConfig, Network};
use rtao_primitives::NetUid;
use rtao_reads::{Namespaces, reads::subnets};
use rtao_testkit::rpc::RpcClient;
use rtao_testkit::{FakeChain, FakeState};
use serde_json::json;

fn config() -> ClientConfig {
    let mut config = ClientConfig::new(Network::resolve_with("local", |_| None).unwrap()).unwrap();
    config.track_heads = false;
    config.runtime_cache_dir = None;
    config.config_store = None;
    config
}

#[tokio::test]
async fn raw_metagraph_preserves_runtime_record_and_decodes_compact_text() {
    let mut state = FakeState::default();
    state
        .seed_runtime(
            "SubnetInfoRuntimeApi",
            "get_metagraph",
            json!({"netuid": 42, "name": [207, 132], "symbol": [255], "block": 100}),
        )
        .unwrap();
    let chain = FakeChain::from_state(state);
    let client = Client::from_rpc(RpcClient::new(chain.clone()), config())
        .await
        .unwrap();
    let graph = subnets::metagraph(&client, NetUid(42)).await.unwrap();
    assert_eq!(graph["name"], json!("τ"));
    assert_eq!(graph["symbol"], json!("0xff"));
    assert_eq!(graph["netuid"], json!(42));
    assert_eq!(graph["block"], json!(100));
    assert!(graph["hotkeys"].is_array());
    assert!(
        chain
            .requests()
            .iter()
            .any(|request| request.method == "state_call"
                && request.params[0] == json!("SubnetInfoRuntimeApi_get_metagraph"))
    );
    chain.mutate_state(|state| {
        state
            .seed_runtime("SubnetInfoRuntimeApi", "get_metagraph", json!(null))
            .unwrap()
    });
    assert!(
        subnets::metagraph(&client, NetUid(65000))
            .await
            .unwrap()
            .is_null()
    );
    client.close().await;
}

#[tokio::test]
async fn token_symbols_retains_invalid_utf8_as_hex() {
    let mut state = FakeState::default();
    state
        .seed_python("SubtensorModule", "TokenSymbol", &[json!(1)], json!("τ"))
        .unwrap();
    state
        .seed_python(
            "SubtensorModule",
            "TokenSymbol",
            &[json!(42)],
            json!("0xff00"),
        )
        .unwrap();
    let chain = FakeChain::from_state(state);
    let client = Client::from_rpc(RpcClient::new(chain), config())
        .await
        .unwrap();
    let symbols = client.subnets().token_symbols().await.unwrap();
    assert_eq!(symbols.get(&NetUid(1)).map(String::as_str), Some("τ"));
    assert_eq!(symbols.get(&NetUid(42)).map(String::as_str), Some("0xff00"));
    client.close().await;
}

#[tokio::test]
async fn emission_rate_limit_uses_post_upgrade_metadata_at_activation() {
    use rtao_client::BlockRef;
    use rtao_core::runtime::Runtime;
    use rtao_primitives::emission_weights::OWNER_RATE_LIMIT_BLOCKS;
    use rtao_runtime::storage::subtensor_module as st;
    use std::sync::Arc;

    let old = Arc::new(
        Runtime::parse(
            include_bytes!("../../../vendor/metadata/finney/493.v15.scale"),
            493,
            2,
            42,
        )
        .unwrap(),
    );
    let new = Runtime::parse(
        include_bytes!("../../../vendor/metadata/finney/494.v15.scale"),
        494,
        2,
        42,
    )
    .unwrap();
    let mut state = FakeState::try_finney(new).unwrap();
    state.set_runtime_at(state.block_hash(98).unwrap(), old.clone());
    state.set_runtime_at(state.block_hash(99).unwrap(), old);
    state
        .seed(&st::SUBNET_EMISSION_WEIGHTS_RATE_LIMIT, (), 720u64)
        .unwrap();
    let chain = FakeChain::from_state(state);
    let client = Client::from_rpc(RpcClient::new(chain), config())
        .await
        .unwrap();
    let before = client.at(BlockRef::Number(99)).await.unwrap();
    let activation = client.at(BlockRef::Number(100)).await.unwrap();
    assert_eq!(activation.block().runtime.spec_version(), 493);
    assert_eq!(
        subnets::emission_weights_rate_limit_blocks(&before)
            .await
            .unwrap(),
        OWNER_RATE_LIMIT_BLOCKS
    );
    assert_eq!(
        subnets::emission_weights_rate_limit_blocks(&activation)
            .await
            .unwrap(),
        720
    );
    client.close().await;
}

// pyt: unit/test_emission_weights.py::test_read_decodes_runtime_payload
#[tokio::test]
async fn subnet_emission_weights_decodes_the_runtime_payload_and_live_root_inputs() {
    use rtao_primitives::emission_weights::{self as ew, DEFAULT_OWNER, DEFAULT_VALIDATOR, ONE};
    use rtao_runtime::storage::{subtensor_module as st, swap};
    use rtao_testkit::fixtures::catalog_samples::{
        EMISSION_ALPHA_ISSUANCE, EMISSION_ROOT_TAO, EMISSION_TAO_WEIGHT,
        emission_root_baseline_share, emission_weights_info,
    };
    let netuid = NetUid(1);
    let mut state = FakeState::default();
    let mut payload = emission_weights_info(netuid);
    payload["gamma_shares"] = json!([]);
    state
        .seed_runtime(
            "SubnetInfoRuntimeApi",
            "get_subnet_emission_weights_v2",
            payload,
        )
        .unwrap();
    state
        .seed(&st::TAO_WEIGHT, (), EMISSION_TAO_WEIGHT)
        .unwrap();
    state
        .seed(
            &st::SUBNET_TAO,
            (NetUid::ROOT,),
            rtao_primitives::TaoBalance(EMISSION_ROOT_TAO),
        )
        .unwrap();
    state
        .seed(
            &st::SUBNET_ALPHA_IN,
            (netuid,),
            rtao_primitives::AlphaBalance(0),
        )
        .unwrap();
    state
        .seed(
            &st::SUBNET_ALPHA_OUT,
            (netuid,),
            rtao_primitives::AlphaBalance(EMISSION_ALPHA_ISSUANCE),
        )
        .unwrap();
    state
        .seed(
            &swap::BALANCER_ALPHA_RESERVOIR,
            (netuid,),
            rtao_primitives::AlphaBalance(0),
        )
        .unwrap();
    let chain = FakeChain::from_state(state);
    let client = Client::from_rpc(RpcClient::new(chain.clone()), config())
        .await
        .unwrap();
    let requests = chain.requests().len();
    assert_eq!(
        subnets::subnet_emission_weights(&client, NetUid::ROOT)
            .await
            .unwrap(),
        None
    );
    assert_eq!(chain.requests().len(), requests);
    let info = subnets::subnet_emission_weights(&client, netuid)
        .await
        .unwrap()
        .unwrap();
    let baseline_parts = emission_root_baseline_share();
    let baseline = ew::share_to_float(baseline_parts);
    let miner = ONE - DEFAULT_OWNER - DEFAULT_VALIDATOR;
    assert_eq!(
        info.weights,
        [0, 0, DEFAULT_OWNER, DEFAULT_VALIDATOR, miner]
    );
    assert!((info.shares.owner - 0.18).abs() < 1e-4);
    assert!((info.global_tao_weight - 0.0527).abs() < 1e-4);
    assert_eq!(
        (info.root_tao, info.alpha_issuance),
        (EMISSION_ROOT_TAO, u128::from(EMISSION_ALPHA_ISSUANCE))
    );
    assert!((info.root_share - 0.0174).abs() < 1e-4);
    assert_eq!(info.root_share, baseline);
    assert_eq!(info.baseline_root_share, baseline);
    assert_eq!(info.baseline_root_parts, baseline_parts);
    assert_eq!(
        info.validator_share_after_root,
        ew::share_to_float(DEFAULT_VALIDATOR - baseline_parts)
    );
    assert!(!info.root_capped);
    assert_eq!(info.min_validator, baseline_parts + 1);
    assert_eq!(info.rules().min_validator, Some(baseline_parts + 1));
    assert!(!info.rules().created_via_lease);
    assert_eq!(info.rules().policy, ew::EmissionPolicy::Current);
    // No gamma shares are stored for the subnet.
    assert_eq!((info.gamma_share, info.rules().gamma_share), (0, 0));
    assert_eq!((info.block, info.last_change_block), (100, 0));
    assert!(info.rate_limit().owner_can_change_now);
    // The pure baseline formula agrees with the derived runtime payload.
    let pure = ew::baseline_root_share(
        info.global_tao_weight,
        EMISSION_ROOT_TAO as f64,
        EMISSION_ALPHA_ISSUANCE as f64,
    );
    assert!((pure - baseline).abs() <= baseline * 1e-9);
    // The record serializes Python's dataclass field order and names.
    let record = serde_json::to_value(&info).unwrap();
    assert_eq!(record["min_validator"], json!(baseline_parts + 1));
    assert_eq!(record["shares"]["validator"], json!(info.shares.validator));
    assert!(chain.requests().iter().any(|request| {
        request.method == "state_call"
            && request.params[0] == json!("SubnetInfoRuntimeApi_get_subnet_emission_weights_v2")
    }));
    // A recorded owner change moves the next allowed block.
    let key = subnets::emission_weights_rate_limit_key(netuid);
    chain.mutate_state(|state| {
        state
            .seed(&st::LAST_RATE_LIMITED_BLOCK, (key,), 90u64)
            .unwrap();
    });
    let info = subnets::subnet_emission_weights(&client, netuid)
        .await
        .unwrap()
        .unwrap();
    let rate = info.rate_limit();
    assert_eq!(
        (
            rate.last_change_block,
            rate.next_allowed_block,
            rate.blocks_until_allowed
        ),
        (90, 450, 350)
    );
    assert!(!rate.owner_can_change_now);
    assert_eq!(info.rate_limit_blocks, 360);
    assert_eq!(record["rate_limit_blocks"], json!(360));
    // The root subnet and missing subnets have no vector.
    chain.mutate_state(|state| {
        state
            .seed_runtime(
                "SubnetInfoRuntimeApi",
                "get_subnet_emission_weights_v2",
                json!(null),
            )
            .unwrap()
    });
    let requests = chain.requests().len();
    assert_eq!(
        subnets::subnet_emission_weights(&client, NetUid(9))
            .await
            .unwrap(),
        None
    );
    assert!(
        chain.requests()[requests..].iter().all(|request| {
            request.method != "state_getStorage"
                && request.params[0] != json!("SubnetInfoRuntimeApi_get_subnet_emission_weights")
        }),
        "a v2 null should end the read without storage or v1"
    );
    client.close().await;
}

#[tokio::test]
async fn subnet_emission_weights_v2_uses_pinned_metadata_and_propagates_errors() {
    use rtao_core::runtime::Runtime;
    use rtao_testkit::{Reply, fixtures::catalog_samples::emission_weights_info};

    let runtime = Runtime::parse(
        include_bytes!("../../../vendor/metadata/finney/498.v15.scale"),
        498,
        2,
        42,
    )
    .unwrap();
    let api = "SubnetInfoRuntimeApi";
    let method = "get_subnet_emission_weights_v2";
    let netuid = NetUid(1);
    let mut state = FakeState::try_finney(runtime).unwrap();
    let mut info = emission_weights_info(netuid);
    info["gamma_shares"] = json!([[2, 17]]);
    state.seed_runtime(api, method, info).unwrap();
    let chain = FakeChain::from_state(state);
    let client = Client::from_rpc(RpcClient::new(chain.clone()), config())
        .await
        .unwrap();
    let info = subnets::subnet_emission_weights(&client, netuid)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(info.gamma_share, 17);
    assert_eq!(info.gamma_shares.get(&2), Some(&17));
    assert_eq!(
        info.rules().policy,
        rtao_primitives::emission_weights::EmissionPolicy::Legacy
    );

    // V1 would succeed, so a fallback on an ordinary RPC failure would mask it.
    chain.mutate_state(|state| {
        state
            .seed_runtime(
                api,
                "get_subnet_emission_weights",
                emission_weights_info(netuid),
            )
            .unwrap();
        state.set_handler("state_call", |state, request| {
            if request.params[0] == "SubnetInfoRuntimeApi_get_subnet_emission_weights_v2" {
                Reply::error(-32000, "emission runtime call failed", None)
            } else {
                state.dispatch(request)
            }
        });
    });
    assert!(
        subnets::subnet_emission_weights(&client, netuid)
            .await
            .unwrap_err()
            .to_string()
            .contains("emission runtime call failed")
    );
    client.close().await;
}

// pyt: unit/test_emission_weights.py::test_read_sums_the_gamma_shares
#[tokio::test]
async fn subnet_emission_weights_sums_the_gamma_shares() {
    use rtao_primitives::emission_weights as ew;
    use rtao_runtime::storage::subtensor_module as st;
    use rtao_testkit::fixtures::catalog_samples::emission_weights_info;
    let netuid = NetUid(1);
    let gamma = ew::parse_share("10%").unwrap();
    let seeded = |runtime| {
        let mut state = FakeState::new(std::sync::Arc::new(runtime));
        state
            .seed_runtime(
                "SubnetInfoRuntimeApi",
                "get_subnet_emission_weights",
                emission_weights_info(netuid),
            )
            .unwrap();
        state
    };
    let legacy = rtao_core::runtime::Runtime::parse(
        include_bytes!("../../../vendor/metadata/finney/497.v15.scale"),
        497,
        2,
        42,
    )
    .unwrap();
    assert!(
        rtao_core::ops::runtime_api::runtime_api_method(
            &legacy,
            "SubnetInfoRuntimeApi",
            "get_subnet_emission_weights_v2"
        )
        .is_err()
    );
    let mut state = seeded(legacy);
    // Two subnets' gamma shares: 4% and 6%.
    state
        .seed(
            &st::SUBNET_GAMMA_EMISSION,
            (netuid,),
            vec![
                (NetUid(2), ew::parse_share("4%").unwrap()),
                (NetUid(3), gamma - ew::parse_share("4%").unwrap()),
            ],
        )
        .unwrap();
    for (target, whitelisted, enabled) in [
        (NetUid(2), true, true),
        (NetUid(3), true, true),
        (NetUid(4), true, false),
        (NetUid(5), false, true),
    ] {
        state
            .seed(
                &st::SUBNET_GAMMA_EMISSION_WHITELISTED,
                (target,),
                whitelisted,
            )
            .unwrap();
        state
            .seed(&st::SUBNET_GAMMA_ENABLED, (target,), enabled)
            .unwrap();
    }
    state
        .seed_typed("SubtensorModule", "SubnetUidToLeaseId", (netuid,), 7u32)
        .unwrap();
    let client = Client::from_rpc(RpcClient::new(FakeChain::from_state(state)), config())
        .await
        .unwrap();
    let info = subnets::subnet_emission_weights(&client, netuid)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(info.gamma_share, gamma);
    assert_eq!(info.rules().gamma_share, gamma);
    assert_eq!(info.rules().policy, ew::EmissionPolicy::Legacy);
    assert_eq!(
        info.gamma_shares,
        std::collections::BTreeMap::from([
            (2, ew::parse_share("4%").unwrap()),
            (3, gamma - ew::parse_share("4%").unwrap()),
        ])
    );
    assert_eq!(
        info.gamma_targets,
        Some(std::collections::BTreeMap::from([
            (2, true),
            (3, true),
            (4, false),
        ]))
    );
    assert_eq!(info.rules().gamma_targets, info.gamma_targets);
    assert!(info.leased && info.rules().leased);
    let record = serde_json::to_value(&info).unwrap();
    assert_eq!(
        record["gamma_shares"]["2"],
        json!(ew::parse_share("4%").unwrap())
    );
    assert_eq!(
        record["gamma_targets"],
        json!({"2":true,"3":true,"4":false})
    );
    assert_eq!(record["leased"], true);
    assert_eq!(
        subnets::gamma_emission_shares(&client, netuid)
            .await
            .unwrap(),
        std::collections::BTreeMap::from([
            (2, ew::parse_share("4%").unwrap()),
            (3, gamma - ew::parse_share("4%").unwrap()),
        ]),
    );
    assert_eq!(
        subnets::gamma_emission_share(&client, netuid)
            .await
            .unwrap(),
        gamma
    );
    assert_eq!(
        subnets::gamma_emission_share(&client, NetUid(2))
            .await
            .unwrap(),
        0
    );
    client.close().await;

    // A runtime without gamma emission (runtime 488) has no shares to count.
    let historical = rtao_core::runtime::Runtime::parse(
        include_bytes!("../../../vendor/metadata/finney/488.v15.scale"),
        488,
        1,
        42,
    )
    .unwrap();
    let mut state = seeded(historical);
    state
        .seed_runtime(
            "SubnetInfoRuntimeApi",
            "get_subnet_emission_weights",
            serde_json::Value::Null,
        )
        .unwrap();
    let chain = FakeChain::from_state(state);
    let client = Client::from_rpc(RpcClient::new(chain.clone()), config())
        .await
        .unwrap();
    let previous = chain.requests().len();
    assert!(
        subnets::subnet_emission_weights(&client, NetUid(9))
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        chain.requests()[previous..]
            .iter()
            .all(|request| !request.method.starts_with("state_getStorage"))
    );
    chain
        .mutate_state(|state| {
            state.seed_runtime(
                "SubnetInfoRuntimeApi",
                "get_subnet_emission_weights",
                emission_weights_info(netuid),
            )
        })
        .unwrap();
    assert_eq!(
        subnets::gamma_emission_share(&client, netuid)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        subnets::gamma_emission_targets(&client).await.unwrap(),
        None
    );
    let legacy = subnets::subnet_emission_weights_info(&client, netuid)
        .await
        .unwrap()
        .unwrap();
    assert!(legacy.gamma_shares.is_empty());
    let info = subnets::subnet_emission_weights(&client, netuid)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(info.rules().gamma_targets, None);
    assert_eq!(
        serde_json::to_value(info).unwrap()["gamma_targets"],
        json!({})
    );
    client.close().await;
}

#[tokio::test]
async fn gamma_emission_shares_reject_duplicate_targets_and_total_overflow() {
    use rtao_runtime::storage::subtensor_module as st;
    for (shares, expected) in [
        (
            vec![(NetUid(2), 1u64), (NetUid(2), 2)],
            "gamma target appears more than once",
        ),
        (
            vec![(NetUid(2), u64::MAX), (NetUid(3), 1)],
            "gamma shares exceed u64",
        ),
    ] {
        let mut state = FakeState::default();
        state
            .seed(&st::SUBNET_GAMMA_EMISSION, (NetUid(1),), shares)
            .unwrap();
        let client = Client::from_rpc(RpcClient::new(FakeChain::from_state(state)), config())
            .await
            .unwrap();
        let error = subnets::gamma_emission_share(&client, NetUid(1))
            .await
            .unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
        client.close().await;
    }
}

#[test]
fn emission_weights_runtime_record_refuses_changed_shapes() {
    use rtao_core::{DynValue, codec::Value};
    let record = |weights: Vec<Value>| {
        DynValue::new(Value::record(vec![
            ("netuid".into(), Value::Uint(1)),
            ("weights".into(), Value::List(weights)),
            ("burn".into(), Value::Uint(0)),
            ("recycle".into(), Value::Uint(0)),
            ("owner".into(), Value::Uint(1)),
            ("validator".into(), Value::Uint(2)),
            ("miner".into(), Value::Uint(3)),
            ("root_baseline_share".into(), Value::Uint(4)),
            ("root_share".into(), Value::Uint(2)),
            ("created_via_lease".into(), Value::Bool(true)),
        ]))
    };
    let info = subnets::SubnetEmissionWeightsInfo::decode(&record(vec![
        Value::Uint(0),
        Value::Uint(0),
        Value::Uint(1),
    ]))
    .unwrap();
    assert_eq!(info.weights, [0, 0, 1, 0, 0]);
    assert!(info.created_via_lease);
    assert!(subnets::SubnetEmissionWeightsInfo::decode(&record(vec![Value::Uint(0); 6])).is_err());
    assert!(
        subnets::SubnetEmissionWeightsInfo::decode(&record(vec![Value::Str("x".into())])).is_err()
    );
}
