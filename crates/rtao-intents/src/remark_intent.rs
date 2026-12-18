// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/remark.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_remark.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.

use rtao_client::View;
use rtao_primitives::pyfmt::string_repr;
use rtao_runtime::calls::system;
use rtao_tx::{BuildCx, Built, Intent, IntentError};

use crate::remark::Remark;

impl Intent for Remark {
    fn summary(&self) -> String {
        format!("record the remark {} on chain", string_repr(&self.remark))
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        let call = system::remark_with_event(self.remark.as_bytes().to_vec());
        Ok(Built::new(call.compose(cx.runtime)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rtao_client::{BlockRef, Client, ClientConfig, DynView, Network};
    use rtao_primitives::AccountId;
    use rtao_testkit::{FakeChain, FakeState, RecordingView, rpc::RpcClient};
    use rtao_tx::{IntentInterface, IntentRegistry, OriginView, SystemClock};
    use serde_json::json;

    #[tokio::test]
    async fn remark_tool_composes_utf8_bytes_with_event() -> anyhow::Result<()> {
        let chain = FakeChain::from_state(FakeState::try_default()?);
        let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
        config.track_heads = false;
        config.runtime_cache_dir = None;
        config.config_store = None;
        let client = Client::from_rpc(RpcClient::new(chain.clone()), config).await?;
        let snapshot = client.at(BlockRef::Finalized).await?;
        let view = RecordingView::new(snapshot.clone());
        let cx: BuildCx<'_, dyn DynView> = BuildCx {
            view: &view,
            origin: OriginView::Account(AccountId([7; 32])),
            runtime: &snapshot.block().runtime,
            clock: &SystemClock,
            spec: Remark::SPEC,
        };
        let requests = chain.requests().len();

        let raw = json!({"remark": "subnet 1 channel claim ✓"});
        let intent = crate::Registry.from_tool("remark", raw)?;
        assert_eq!(
            intent.summary_dyn(),
            "record the remark 'subnet 1 channel claim ✓' on chain"
        );
        let built = intent.build_dyn(&cx).await?;
        assert_eq!(
            built.call.as_bytes(),
            b"\0\x07\x68subnet 1 channel claim \xe2\x9c\x93"
        );
        assert!(built.extras.is_empty());
        assert!(view.touches().is_empty());
        assert_eq!(chain.requests().len(), requests);

        let escaped = Remark {
            remark: "it's\npublic".into(),
        };
        assert_eq!(
            escaped.summary(),
            "record the remark \"it's\\npublic\" on chain"
        );
        client.close().await;
        Ok(())
    }
}
