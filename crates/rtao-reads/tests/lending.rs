// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_lending_commands.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.
//! Finney lending parameter readback and older storage defaults.

use std::error::Error;

use rtao_client::{Client, ClientConfig, Network};
use rtao_testkit::{FakeChain, FakeState, rpc::RpcClient};
use serde_json::json;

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
        }
        let chain = FakeChain::from_state(state);
        let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
        config.track_heads = false;
        config.runtime_cache_dir = None;
        config.config_store = None;
        let client = Client::from_rpc(RpcClient::new(chain), config).await?;
        let result = rtao_reads::generated::interfaces::lending_params(&client).await?;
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
