// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/lending_admin.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.

use rtao_catalog::py::RAO_PER_TAO;
use rtao_client::{ClientError, View, ViewExt};
use rtao_core::{DynValue, codec::Value as ScaleValue};
use rtao_primitives::{Amount, DynBalance, NetUid, UnitError, pyfmt};
use rtao_runtime::{Call, RuntimeApiDescriptor, calls::lending, runtime_apis::lending_runtime_api};
use rtao_tx::{
    BuildCx, Built, FactsTitle, Intent, IntentError, IntentInterface, IntentPreflight, PreflightCx,
};
use serde_json::{Map, Value, json};

use crate::lending_admin::{
    SetBuyLongingEnabled, SetLendingParams, SetLongParams, SetLongYieldPerRootProportion,
    SetLongingEnabled, SetShortFunding, SetShortParams, SetShortYieldPerRootProportion,
    SetShortingEnabled,
};

fn opening_summary(enabled: bool, side: &str) -> String {
    let action = if enabled { "allow" } else { "stop" };
    format!("{action} the opening of {side}")
}

impl Intent for SetShortingEnabled {
    fn summary(&self) -> String {
        opening_summary(self.enabled, "shorts")
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        Ok(Built::new(
            lending::set_is_shorting_enabled(self.enabled).compose(cx.runtime)?,
        ))
    }
}

impl Intent for SetLongingEnabled {
    fn summary(&self) -> String {
        opening_summary(self.enabled, "longs")
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        Ok(Built::new(
            lending::set_is_longing_enabled(self.enabled).compose(cx.runtime)?,
        ))
    }
}

impl Intent for SetBuyLongingEnabled {
    fn summary(&self) -> String {
        opening_summary(self.enabled, "buying longs")
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        Ok(Built::new(
            lending::set_is_buy_longing_enabled(self.enabled).compose(cx.runtime)?,
        ))
    }
}

impl SetShortFunding {
    fn funding_kind(&self) -> Result<&'static str, IntentError> {
        let kind = self.kind.trim().to_ascii_lowercase();
        match kind.as_str() {
            "lift" => Ok("Lift"),
            "mint" => Ok("Mint"),
            _ => Err(IntentError::validation(format!(
                "set_short_funding: kind must be one of lift, mint, got {}",
                pyfmt::string_repr(&kind)
            ))),
        }
    }
}

impl Intent for SetShortFunding {
    fn summary(&self) -> String {
        match self.funding_kind() {
            Ok("Lift") => "fund new shorts by lifting from the pool",
            Ok(_) => "fund new shorts by minting",
            Err(_) => "set the funding of new shorts",
        }
        .into()
    }

    fn validate(&self) -> Result<(), IntentError> {
        self.funding_kind().map(|_| ())
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        let kind = DynValue::new(ScaleValue::str(self.funding_kind()?));
        Ok(Built::new(
            lending::set_short_funding(kind).compose(cx.runtime)?,
        ))
    }
}

fn validate_multiplier(op: &str, multiplier: u32) -> Result<(), IntentError> {
    if multiplier <= 1_000 {
        return Ok(());
    }
    Err(IntentError::validation(format!(
        "{op}: multiplier must be from 0 to 1,000, got {multiplier}"
    )))
}

impl Intent for SetShortYieldPerRootProportion {
    fn summary(&self) -> String {
        format!(
            "set short yield-per-root-proportion multiplier to {}",
            self.multiplier
        )
    }

    fn validate(&self) -> Result<(), IntentError> {
        validate_multiplier(Self::SPEC.name, self.multiplier)
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        self.validate()?;
        Ok(Built::new(
            lending::set_short_yield_per_root_proportion(self.multiplier).compose(cx.runtime)?,
        ))
    }
}

impl Intent for SetLongYieldPerRootProportion {
    fn summary(&self) -> String {
        format!(
            "set long yield-per-root-proportion multiplier to {}",
            self.multiplier
        )
    }

    fn validate(&self) -> Result<(), IntentError> {
        validate_multiplier(Self::SPEC.name, self.multiplier)
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        self.validate()?;
        Ok(Built::new(
            lending::set_long_yield_per_root_proportion(self.multiplier).compose(cx.runtime)?,
        ))
    }
}

struct Parameter {
    name: &'static str,
    low: u64,
    high: u64,
    value: Option<u64>,
}

impl Parameter {
    const fn new(name: &'static str, low: u64, high: u64, value: Option<u64>) -> Self {
        Self {
            name,
            low,
            high,
            value,
        }
    }

    fn text(&self, value: u64) -> String {
        if self.name == "min_notional" {
            DynBalance::from_rao(value, NetUid::ROOT).to_string()
        } else {
            pyfmt::fmt_grouped(u128::from(value))
        }
    }

    fn check(&self, value: u64) -> Result<(), IntentError> {
        if (self.low..=self.high).contains(&value) {
            return Ok(());
        }
        Err(IntentError::validation(format!(
            "{} must be from {} to {}, got {}",
            self.name,
            self.text(self.low),
            self.text(self.high),
            self.text(value)
        )))
    }
}

// The executor rebuilds a saved parameter approval and compares its complete
// call. A change to any omitted live value requires a new review.
struct Group {
    name: &'static str,
    source: &'static RuntimeApiDescriptor<(), DynValue>,
    fields: Vec<Parameter>,
    call: fn(DynValue) -> Call,
}

struct Values {
    current: u64,
    desired: u64,
}

impl Group {
    fn validate(&self, op: &str) -> Result<(), IntentError> {
        if !self.fields.iter().any(|field| field.value.is_some()) {
            return Err(IntentError::validation(format!(
                "{op}: pass at least one parameter to change; the others keep their value"
            )));
        }
        for field in &self.fields {
            if let Some(value) = field.value {
                field.check(value)?;
            }
        }
        Ok(())
    }

    fn summary(&self) -> String {
        let changes = self
            .fields
            .iter()
            .filter(|field| field.name != "min_notional")
            .chain(
                self.fields
                    .iter()
                    .filter(|field| field.name == "min_notional"),
            )
            .filter_map(|field| {
                field
                    .value
                    .map(|value| format!("{} to {}", field.name, field.text(value)))
            })
            .collect::<Vec<_>>()
            .join(", ");
        format!("set the {} parameters: {changes}", self.name)
    }

    async fn values<V: View + ?Sized>(&self, view: &V) -> Result<Vec<Values>, IntentError> {
        let state = view.call(self.source, ()).await?.to_json();
        let current = &state[self.name];
        let mut apr = None;
        let mut cap = None;
        let mut merged = Vec::with_capacity(self.fields.len());
        for field in &self.fields {
            let in_force =
                current[field.name]
                    .as_u64()
                    .ok_or_else(|| ClientError::SurfaceChanged {
                        descriptor: "LendingRuntimeApi",
                        detail: format!(
                            "{}.{} is missing or is not an unsigned integer",
                            self.name, field.name
                        ),
                    })?;
            let desired = field.value.unwrap_or(in_force);
            field.check(desired)?;
            match field.name {
                "apr_bps" => apr = Some(desired),
                "rate_cap_bps" => cap = Some(desired),
                _ => {}
            }
            merged.push(Values {
                current: in_force,
                desired,
            });
        }
        if let (Some(apr), Some(cap)) = (apr, cap)
            && cap < apr
        {
            return Err(IntentError::validation(format!(
                "rate_cap_bps ({}) must be at least apr_bps ({})",
                pyfmt::fmt_grouped(u128::from(cap)),
                pyfmt::fmt_grouped(u128::from(apr))
            )));
        }
        Ok(merged)
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        self.validate(cx.spec.name)?;
        let values = self.values(cx.view).await?;
        let fields = self
            .fields
            .iter()
            .zip(values)
            .map(|(field, values)| {
                (
                    field.name.into(),
                    ScaleValue::Uint(u128::from(values.desired)),
                )
            })
            .collect();
        let call = (self.call)(DynValue::new(ScaleValue::record(fields)));
        Ok(Built::new(call.compose(cx.runtime)?))
    }

    fn rate_warnings(&self, values: &[Values]) -> Vec<String> {
        if self.name != "lending" {
            return vec![];
        }
        let raised = self
            .fields
            .iter()
            .zip(values)
            .filter_map(|(field, value)| {
                (matches!(field.name, "apr_bps" | "rate_cap_bps") && value.current < value.desired)
                    .then_some(field.name)
            })
            .collect::<Vec<_>>();
        if raised.is_empty() {
            return vec![];
        }
        vec![format!(
            "this change raises {}: it is live at once, and open positions pay the higher rate from the next block",
            raised.join(", ")
        )]
    }

    async fn preflight<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<IntentPreflight, IntentError> {
        self.validate(cx.spec.name)?;
        let mut effects = vec![self.summary()];
        let mut facts = Vec::with_capacity(self.fields.len());
        let mut live = Map::new();
        let mut desired = Map::new();
        let values = self.values(cx.view).await?;
        let warnings = self.rate_warnings(&values);
        for (field, value) in self.fields.iter().zip(values) {
            let prior = field.text(value.current);
            let text = if value.current == value.desired {
                format!("{prior} (not changed)")
            } else {
                format!("{prior} → {}", field.text(value.desired))
            };
            effects.push(format!("{}: {text}", field.name));
            facts.push((field.name.into(), text));
            live.insert(field.name.into(), json!(value.current));
            desired.insert(field.name.into(), json!(value.desired));
        }
        Ok(IntentPreflight {
            effects,
            warnings,
            facts,
            facts_title: FactsTitle::Custom("Parameters".into()),
            preview: Map::from_iter([
                ("in_force".into(), Value::Object(live)),
                ("new".into(), Value::Object(desired)),
            ]),
            ..Default::default()
        })
    }
}

const U32_LIMIT: u64 = u32::MAX as u64;

impl SetShortParams {
    fn parameters(&self) -> Group {
        Group {
            name: "short",
            source: &lending_runtime_api::PARAMS,
            call: lending::set_short_params,
            fields: vec![
                Parameter::new("cover_bps", 10_000, 100_000, self.cover_bps),
                Parameter::new(
                    "max_short_share_bps",
                    1,
                    U32_LIMIT,
                    self.max_short_share_bps,
                ),
                Parameter::new(
                    "max_short_duration_blocks",
                    7_200,
                    U32_LIMIT,
                    self.max_short_duration_blocks,
                ),
            ],
        }
    }
}

impl SetLongParams {
    fn parameters(&self) -> Group {
        Group {
            name: "long",
            source: &lending_runtime_api::LONG_PARAMS,
            call: lending::set_long_params,
            fields: vec![
                Parameter::new("dump_cover_bps", 0, 100_000, self.dump_cover_bps),
                Parameter::new("max_long_share_bps", 1, 90_000, self.max_long_share_bps),
                Parameter::new(
                    "max_long_duration_blocks",
                    7_200,
                    U32_LIMIT,
                    self.max_long_duration_blocks,
                ),
                Parameter::new("apr_bps", 1, 10_000, self.apr_bps),
                Parameter::new("rate_cap_bps", 1, 10_000_000, self.rate_cap_bps),
            ],
        }
    }
}

impl SetLendingParams {
    fn parameters(&self) -> Result<Group, IntentError> {
        let minimum = self
            .min_notional_tao
            .as_ref()
            .map(|amount| match amount {
                Amount::Exact(value) => Ok(value.resolve(NetUid::ROOT)?.tao()?.rao()),
                Amount::All => Err(UnitError::AllNotAllowed),
            })
            .transpose()?;
        Ok(Group {
            name: "lending",
            source: &lending_runtime_api::PARAMS,
            call: lending::set_lending_params,
            fields: vec![
                Parameter::new(
                    "min_notional",
                    RAO_PER_TAO / 10,
                    10_000 * RAO_PER_TAO,
                    minimum,
                ),
                Parameter::new("apr_bps", 1, 10_000, self.apr_bps),
                Parameter::new("yield_margin_bps", 0, 10_000, self.yield_margin_bps),
                Parameter::new("rate_cap_bps", 1, 10_000_000, self.rate_cap_bps),
                Parameter::new(
                    "charge_interval_blocks",
                    1,
                    7_200,
                    self.charge_interval_blocks,
                ),
            ],
        })
    }
}

impl Intent for SetShortParams {
    fn summary(&self) -> String {
        self.parameters().summary()
    }

    fn validate(&self) -> Result<(), IntentError> {
        self.parameters().validate(Self::SPEC.name)
    }

    fn requires_build_for_policy(&self) -> bool {
        true
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        self.parameters().build(cx).await
    }

    async fn preflight<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<IntentPreflight, IntentError> {
        self.parameters().preflight(cx).await
    }
}

impl Intent for SetLongParams {
    fn summary(&self) -> String {
        self.parameters().summary()
    }

    fn validate(&self) -> Result<(), IntentError> {
        self.parameters().validate(Self::SPEC.name)
    }

    fn requires_build_for_policy(&self) -> bool {
        true
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        self.parameters().build(cx).await
    }

    async fn preflight<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<IntentPreflight, IntentError> {
        self.parameters().preflight(cx).await
    }
}

impl Intent for SetLendingParams {
    fn summary(&self) -> String {
        self.parameters()
            .map(|group| group.summary())
            .unwrap_or_else(|_| Self::SPEC.summary.to_owned())
    }

    fn validate(&self) -> Result<(), IntentError> {
        self.parameters()?.validate(Self::SPEC.name)
    }

    fn requires_build_for_policy(&self) -> bool {
        true
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        self.parameters()?.build(cx).await
    }

    async fn preflight<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<IntentPreflight, IntentError> {
        self.parameters()?.preflight(cx).await
    }
    async fn warnings<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        let group = self.parameters()?;
        let values = group.values(cx.view).await?;
        Ok(group.rate_warnings(&values))
    }
}
