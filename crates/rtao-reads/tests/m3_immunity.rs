// Derived from RaoFoundation/subtensor sdk/python/bittensor/reads/base.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
//! Native scalar values through metadata-backed storage and read dispatch.
#![allow(clippy::unwrap_used)] // Invalid fixtures must fail the test assertions.

use rtao_client::{BlockRef, Client, ClientConfig, Network, ReadKind};
use rtao_primitives::NetUid;
use rtao_reads::{
    Namespaces, ReadError, ReadName, dispatch, fill_defaults, reads::hyperparameters,
};
use rtao_testkit::rpc::RpcClient;
use rtao_testkit::{FakeChain, FakeState, RecordingView};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

async fn client(state: FakeState) -> (Client, FakeChain) {
    let mut config = ClientConfig::new(Network::resolve_with("local", |_| None).unwrap()).unwrap();
    config.track_heads = false;
    config.runtime_cache_dir = None;
    config.config_store = None;
    let chain = FakeChain::from_state(state);
    let client = Client::from_rpc(RpcClient::new(chain.clone()), config)
        .await
        .unwrap();
    (client, chain)
}

fn params(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

fn seed(state: &mut FakeState, netuid: u16, value: u16) {
    state
        .seed_python(
            "SubtensorModule",
            "ImmunityPeriod",
            &[json!(netuid)],
            json!(value),
        )
        .unwrap();
}

#[tokio::test]
async fn native_values_and_metadata_default_match_all_public_entry_points() {
    let mut state = FakeState::new(FakeState::default().runtime);
    seed(&mut state, 0, 0);
    seed(&mut state, u16::MAX, u16::MAX);
    let (client, _) = client(state).await;

    // Netuid 1 has no stored override, so the runtime's default applies.
    for (netuid, expected) in [(0, 0u16), (u16::MAX, u16::MAX), (1, 4096)] {
        let actual = dispatch(
            &client,
            ReadName::ImmunityPeriod,
            &params(json!({"netuid":netuid})),
        )
        .await
        .unwrap();
        assert_eq!(actual.as_u64(), Some(u64::from(expected)));
        assert!(!actual.is_f64());
        assert_eq!(
            hyperparameters::immunity_period(&client, NetUid(netuid))
                .await
                .unwrap(),
            expected
        );
        let typed: u16 = client
            .hyperparameters()
            .immunity_period(NetUid(netuid))
            .await
            .unwrap();
        assert_eq!(typed, expected);
    }
    client.close().await;
}

#[tokio::test]
async fn missing_and_invalid_native_keys_do_no_io() {
    let (client, chain) = client(FakeState::default()).await;
    let name = ReadName::ImmunityPeriod;
    assert!(name.catalog_spec().params[0].required);
    let supplied = params(json!({"netuid":0}));
    assert_eq!(fill_defaults(name, &supplied).unwrap(), supplied);
    let before = chain.requests().len();
    for args in [
        json!({}),
        json!({"netuid":null}),
        json!({"netuid":-1}),
        json!({"netuid":65536}),
        json!({"netuid":1.5}),
        json!({"netuid":1,"unexpected":true}),
    ] {
        assert!(matches!(
            dispatch(&client, name, &params(args)).await,
            Err(ReadError::InvalidParam { .. })
        ));
    }
    assert_eq!(chain.requests().len(), before);
    client.close().await;
}

#[tokio::test]
async fn scalar_reads_require_a_subnet_only_for_keyed_storage() {
    let keyed = [
        (
            ReadName::WeightsRateLimit,
            "WeightsSetRateLimit",
            json!(7),
            json!(7),
        ),
        (ReadName::Difficulty, "Difficulty", json!(8), json!(8)),
        (
            ReadName::MinAllowedWeights,
            "MinAllowedWeights",
            json!(9),
            json!(9),
        ),
        (
            ReadName::MaxWeightLimit,
            "MaxWeightsLimit",
            json!(10),
            json!(10),
        ),
        (
            ReadName::ImmunityPeriod,
            "ImmunityPeriod",
            json!(11),
            json!(11),
        ),
        (
            ReadName::RevealPeriod,
            "RevealPeriodEpochs",
            json!(12),
            json!(12),
        ),
        (
            ReadName::SubnetEmissionEnabled,
            "SubnetEmissionEnabled",
            json!(true),
            json!(1),
        ),
        (
            ReadName::SubnetGammaEmissionWhitelisted,
            "SubnetGammaEmissionWhitelisted",
            json!(false),
            json!(0),
        ),
        (
            ReadName::BlocksSinceLastStep,
            "BlocksSinceLastStep",
            json!(13),
            json!(13),
        ),
    ];
    let mut state = FakeState::default();
    for (_, item, stored, _) in &keyed {
        state
            .seed_python("SubtensorModule", item, &[json!(3)], stored.clone())
            .unwrap();
    }
    state
        .seed_python("SubtensorModule", "TxRateLimit", &[], json!(42))
        .unwrap();
    let (client, chain) = client(state).await;
    let snapshot = client.at(BlockRef::Number(99)).await.unwrap();
    for (name, item, _, expected) in keyed {
        let catalog = name.catalog_spec();
        assert_eq!(catalog.params.len(), 1);
        assert_eq!(catalog.params[0].name, "netuid");
        assert!(catalog.params[0].required);
        assert!(catalog.params[0].default_json.is_none());
        let before = chain.requests().len();
        for args in [json!({}), json!({"netuid": null})] {
            assert!(matches!(
                dispatch(&snapshot, name, &params(args)).await,
                Err(ReadError::InvalidParam { .. })
            ));
        }
        assert_eq!(chain.requests().len(), before);
        let view = RecordingView::new(snapshot.clone());
        assert_eq!(
            dispatch(&view, name, &params(json!({"netuid": 3})))
                .await
                .unwrap(),
            expected
        );
        let touches = view.touches();
        assert_eq!(touches.len(), 1);
        assert_eq!(touches[0].pallet_or_api, "SubtensorModule");
        assert_eq!(touches[0].item, item);
        assert_eq!(touches[0].at, Some(snapshot.block().hash));
    }
    let name = ReadName::TxRateLimit;
    assert!(name.catalog_spec().params.is_empty());
    let view = RecordingView::new(snapshot);
    assert_eq!(dispatch(&view, name, &Map::new()).await.unwrap(), json!(42));
    let touches = view.touches();
    assert_eq!(touches.len(), 1);
    assert_eq!(touches[0].pallet_or_api, "SubtensorModule");
    assert_eq!(touches[0].item, "TxRateLimit");
    client.close().await;
}

#[tokio::test]
async fn pinned_samples_keep_old_state_and_cover_exact_descriptor_hits() {
    let mut state = FakeState::default();
    seed(&mut state, 1, 12);
    let (client, chain) = client(state).await;
    let old = client.at(BlockRef::Number(100)).await.unwrap();
    chain.advance(1).unwrap();
    chain.mutate_state(|state| seed(state, 1, 33));
    let current = client.at(BlockRef::Number(101)).await.unwrap();
    assert_ne!(old.block().hash, current.block().hash);

    let name = ReadName::ImmunityPeriod;
    let mut union = BTreeSet::new();
    for (snapshot, expected) in [(old, 12), (current, 33)] {
        let hash = snapshot.block().hash;
        let view = RecordingView::new(snapshot);
        let before = chain.requests().len();
        assert_eq!(
            dispatch(&view, name, &params(json!({"netuid":1})))
                .await
                .unwrap(),
            json!(expected)
        );
        assert_eq!(view.block_hashes(), BTreeSet::from([hash]));
        let touches = view.touches();
        assert!(!touches.is_empty());
        for touch in touches {
            assert_eq!(touch.at, Some(hash));
            assert!(name.spec().hits.iter().any(|hit| hit.matches(&touch)));
            union.insert((touch.kind, touch.pallet_or_api, touch.item));
        }
        let requests = chain.requests();
        let storage: Vec<_> = requests[before..]
            .iter()
            .filter(|request| request.method == "state_queryStorageAt")
            .collect();
        assert_eq!(storage.len(), 1);
        assert_eq!(
            storage[0].params[1],
            json!(format!("0x{}", hex::encode(hash.0)))
        );
    }
    let expected: BTreeSet<_> = name
        .spec()
        .hits
        .iter()
        .map(|hit| {
            let kind = match hit.kind {
                rtao_reads::HitKind::Storage => ReadKind::Storage,
                rtao_reads::HitKind::RuntimeApi => ReadKind::RuntimeApi,
                rtao_reads::HitKind::Constant => ReadKind::Constant,
            };
            (kind, hit.container.to_owned(), hit.name.to_owned())
        })
        .collect();
    assert_eq!(union, expected);
    assert_eq!(
        union,
        BTreeSet::from([(
            ReadKind::Storage,
            "SubtensorModule".to_owned(),
            "ImmunityPeriod".to_owned(),
        )])
    );
    client.close().await;
}
