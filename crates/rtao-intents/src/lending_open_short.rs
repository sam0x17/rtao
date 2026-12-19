// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/lending.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.

use rtao_client::View;
use rtao_primitives::{AccountId, Amount, Balance, DynBalance, NetUid, Ratio, Tao};
use rtao_reads::reads::{
    lending::{OpenShortAmounts, market_sizing, simulate_open_short},
    m6_staking::stake,
};
use rtao_runtime::calls::lending;
use rtao_tx::{
    BuildCx, Built, Intent, IntentError, IntentPreflight, PreflightCx, Spend,
    multisig::free_balance,
    pinned::{PinnedInputs, compose_pinned, derived_u64},
};
use serde_json::json;
use smallvec::{SmallVec, smallvec};

use crate::{
    OpenShort, OpenShortWithRootStake,
    arguments::{alpha_amount, tao_amount},
    intent_read_error,
    lending_open::{Tolerance, rate_fact, term_facts},
    lending_trades::{quote_facts, quote_fields},
};

struct ShortTerms {
    netuid: NetUid,
    alpha: u64,
    collateral: Option<u64>,
    tolerance: Tolerance,
}

impl ShortTerms {
    fn new(
        netuid: NetUid,
        alpha: &Amount,
        collateral: Option<&Amount>,
        rate_tolerance: Ratio,
    ) -> Result<Self, IntentError> {
        Ok(Self {
            netuid,
            alpha: alpha_amount(alpha, netuid)?.0,
            collateral: collateral
                .map(|amount| tao_amount(amount).map(|amount| amount.rao()))
                .transpose()?,
            tolerance: Tolerance::new(rate_tolerance)?,
        })
    }

    async fn quote<V: View + ?Sized>(&self, view: &V) -> Result<OpenShortAmounts, IntentError> {
        simulate_open_short(view, self.netuid, self.alpha)
            .await
            .map_err(intent_read_error)
    }

    fn required_collateral(
        &self,
        quote: OpenShortAmounts,
        minimum: u64,
    ) -> Result<u64, IntentError> {
        let cover = self.tolerance.with_cushion(quote.cover);
        u64::try_from(cover.saturating_sub(u128::from(minimum))).map_err(|_| {
            IntentError::validation("the cushioned short collateral exceeds native u64 rao")
        })
    }

    fn fresh_amounts(&self, quote: OpenShortAmounts) -> Result<(u64, u64), IntentError> {
        let minimum = self.tolerance.minimum_output(quote.proceeds)?;
        let collateral = match self.collateral {
            Some(amount) => amount,
            None => self.required_collateral(quote, minimum)?,
        };
        Ok((collateral, minimum))
    }

    fn reviewed_amounts<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
        quote: OpenShortAmounts,
        root_hotkey: Option<AccountId>,
    ) -> Result<(u64, u64), IntentError> {
        let method = if root_hotkey.is_some() {
            "open_short_with_root_stake"
        } else {
            "open_short"
        };
        let pinned = PinnedInputs::decode(cx.call, cx.runtime)?;
        let mut matching = pinned.matching("Lending", method).filter_map(|args| {
            let collateral = args.get("collateral")?.as_u64()?;
            let minimum = args.get("min_tao_out")?.as_u64()?;
            let hotkey = args
                .get("hotkey")
                .and_then(|value| value.as_str())
                .and_then(|address| address.parse::<AccountId>().ok());
            (args.get("netuid")?.as_u64()? == u64::from(self.netuid.0)
                && args.get("q")?.as_u64()? == self.alpha
                && self.collateral.is_none_or(|amount| amount == collateral)
                && root_hotkey == hotkey)
                .then_some((collateral, minimum))
        });
        // Identical children may occur in a batch. Only use call evidence when
        // the matching children agree on the derived amounts.
        if let Some(amounts) = matching.next()
            && matching.all(|other| other == amounts)
        {
            return Ok(amounts);
        }
        self.fresh_amounts(quote)
    }

    async fn build<V: View + ?Sized>(
        &self,
        cx: &BuildCx<'_, V>,
        root_hotkey: Option<AccountId>,
    ) -> Result<Built, IntentError> {
        let method = if root_hotkey.is_some() {
            "open_short_with_root_stake"
        } else {
            "open_short"
        };
        let call = compose_pinned("Lending", method, |approved| async move {
            let (collateral, min_out) = if let Some(args) = approved.as_ref() {
                let missing = || async {
                    Err(IntentError::validation(
                        "the approved short is missing its derived input",
                    ))
                };
                let collateral = match self.collateral {
                    Some(amount) => amount,
                    None => derived_u64(Some(args), "collateral", missing).await?,
                };
                (
                    collateral,
                    derived_u64(Some(args), "min_tao_out", missing).await?,
                )
            } else {
                self.fresh_amounts(self.quote(cx.view).await?)?
            };
            let call = if let Some(hotkey) = root_hotkey {
                lending::open_short_with_root_stake(
                    self.netuid,
                    self.alpha,
                    collateral,
                    min_out,
                    hotkey,
                )
            } else {
                lending::open_short(self.netuid, self.alpha, collateral, min_out)
            };
            Ok(call.compose(cx.runtime)?)
        })
        .await?;
        Ok(Built::new(call))
    }
}

impl OpenShort {
    fn terms(&self) -> Result<ShortTerms, IntentError> {
        ShortTerms::new(
            self.netuid,
            &self.alpha,
            self.collateral.as_ref(),
            self.rate_tolerance,
        )
    }
}

impl Intent for OpenShort {
    fn summary(&self) -> String {
        let alpha = alpha_amount(&self.alpha, self.netuid)
            .map(|amount| DynBalance::from_rao(amount.0, self.netuid).to_string())
            .unwrap_or_else(|_| "alpha".into());
        format!(
            "short {alpha} on netuid {} (fails if the sale pays >{:.2}% less)",
            self.netuid,
            self.rate_tolerance.get() * 100.0
        )
    }

    fn validate(&self) -> Result<(), IntentError> {
        self.terms().map(|_| ())
    }

    fn spend(&self) -> Spend {
        self.collateral
            .as_ref()
            .and_then(|amount| tao_amount(amount).ok())
            .map_or(Spend::Unbounded, Spend::Bounded)
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        self.terms()?.build(cx, None).await
    }

    async fn preflight<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<IntentPreflight, IntentError> {
        let t = self.terms()?;
        let snapshot = cx.view.pin().await?;
        let quote = t.quote(&snapshot).await?;
        let (locked, minimum) = t.reviewed_amounts(cx, quote, None)?;
        let free = free_balance(&snapshot, cx.dispatch_origin).await?.rao();
        let market = market_sizing(&snapshot, t.netuid)
            .await
            .map_err(intent_read_error)?;
        let tao = |amount| DynBalance::from_rao(amount, NetUid::ROOT);
        let collateral = tao(locked);
        let proceeds = tao(quote.proceeds);
        let cover = tao(quote.cover);
        let least = tao(quote.min_collateral);
        let min_out = tao(minimum);
        let alpha = snapshot.balance(t.alpha, t.netuid).await;
        let mut preview = IntentPreflight {
            effects: self.effects(cx).await?,
            preview: quote_fields([
                ("proceeds_tao", quote.proceeds),
                ("min_tao_out", minimum),
                ("cover_tao", quote.cover),
                ("min_collateral_tao", quote.min_collateral),
                ("collateral_tao", locked),
            ]),
            ..Default::default()
        };
        if locked < quote.min_collateral {
            preview.blocks.push(format!(
                "the collateral {collateral} is below the {least} the cover needs now"
            ));
        }
        if free < locked {
            let free = tao(free);
            preview.blocks.push(format!(
                "the free balance {free} cannot pay the {collateral} of collateral this short locks"
            ));
        }

        let (lock_label, cushion) = if t.collateral.is_some() {
            (
                format!("{collateral} of collateral, the amount you set"),
                "none: you set the collateral".into(),
            )
        } else {
            (
                format!("{collateral} of collateral, with the cushion"),
                format!("a move of the pool of up to {}", t.tolerance.percent()),
            )
        };
        let mut facts = vec![
            (
                "what happens",
                format!(
                    "the chain sells {alpha} into the pool for about {proceeds}. Your {collateral} of free TAO and the sale's TAO stay locked until the short closes."
                ),
            ),
            ("you sell", alpha.to_string()),
            ("you lock", lock_label),
            (
                "least collateral",
                format!("{least} on the pool now (cover {cover})"),
            ),
            ("the cushion covers", cushion),
            ("sale pays", format!("~{proceeds}")),
            ("least accepted", min_out.to_string()),
        ];
        facts.extend(rate_fact(
            market.map(|market| market.short_base_rate_bps),
            "taken from the collateral",
        ));
        facts.extend(term_facts(&snapshot, true).await);
        quote_facts(&mut preview, facts);
        Ok(preview)
    }
}

impl OpenShortWithRootStake {
    fn terms(&self) -> Result<ShortTerms, IntentError> {
        ShortTerms::new(
            self.netuid,
            &self.alpha,
            self.collateral.as_ref(),
            self.rate_tolerance,
        )
    }
}

impl Intent for OpenShortWithRootStake {
    fn summary(&self) -> String {
        let alpha = alpha_amount(&self.alpha, self.netuid)
            .map(|amount| DynBalance::from_rao(amount.0, self.netuid).to_string())
            .unwrap_or_else(|_| "alpha".into());
        let hotkey = self.hotkey_ss58.to_string();
        let short_hotkey: String = hotkey.chars().take(8).collect();
        format!(
            "short {alpha} on netuid {} (root hotkey {short_hotkey}…)",
            self.netuid
        )
    }

    fn validate(&self) -> Result<(), IntentError> {
        self.terms().map(|_| ())
    }

    fn spend(&self) -> Spend {
        Spend::Unbounded
    }

    fn touches_netuids(&self) -> SmallVec<[NetUid; 2]> {
        let mut touched = smallvec![NetUid::ROOT];
        if self.netuid != NetUid::ROOT {
            touched.push(self.netuid);
        }
        touched
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        self.terms()?
            .build(cx, Some(self.hotkey_ss58.account()))
            .await
    }

    async fn preflight<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<IntentPreflight, IntentError> {
        let t = self.terms()?;
        let snapshot = cx.view.pin().await?;
        let quote = t.quote(&snapshot).await?;
        let (locked, _) = t.reviewed_amounts(cx, quote, Some(self.hotkey_ss58.account()))?;
        let available = stake(
            &snapshot,
            cx.dispatch_origin,
            self.hotkey_ss58.account(),
            NetUid::ROOT,
        )
        .await
        .map_err(intent_read_error)?;
        if available.rao < locked {
            let collateral = DynBalance::from(Balance::<Tao>::from_rao(locked));
            return Err(IntentError::validation(format!(
                "Not enough free root stake on this hotkey for the short collateral (need {collateral}, have {available})."
            )));
        }
        let mut fields = quote_fields([
            ("proceeds_tao", quote.proceeds),
            ("cover_tao", quote.cover),
            ("collateral_tao", locked),
        ]);
        fields.insert("hotkey".into(), json!(self.hotkey_ss58));
        Ok(IntentPreflight {
            effects: self.effects(cx).await?,
            preview: fields,
            ..Default::default()
        })
    }
}
