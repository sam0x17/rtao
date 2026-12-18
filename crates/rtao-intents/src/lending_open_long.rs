// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/lending.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.

use rtao_client::{ClientError, Snapshot, View};
use rtao_primitives::{Amount, DynBalance, NetUid, Ratio, Ss58Address, UnitError};
use rtao_reads::{
    ReadError,
    reads::{
        lending::{MarketSizing, OpenLongAmounts, market_sizing, simulate_open_long},
        m6_staking::stake,
    },
};
use rtao_runtime::{CallBytes, RuntimeHandle, calls::lending};
use rtao_tx::{
    BuildCx, Built, Intent, IntentError, IntentPreflight, PreflightCx, Spend,
    pinned::{PinnedInputs, compose_pinned, derived_u64},
};

use crate::{
    OpenBuyLong, OpenLong,
    arguments::{alpha_amount, tao_amount},
    intent_read_error,
    lending_open::{Tolerance, rate_fact, term_facts},
    lending_trades::{quote_facts, quote_fields},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Borrow,
    Buy,
}

impl Kind {
    fn method(self) -> &'static str {
        match self {
            Self::Borrow => "open_long",
            Self::Buy => "open_buy_long",
        }
    }
}

struct Loan<'a> {
    kind: Kind,
    netuid: NetUid,
    hotkey: &'a Ss58Address,
    tao: Option<&'a Amount>,
    alpha: Option<&'a Amount>,
    collateral: Option<&'a Amount>,
    tolerance: Ratio,
}

#[derive(Clone, Copy)]
enum Size {
    Tao {
        amount: u64,
        collateral: Option<u64>,
    },
    Alpha(u64),
}

struct Resolved {
    tao: u64,
    collateral: u64,
    least: Option<u64>,
}

fn lending_error(error: ReadError) -> IntentError {
    if matches!(
        &error,
        ReadError::Client(ClientError::RuntimeApiUnavailable { .. })
    ) {
        return IntentError::chain(
            "this network's runtime has no lending pallet; shorts and longs are not available here",
            None,
        );
    }
    intent_read_error(error)
}

fn size_error(error: &IntentError) -> bool {
    matches!(error, IntentError::Chain(error) if matches!(error.name.as_deref(), Some(
        "BelowMinNotional" | "LongInterestCapExceeded" | "InvalidAmount"
    )))
}

impl Loan<'_> {
    fn inputs(&self) -> Result<(Size, Tolerance), IntentError> {
        let size = match (self.tao, self.alpha, self.collateral) {
            (None, Some(_), Some(_)) => {
                return Err(IntentError::validation(
                    "pass --alpha or --collateral, not both: --alpha already names the alpha to lock",
                ));
            }
            (Some(tao), None, collateral) => Size::Tao {
                amount: tao_amount(tao)?.rao(),
                collateral: collateral
                    .map(|value| alpha_amount(value, self.netuid).map(|value| value.0))
                    .transpose()?,
            },
            (None, Some(alpha), None) => Size::Alpha(alpha_amount(alpha, self.netuid)?.0),
            _ => return Err(IntentError::validation("pass --tao or --alpha, not both")),
        };
        let tolerance = Tolerance::new(self.tolerance)?;
        Ok((size, tolerance))
    }

    fn summary(&self, resolved: Option<&Resolved>) -> String {
        let borrowed = resolved.map(|loan| loan.tao).or_else(|| {
            self.tao
                .and_then(|value| tao_amount(value).ok().map(|balance| balance.rao()))
        });
        let collateral = resolved.map(|loan| loan.collateral).or_else(|| {
            self.alpha.and_then(|value| {
                alpha_amount(value, self.netuid)
                    .ok()
                    .map(|balance| balance.0)
            })
        });
        let borrowed = borrowed.map_or_else(|| "None".into(), |rao| tao_balance(rao).to_string());
        let against = collateral.map_or_else(
            || format!("the stake the cover needs on {}", self.hotkey),
            |rao| {
                format!(
                    "{} of stake on {}",
                    DynBalance::from_rao(rao, self.netuid),
                    self.hotkey
                )
            },
        );
        match self.kind {
            Kind::Borrow => format!(
                "borrow {borrowed} on netuid {} against {against}",
                self.netuid
            ),
            Kind::Buy => format!(
                "buy alpha on netuid {} with {borrowed} of borrowed TAO, against {against} (fails if the buy returns >{:.2}% less)",
                self.netuid,
                self.tolerance.get() * 100.0,
            ),
        }
    }

    async fn market(&self, snapshot: &Snapshot) -> Result<Option<MarketSizing>, IntentError> {
        market_sizing(snapshot, self.netuid)
            .await
            .map_err(lending_error)
    }

    async fn quote(
        &self,
        snapshot: &Snapshot,
        tao: u64,
        collateral: u64,
    ) -> Result<OpenLongAmounts, IntentError> {
        simulate_open_long(
            snapshot,
            self.netuid,
            tao,
            collateral,
            self.kind == Kind::Buy,
        )
        .await
        .map_err(lending_error)
    }

    async fn covers(
        &self,
        snapshot: &Snapshot,
        tao: u64,
        collateral: u64,
    ) -> Result<bool, IntentError> {
        match self.quote(snapshot, tao, collateral).await {
            Ok(quote) => Ok(quote.covered(collateral)),
            Err(error) if size_error(&error) => Ok(false),
            Err(error) => Err(error),
        }
    }

    async fn most_borrowable(
        &self,
        snapshot: &Snapshot,
        collateral: u64,
    ) -> Result<u64, IntentError> {
        let mut high = self
            .market(snapshot)
            .await?
            .ok_or_else(|| {
                IntentError::validation(format!("netuid {} does not exist", self.netuid))
            })?
            .long_cap_room;
        if collateral == 0 {
            return Ok(0);
        }
        let mut low = 1u64;
        let mut best = 0;
        while low <= high {
            let mid = low.midpoint(high);
            let fits = match self.quote(snapshot, mid, collateral).await {
                Ok(quote) => quote.covered(collateral),
                Err(IntentError::Chain(error))
                    if error.name.as_deref() == Some("BelowMinNotional") =>
                {
                    // Raising the borrow may clear a minimum size refusal.
                    if mid == high {
                        break;
                    }
                    low = mid + 1;
                    continue;
                }
                Err(error) if size_error(&error) => false,
                Err(error) => return Err(error),
            };
            if fits {
                best = mid;
                if mid == high {
                    break;
                }
                low = mid + 1;
            } else {
                high = mid - 1;
            }
        }
        Ok(best)
    }

    async fn least_collateral(
        &self,
        snapshot: &Snapshot,
        tao: u64,
    ) -> Result<Option<u64>, IntentError> {
        let initial = self.quote(snapshot, tao, 0).await?;
        if initial.required_alpha == 0 {
            return Ok(Some(0));
        }
        if initial.required_alpha == u64::MAX {
            return Ok(None);
        }
        let mut high = initial.required_alpha;
        for _ in 0..16 {
            let probe = self.quote(snapshot, tao, high).await?;
            if probe.covered(high) {
                let mut low = 0u64;
                while low < high {
                    let mid = low.midpoint(high);
                    if self.covers(snapshot, tao, mid).await? {
                        high = mid;
                    } else {
                        low = mid + 1;
                    }
                }
                return Ok(Some(low));
            }
            if probe.required_alpha == u64::MAX {
                return Ok(None);
            }
            high = high.saturating_add(1).max(probe.required_alpha);
        }
        Ok(None)
    }

    async fn resolve(
        &self,
        snapshot: &Snapshot,
        size: Size,
        tolerance: Tolerance,
    ) -> Result<Resolved, IntentError> {
        match size {
            Size::Tao { amount, collateral } => {
                let least = self
                    .least_collateral(snapshot, amount)
                    .await?
                    .ok_or_else(|| {
                        IntentError::validation(format!(
                            "no collateral covers a loan of {} on netuid {}",
                            tao_balance(amount),
                            self.netuid,
                        ))
                    })?;
                let collateral = match collateral {
                    Some(collateral) => collateral,
                    None => u64::try_from(tolerance.with_cushion(least))
                        .map_err(|_| UnitError::Overflow)?,
                };
                Ok(Resolved {
                    tao: amount,
                    collateral,
                    least: Some(least),
                })
            }
            Size::Alpha(collateral) => {
                let usable = tolerance.without_cushion(collateral);
                let tao = self.most_borrowable(snapshot, usable).await?;
                if tao == 0 {
                    let collateral = snapshot.balance(collateral, self.netuid).await;
                    return Err(IntentError::validation(format!(
                        "{collateral} on netuid {} cannot borrow: the cover or the lift cap leaves no loan",
                        self.netuid,
                    )));
                }
                Ok(Resolved {
                    tao,
                    collateral,
                    least: None,
                })
            }
        }
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        let (size, tolerance) = self.inputs()?;
        let snapshot = cx.view.pin().await?;
        let hotkey = self.hotkey.account();
        let call = compose_pinned("Lending", self.kind.method(), |approved| async move {
            let (tao, collateral) = match approved.as_ref() {
                Some(args) => {
                    let missing = || async {
                        Err(IntentError::validation(
                            "the approved loan is missing its derived input",
                        ))
                    };
                    match size {
                        Size::Tao { amount, collateral } => {
                            let collateral = match collateral {
                                Some(collateral) => collateral,
                                None => {
                                    derived_u64(Some(args), "collateral_alpha", missing).await?
                                }
                            };
                            (amount, collateral)
                        }
                        Size::Alpha(collateral) => (
                            derived_u64(Some(args), "lifted_tao", missing).await?,
                            collateral,
                        ),
                    }
                }
                None => {
                    let loan = self.resolve(&snapshot, size, tolerance).await?;
                    (loan.tao, loan.collateral)
                }
            };
            let call = match self.kind {
                Kind::Borrow => lending::open_long(self.netuid, tao, collateral, hotkey),
                Kind::Buy => {
                    let minimum = derived_u64(approved.as_ref(), "min_alpha_out", || async {
                        let quote = self.quote(&snapshot, tao, collateral).await?;
                        let bought = quote.bought_alpha.ok_or_else(|| {
                            IntentError::validation("buying long quote omitted alpha bought")
                        })?;
                        tolerance.minimum_output(bought)
                    })
                    .await?;
                    lending::open_buy_long(self.netuid, tao, collateral, hotkey, minimum)
                }
            };
            Ok(call.compose(cx.runtime)?)
        })
        .await?;
        Ok(Built::new(call))
    }

    async fn preflight<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<IntentPreflight, IntentError> {
        let (size, tolerance) = self.inputs()?;
        let snapshot = cx.view.pin().await?;
        let (loan, minimum) = match self.reviewed_amounts(cx.call, cx.runtime, size)? {
            Some((tao, collateral, minimum)) => {
                let least = if matches!(size, Size::Tao { .. }) {
                    self.least_collateral(&snapshot, tao).await?
                } else {
                    None
                };
                (
                    Resolved {
                        tao,
                        collateral,
                        least,
                    },
                    minimum,
                )
            }
            None => (self.resolve(&snapshot, size, tolerance).await?, None),
        };
        let quote = self.quote(&snapshot, loan.tao, loan.collateral).await?;
        let market = self.market(&snapshot).await?;
        let stake = stake(
            &snapshot,
            cx.dispatch_origin,
            self.hotkey.account(),
            self.netuid,
        )
        .await
        .map_err(intent_read_error)?;
        let collateral = snapshot.balance(loan.collateral, self.netuid).await;
        let borrowed = tao_balance(loan.tao);
        let lifted = snapshot.balance(quote.lifted_alpha, self.netuid).await;
        let mut preview = IntentPreflight {
            effects: vec![self.summary(Some(&loan))],
            preview: quote_fields([
                ("borrowed_tao", loan.tao),
                ("collateral_alpha", loan.collateral),
                ("lifted_alpha", quote.lifted_alpha),
            ]),
            ..Default::default()
        };
        if stake.rao < loan.collateral {
            preview.blocks.push(format!(
                "the stake on {} on netuid {} is {stake}; it cannot lock {collateral}",
                self.hotkey, self.netuid,
            ));
        }
        if !quote.covered(loan.collateral) {
            preview.blocks.push(format!(
                "the collateral {collateral} does not meet the cover of this loan now",
            ));
        }
        let mut facts = Vec::new();
        let hotkey = self.hotkey.as_str();
        if let Some(bought) = quote.bought_alpha {
            let minimum = match minimum {
                Some(minimum) => minimum,
                None => tolerance.minimum_output(bought)?,
            };
            preview.preview.extend(quote_fields([
                ("bought_alpha", bought),
                ("min_alpha_out", minimum),
            ]));
            let bought = snapshot.balance(bought, self.netuid).await;
            let minimum = snapshot.balance(minimum, self.netuid).await;
            facts.push(("what happens", format!(
                "the pool lends {borrowed}, which buys about {bought}. That alpha and {collateral} of your stake on {hotkey} stay locked until the long closes. The long gains alpha if the alpha price rises",
            )));
            facts.extend(
                self.size_facts(&snapshot, &loan, &borrowed, &collateral, tolerance)
                    .await,
            );
            facts.push(("from the stake on", hotkey.to_owned()));
            facts.push(("the TAO buys", format!("~{bought}, locked with your alpha")));
            facts.push(("least accepted", minimum.to_string()));
        } else {
            facts.push(("what happens", format!(
                "{collateral} of your stake on {hotkey} is locked and you receive {borrowed} in your free balance now. To unlock the alpha, close the borrow: you repay the TAO and the interest is paid from the locked alpha",
            )));
            facts.extend(
                self.size_facts(&snapshot, &loan, &borrowed, &collateral, tolerance)
                    .await,
            );
            facts.push(("from the stake on", hotkey.to_owned()));
        }
        facts.push(("leaves the pool", format!("~{lifted} with the TAO")));
        let paid_from = match self.kind {
            Kind::Borrow => "paid by sales of the collateral",
            Kind::Buy => "paid by sales of the locked alpha",
        };
        facts.extend(rate_fact(
            market.map(|market| market.long_base_rate_bps),
            paid_from,
        ));
        facts.extend(term_facts(&snapshot, false).await);
        quote_facts(&mut preview, facts);
        Ok(preview)
    }

    fn reviewed_amounts(
        &self,
        call: &CallBytes,
        runtime: &RuntimeHandle,
        size: Size,
    ) -> Result<Option<(u64, u64, Option<u64>)>, IntentError> {
        let approved = PinnedInputs::decode(call, runtime)?;
        let hotkey = self.hotkey.account();
        let ss58 = hotkey.to_ss58(runtime.core().ss58_format);
        let hex = format!("0x{}", hex::encode(hotkey.0));
        let mut amounts = approved
            .matching("Lending", self.kind.method())
            .filter_map(|args| {
                let encoded = args.get("hotkey")?.as_str()?;
                if (encoded != ss58 && encoded != hex)
                    || args.get("netuid")?.as_u64()? != u64::from(self.netuid.0)
                {
                    return None;
                }
                let tao = args.get("lifted_tao")?.as_u64()?;
                let collateral = args.get("collateral_alpha")?.as_u64()?;
                let matches_size = match size {
                    Size::Tao {
                        amount,
                        collateral: specified,
                    } => tao == amount && specified.is_none_or(|specified| specified == collateral),
                    Size::Alpha(amount) => collateral == amount,
                };
                if !matches_size {
                    return None;
                }
                let minimum = if self.kind == Kind::Buy {
                    Some(args.get("min_alpha_out")?.as_u64()?)
                } else {
                    None
                };
                Some((tao, collateral, minimum))
            });
        // Indistinguishable batch children share a wrapped call. Only use the
        // decoded amounts if the matching children agree.
        let reviewed = amounts
            .next()
            .filter(|first| amounts.all(|other| other == *first));
        Ok(reviewed)
    }

    async fn size_facts(
        &self,
        snapshot: &Snapshot,
        loan: &Resolved,
        borrowed: &DynBalance,
        collateral: &DynBalance,
        tolerance: Tolerance,
    ) -> Vec<(&'static str, String)> {
        let (verb, most) = match self.kind {
            Kind::Borrow => ("you borrow", "most you can borrow"),
            Kind::Buy => ("the pool lends", "most the pool lends"),
        };
        let cushion = format!("a rise of the cover of up to {}", tolerance.percent());
        if self.tao.is_none() {
            return vec![
                ("you lock", collateral.to_string()),
                (most, borrowed.to_string()),
                ("the cushion covers", cushion),
            ];
        }
        let least = match loan.least {
            Some(least) => format!(
                "{} on the pool now",
                snapshot.balance(least, self.netuid).await
            ),
            None => "no collateral covers the quoted loan".into(),
        };
        let (lock, protection) = if self.collateral.is_some() {
            (
                format!("{collateral}, the amount you set"),
                "none: you set the collateral".into(),
            )
        } else {
            (format!("{collateral}, with the cushion"), cushion)
        };
        vec![
            (verb, borrowed.to_string()),
            ("you lock", lock),
            ("least collateral", least),
            ("the cushion covers", protection),
        ]
    }
}

fn tao_balance(rao: u64) -> DynBalance {
    DynBalance::from_rao(rao, NetUid::ROOT)
}

impl OpenLong {
    fn loan(&self) -> Loan<'_> {
        Loan {
            kind: Kind::Borrow,
            netuid: self.netuid,
            hotkey: &self.hotkey_ss58,
            tao: self.tao.as_ref(),
            alpha: self.alpha.as_ref(),
            collateral: self.collateral.as_ref(),
            tolerance: self.rate_tolerance,
        }
    }
}

impl Intent for OpenLong {
    fn summary(&self) -> String {
        self.loan().summary(None)
    }

    fn validate(&self) -> Result<(), IntentError> {
        self.loan().inputs().map(|_| ())
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        self.loan().build(cx).await
    }

    async fn preflight<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<IntentPreflight, IntentError> {
        self.loan().preflight(cx).await
    }

    fn spend(&self) -> Spend {
        Spend::Unbounded
    }
}

impl OpenBuyLong {
    fn loan(&self) -> Loan<'_> {
        Loan {
            kind: Kind::Buy,
            netuid: self.netuid,
            hotkey: &self.hotkey_ss58,
            tao: self.tao.as_ref(),
            alpha: self.alpha.as_ref(),
            collateral: self.collateral.as_ref(),
            tolerance: self.rate_tolerance,
        }
    }
}

impl Intent for OpenBuyLong {
    fn summary(&self) -> String {
        self.loan().summary(None)
    }

    fn validate(&self) -> Result<(), IntentError> {
        self.loan().inputs().map(|_| ())
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        self.loan().build(cx).await
    }

    async fn preflight<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<IntentPreflight, IntentError> {
        self.loan().preflight(cx).await
    }

    fn spend(&self) -> Spend {
        Spend::Unbounded
    }
}
