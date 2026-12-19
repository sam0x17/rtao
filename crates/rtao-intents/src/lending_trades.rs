// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/lending.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.

use rtao_client::View;
use rtao_primitives::{DynBalance, Money, NetUid, pyfmt};
use rtao_reads::reads::lending::{simulate_close_long, simulate_close_short};
use rtao_runtime::calls::lending;
use rtao_tx::{
    BuildCx, Built, FactsTitle, Intent, IntentError, IntentPreflight, PreflightCx, Spend,
    multisig::free_balance,
    pinned::{compose_pinned, derived_u64},
};
use serde_json::{Map, Value, json};

use crate::{CloseBuyLong, CloseLong, CloseShort, intent_read_error};

pub(crate) fn quote_facts(preview: &mut IntentPreflight, facts: Vec<(&str, String)>) {
    preview.effects.extend(
        facts
            .iter()
            .map(|(label, value)| format!("{label}: {value}")),
    );
    preview.facts = facts
        .into_iter()
        .map(|(label, value)| (label.to_owned(), value))
        .collect();
    preview.facts_title = FactsTitle::Quote;
}

pub(crate) fn quote_fields<const N: usize>(fields: [(&str, u64); N]) -> Map<String, Value> {
    fields
        .into_iter()
        .map(|(name, rao)| {
            (
                name.to_owned(),
                json!(Money::from_rao(rao).to_decimal_string()),
            )
        })
        .collect()
}

impl CloseShort {
    fn max_tao_in(&self, cost: u64) -> Result<u64, IntentError> {
        self.validate()?;
        let max = (cost as f64 * (1.0 + self.rate_tolerance.get())).ceil();
        if max >= (1u128 << 64) as f64 {
            return Err(IntentError::validation(
                "close_short: buyback limit exceeds native u64 rao",
            ));
        }
        Ok(max as u64)
    }
}

impl Intent for CloseShort {
    fn summary(&self) -> String {
        format!(
            "close the short on netuid {} (fails if the buy-back costs >{:.2}% more)",
            self.netuid,
            self.rate_tolerance.get() * 100.0,
        )
    }

    fn validate(&self) -> Result<(), IntentError> {
        let tolerance = self.rate_tolerance.get();
        if !(0.0..1.0).contains(&tolerance) {
            return Err(IntentError::validation(format!(
                "rate_tolerance must be a fraction in [0, 1), got {} (0.05 = 5%).",
                pyfmt::float_repr(tolerance),
            )));
        }
        Ok(())
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        self.validate()?;
        let coldkey = cx.coldkey_address()?;
        let call = compose_pinned("Lending", "close_short", |approved| async move {
            let max = derived_u64(approved.as_ref(), "max_tao_in", || async {
                let quote = simulate_close_short(cx.view, self.netuid, coldkey)
                    .await
                    .map_err(intent_read_error)?;
                self.max_tao_in(quote.buyback_cost)
            })
            .await?;
            Ok(lending::close_short(self.netuid, max).compose(cx.runtime)?)
        })
        .await?;
        Ok(Built::new(call))
    }

    async fn preflight<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<IntentPreflight, IntentError> {
        let quote = simulate_close_short(cx.view, self.netuid, cx.dispatch_origin)
            .await
            .map_err(intent_read_error)?;
        let max = self.max_tao_in(quote.buyback_cost)?;
        let tao = |rao| DynBalance::from_rao(rao, NetUid::ROOT);
        let cost = tao(quote.buyback_cost);
        let interest = tao(quote.interest);
        let refund = tao(quote.refund);
        let max_in = tao(max);
        let mut preview = IntentPreflight {
            effects: self.effects(cx).await?,
            preview: quote_fields([
                ("interest_tao", quote.interest),
                ("buyback_cost_tao", quote.buyback_cost),
                ("max_tao_in", max),
                ("refund_tao", quote.refund),
            ]),
            ..Default::default()
        };
        quote_facts(
            &mut preview,
            vec![
                (
                    "what happens",
                    format!(
                        "the locked TAO buys back the alpha the short owes, about {cost}, and pays the interest; about {refund} returns to your free balance"
                    ),
                ),
                ("interest", format!("~{interest} (burned)")),
                ("buy-back costs", format!("~{cost}")),
                (
                    "most accepted",
                    format!(
                        "{max_in} ({:.2}% above the quote; set with --rate-tolerance)",
                        self.rate_tolerance.get() * 100.0
                    ),
                ),
                ("you get back", format!("~{refund}")),
            ],
        );
        Ok(preview)
    }
}

impl Intent for CloseLong {
    fn summary(&self) -> String {
        format!(
            "close the long on netuid {} and repay the borrowed TAO",
            self.netuid
        )
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        Ok(Built::new(
            lending::close_long(self.netuid).compose(cx.runtime)?,
        ))
    }

    async fn preflight<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<IntentPreflight, IntentError> {
        close_long_preview(cx, self.netuid, false, self.effects(cx).await?).await
    }

    fn spend(&self) -> Spend {
        Spend::Unbounded
    }
}

impl Intent for CloseBuyLong {
    fn summary(&self) -> String {
        format!("close the buying long on netuid {}", self.netuid)
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        Ok(Built::new(
            lending::close_buy_long(self.netuid).compose(cx.runtime)?,
        ))
    }

    async fn preflight<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<IntentPreflight, IntentError> {
        close_long_preview(cx, self.netuid, true, self.effects(cx).await?).await
    }
}

async fn close_long_preview<V: View + ?Sized>(
    cx: &PreflightCx<'_, V>,
    netuid: NetUid,
    buying: bool,
    effects: Vec<String>,
) -> Result<IntentPreflight, IntentError> {
    let snapshot = cx.view.pin().await?;
    let quote = simulate_close_long(&snapshot, netuid, cx.dispatch_origin, buying)
        .await
        .map_err(intent_read_error)?;
    let interest = DynBalance::from_rao(quote.interest_tao, NetUid::ROOT);
    let sold = snapshot.balance(quote.interest_alpha_sold, netuid).await;
    let repay = DynBalance::from_rao(quote.repay_tao, NetUid::ROOT);
    let returned = snapshot
        .balance(quote.collateral_returned_alpha, netuid)
        .await;
    let mut preview = IntentPreflight {
        effects,
        preview: quote_fields([
            ("interest_tao", quote.interest_tao),
            ("interest_alpha_sold", quote.interest_alpha_sold),
            ("repay_tao", quote.repay_tao),
            ("collateral_returned_alpha", quote.collateral_returned_alpha),
        ]),
        ..Default::default()
    };
    let facts = if let Some(repay_sold) = quote.repay_alpha_sold {
        preview.preview.insert(
            "repay_alpha_sold".into(),
            json!(Money::from_rao(repay_sold).to_decimal_string()),
        );
        let repay_sold = snapshot.balance(repay_sold, netuid).await;
        vec![
            (
                "what happens",
                format!(
                    "the chain sells locked alpha to repay the borrowed TAO and interest, and about {returned} goes back to your stake"
                ),
            ),
            (
                "the pool gets back",
                format!("{repay}, by a sale of ~{repay_sold} of locked alpha"),
            ),
            (
                "interest",
                format!("~{interest}, paid by a sale of ~{sold} of locked alpha"),
            ),
            ("back to stake", format!("~{returned}")),
        ]
    } else {
        let free = free_balance(&snapshot, cx.dispatch_origin).await?;
        if free.rao() < quote.repay_tao {
            let short = DynBalance::from_rao(quote.repay_tao - free.rao(), NetUid::ROOT);
            let free = DynBalance::from(free);
            preview.blocks.push(format!(
                "you need {short} more TAO: the close repays {repay} and the free balance is {free}"
            ));
        }
        vec![
            (
                "what happens",
                format!(
                    "you repay {repay} from your free balance, a sale of locked alpha pays the interest, and about {returned} goes back to your stake"
                ),
            ),
            ("you repay", repay.to_string()),
            (
                "interest",
                format!("~{interest}, paid by a sale of ~{sold} of collateral"),
            ),
            ("back to stake", format!("~{returned}")),
        ]
    };
    quote_facts(&mut preview, facts);
    Ok(preview)
}
