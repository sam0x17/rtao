// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_lending_commands.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.
//! Finney lending reads against metadata-backed runtime fixtures.

use std::error::Error;

use rtao_client::{Client, ClientConfig, Network, View};
use rtao_primitives::{AccountId, DynBalance, NetUid};
use rtao_reads::{Namespaces, ReadError, generated::interfaces};
use rtao_testkit::{FakeChain, FakeState, fakes::RpcRequest, rpc::RpcClient};
use serde_json::{Value, json};

#[tokio::test]
async fn parameter_read_reports_current_switches_units_and_defaults() -> Result<(), Box<dyn Error>>
{
    for (funding, legacy, expected) in [
        (None, false, "lift"),
        (Some("Lift"), false, "lift"),
        (Some("Mint"), false, "mint"),
        (None, true, "mint"),
    ] {
        let mut state = FakeState::try_default()?;
        if let Some(kind) = funding {
            state.seed_python("Lending", "ShortFunding", &[], json!(kind))?;
        }
        if legacy {
            state.patch_metadata(|metadata| {
                if let Some(storage) = metadata
                    .pallets
                    .iter_mut()
                    .find(|pallet| pallet.name == "Lending")
                    .and_then(|pallet| pallet.storage.as_mut())
                {
                    storage.entries.retain(|entry| {
                        !matches!(
                            entry.name.as_str(),
                            "ShortFunding"
                                | "LongYieldPerRootProportion"
                                | "ShortYieldPerRootProportion"
                        )
                    });
                }
            })?;
            advertise_lending_v1(&mut state)?;
        }
        let chain = FakeChain::from_state(state);
        let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
        config.track_heads = false;
        config.runtime_cache_dir = None;
        config.config_store = None;
        let client = Client::from_rpc(RpcClient::new(chain), config).await?;
        let expected_version = if legacy { 1 } else { 2 };
        let pinned = client.pin().await?;
        assert_eq!(
            pinned.block().runtime.runtime_api_version(API),
            Some(expected_version)
        );
        let result = pinned.lending().lending_params().await?;
        assert_eq!(result["short_funding"], expected);
        assert_eq!(result["shorting_enabled"], true);
        assert_eq!(result["longing_enabled"], true);
        assert_eq!(result["buy_longing_enabled"], true);
        assert_eq!(result["short_yield_per_root_proportion"], 2);
        assert_eq!(result["long_yield_per_root_proportion"], 2);
        assert_eq!(result["short"]["cover_bps"], 40_000);
        assert_eq!(result["long"]["dump_cover_bps"], 10_000);
        assert_eq!(result["lending"]["apr_bps"], 1_800);
        assert_eq!(
            result["lending"]["min_notional_tao"],
            json!(rtao_primitives::DynBalance::from_rao(
                1_000_000_000,
                rtao_primitives::NetUid::ROOT
            ))
        );
        client.close().await;
    }
    Ok(())
}

const API: &str = "LendingRuntimeApi";
const NET: NetUid = NetUid(7);
const COLDKEY: AccountId = AccountId([1; 32]);
const HOTKEY: AccountId = AccountId([2; 32]);

fn advertise_lending_v1(state: &mut FakeState) -> Result<(), Box<dyn Error>> {
    let request = RpcRequest {
        id: json!(1),
        method: "state_getRuntimeVersion".into(),
        params: json!([]),
    };
    let mut version = state
        .dispatch(&request)
        .outcome
        .ok_or("the fake runtime must respond with its version")?
        .map_err(|error| format!("the runtime version request failed: {error:?}"))?;
    let lending = version["apis"]
        .as_array_mut()
        .ok_or("the fake runtime version must list its APIs")?
        .iter_mut()
        .find(|entry| entry[0] == "0x4fd044c5acf6fd0b")
        .ok_or("the fake runtime must advertise LendingRuntimeApi")?;
    lending[1] = json!(1);
    state.set_result(request.method, version);
    Ok(())
}

async fn lending_client(state: FakeState) -> Result<(Client, FakeChain), Box<dyn Error>> {
    let chain = FakeChain::from_state(state);
    let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
    config.track_heads = false;
    config.runtime_cache_dir = None;
    config.config_store = None;
    let client = Client::from_rpc(RpcClient::new(chain.clone()), config).await?;
    Ok((client, chain))
}

fn balance(rao: u64, netuid: NetUid) -> Value {
    json!(DynBalance::from_rao(rao, netuid))
}

#[tokio::test]
async fn lending_market_prefers_v2_and_reads_the_legacy_market() -> Result<(), Box<dyn Error>> {
    for legacy in [false, true] {
        let mut state = FakeState::try_default()?;
        if legacy {
            state.patch_metadata(|metadata| {
                for api in metadata.apis.iter_mut().filter(|api| api.name == API) {
                    api.methods.retain(|method| method.name != "market_v2");
                }
            })?;
            advertise_lending_v1(&mut state)?;
        }
        let method = if legacy { "market" } else { "market_v2" };
        let mut market = json!({
            "netuid": NET,
            "in_emission_set": true,
            "is_dissolving": false,
            "pool_tao": 11,
            "pool_alpha": 22,
            "spot_price": { "bits": 3u128 << 63 },
            "staker_yield_bps": 30,
            "base_rate_bps": 40,
            "synthetic_outstanding": 50,
            "short_proceeds_total": 60,
            "cap_room": 70,
            "residual_alpha": 80,
            "long_base_rate_bps": 90,
            "long_lift_total": 100,
            "long_cap_room": 110,
        });
        if !legacy {
            market["long_staker_yield_bps"] = json!(31);
        }
        state.seed_runtime(API, method, market)?;
        let (client, chain) = lending_client(state).await?;
        let record = interfaces::lending_market(&client, NET)
            .await?
            .ok_or("expected a lending market")?;
        assert_eq!(record["spot_price"], 1.5);
        assert_eq!(record["pool_tao"], balance(11, NetUid::ROOT));
        assert_eq!(record["pool_alpha"], balance(22, NET));
        assert_eq!(record["short_room_tao"], balance(70, NetUid::ROOT));
        assert_eq!(
            record["long_staker_yield_bps"],
            if legacy { 30 } else { 31 }
        );
        let requested = format!("{API}_{method}");
        let calls: Vec<Value> = chain
            .requests()
            .into_iter()
            .filter(|request| request.method == "state_call")
            .map(|request| request.params[0].clone())
            .filter(|method| {
                method
                    .as_str()
                    .is_some_and(|method| method.starts_with(API))
            })
            .collect();
        assert_eq!(calls, [json!(requested)]);
        chain.mutate_state(|state| state.seed_runtime(API, method, Value::Null))?;
        assert!(interfaces::lending_market(&client, NET).await?.is_none());
        client.close().await;
    }
    Ok(())
}

fn short_info(netuid: NetUid, kind: &str) -> Value {
    json!({
        "netuid": netuid,
        "position": {
            "kind": kind, "q": 31, "proceeds": 13, "lifted_tao": 11, "collateral": 29,
            "opened_at": 100, "charge_by": 107,
        },
        "notional": 17, "rate_bps": 400, "ends_from": 110, "ends_by": 125, "custody": HOTKEY,
    })
}

fn long_info(netuid: NetUid) -> Value {
    json!({
        "netuid": netuid,
        "position": {
            "hotkey": HOTKEY, "lifted_tao": 41, "lifted_alpha": 43, "collateral": 47,
            "opened_at": 101, "charge_by": 108,
        },
        "sale_value": 53, "rate_bps": 700, "ends_from": 111, "ends_by": 128,
    })
}

#[tokio::test]
async fn position_reads_decode_units_fields_and_runtime_order() -> Result<(), Box<dyn Error>> {
    let mut state = FakeState::try_default()?;
    let other = NetUid(3);
    state.seed_runtime(API, "position", short_info(NET, "Lift"))?;
    state.seed_runtime(
        API,
        "positions_of",
        json!([short_info(NET, "Lift"), short_info(other, "Mint")]),
    )?;
    state.seed_runtime(API, "long_position", long_info(NET))?;
    state.seed_runtime(API, "longs_of", json!([long_info(NET), long_info(other)]))?;
    state.seed_runtime(API, "buy_long_position", long_info(NET))?;
    state.seed_runtime(
        API,
        "buy_longs_of",
        json!([long_info(other), long_info(NET)]),
    )?;
    let (client, chain) = lending_client(state).await?;
    let short = interfaces::short_position(&client, NET, COLDKEY)
        .await?
        .ok_or("expected a short position")?;
    assert_eq!(short["kind"], "lift");
    assert_eq!(short["coldkey"], json!(COLDKEY));
    assert_eq!(short["amount_alpha"], balance(31, NET));
    assert_eq!(short["lifted_tao"], balance(11, NetUid::ROOT));
    assert_eq!(short["custody"], json!(HOTKEY));
    let shorts = interfaces::short_positions(&client, COLDKEY).await?;
    assert_eq!(shorts[0], short);
    assert_eq!(shorts[1]["kind"], "mint");
    assert_eq!(shorts[1]["netuid"], json!(other));
    let long = interfaces::long_position(&client, NET, COLDKEY)
        .await?
        .ok_or("expected a long position")?;
    assert_eq!(long["hotkey"], json!(HOTKEY));
    assert_eq!(long["amount_tao"], balance(41, NetUid::ROOT));
    assert_eq!(long["collateral_alpha"], balance(47, NET));
    assert_eq!(long["ends_by"], 128);
    let longs = interfaces::long_positions(&client, COLDKEY).await?;
    assert_eq!(longs[0], long);
    assert_eq!(longs[1]["netuid"], json!(other));
    assert_eq!(
        interfaces::buy_long_position(&client, NET, COLDKEY).await?,
        Some(long.clone())
    );
    let buying_longs = interfaces::buy_long_positions(&client, COLDKEY).await?;
    assert_eq!(buying_longs[0]["netuid"], json!(other));
    assert_eq!(buying_longs[1], long);
    chain.mutate_state(|state| {
        state.seed_runtime(API, "position", Value::Null)?;
        state.seed_runtime(API, "longs_of", json!([]))
    })?;
    assert!(
        interfaces::short_position(&client, NET, COLDKEY)
            .await?
            .is_none()
    );
    assert!(
        interfaces::long_positions(&client, COLDKEY)
            .await?
            .is_empty()
    );
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn lending_quotes_keep_dispatch_errors_units_and_cover_rules() -> Result<(), Box<dyn Error>> {
    let mut state = FakeState::try_default()?;
    state.seed_runtime(
        API,
        "quote_open_short",
        json!({"Ok": {
            "proceeds": 11, "notional": 13, "cover": 17, "min_collateral": 6,
        }}),
    )?;
    state.seed_runtime(
        API,
        "quote_close_short",
        json!({"Ok": {
            "interest": 3, "cost": 5, "refund": 7,
        }}),
    )?;
    state.seed_runtime(
        API,
        "quote_open_long",
        json!({"Ok": {
            "lifted_alpha": u64::MAX - 2, "required_alpha": u64::MAX - 1,
        }}),
    )?;
    state.seed_runtime(
        API,
        "quote_open_buy_long",
        json!({"Ok": {
            "lifted_alpha": 7, "required_alpha": 15, "alpha_bought": 20,
        }}),
    )?;
    state.seed_runtime(
        API,
        "quote_close_long",
        json!({"Ok": {
            "interest_burned": 11, "alpha_sold": 13, "lifted_tao": 17,
            "collateral_returned": 19, "lifted_alpha": 23,
        }}),
    )?;
    state.seed_runtime(
        API,
        "quote_close_buy_long",
        json!({"Ok": {
            "interest_burned": 11, "interest_alpha_sold": 13, "lifted_tao": 17,
            "collateral_returned": 19, "lifted_alpha": 23, "alpha_sold": 29,
        }}),
    )?;
    let (client, chain) = lending_client(state).await?;
    let short = interfaces::quote_open_short(&client, NET, 1.5).await?;
    assert_eq!(short["amount_alpha"], balance(1_500_000_000, NET));
    assert_eq!(short["min_collateral_tao"], balance(6, NetUid::ROOT));
    let close = interfaces::quote_close_short(&client, NET, COLDKEY).await?;
    assert_eq!(close["buyback_cost_tao"], balance(5, NetUid::ROOT));
    let open = interfaces::quote_open_long(&client, NET, 1.25, 2.5).await?;
    assert_eq!(open["covered"], true);
    assert_eq!(open["min_collateral_alpha"], balance(1, NET));
    let buying = interfaces::quote_open_buy_long(&client, NET, 1.25, 0.0).await?;
    assert_eq!(buying["bought_alpha"], balance(20, NET));
    assert_eq!(buying["covered"], false);
    assert_eq!(buying["min_collateral_alpha"], balance(8, NET));
    let close = interfaces::quote_close_long(&client, NET, COLDKEY).await?;
    assert_eq!(close["repay_tao"], balance(17, NetUid::ROOT));
    assert_eq!(close["interest_alpha_sold"], balance(13, NET));
    assert!(close.get("repay_alpha_sold").is_none());
    let close = interfaces::quote_close_buy_long(&client, NET, COLDKEY).await?;
    assert_eq!(close["repay_alpha_sold"], balance(29, NET));

    let args = [
        NET.0.to_le_bytes().as_slice(),
        &1_250_000_000u64.to_le_bytes(),
        &2_500_000_000u64.to_le_bytes(),
    ]
    .concat();
    assert!(chain.requests().iter().any(|request| {
        request.method == "state_call"
            && request.params[0] == "LendingRuntimeApi_quote_open_long"
            && request.params[1] == format!("0x{}", hex::encode(args.as_slice()))
    }));

    chain.mutate_state(|state| {
        state.seed_runtime(
            API,
            "quote_open_long",
            json!({"Ok": {
                "lifted_alpha": 1, "required_alpha": u64::MAX,
            }}),
        )?;
        state.seed_runtime(API, "quote_close_short", json!({"Err": "BadOrigin"}))
    })?;
    let sentinel = interfaces::quote_open_long(&client, NET, 1.0, 1.0).await?;
    assert_eq!(sentinel["covered"], false);
    assert!(sentinel["required_alpha"].is_null());
    assert!(sentinel["min_collateral_alpha"].is_null());
    assert!(matches!(
        interfaces::quote_close_short(&client, NET, COLDKEY).await,
        Err(ReadError::Chain { .. })
    ));
    client.close().await;
    Ok(())
}
