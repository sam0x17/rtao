// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/multisig.py @ b6a81d144078eac18bd25c3af7cb31579bb670f3 (Apache-2.0); modified by rtao.
//! Explicit multisig dispatch, approval and cancellation calls.

use futures::TryStreamExt;
use rtao_client::{View, ViewExt};
use rtao_core::DynValue;
use rtao_primitives::{AccountId, AccountMode, CryptoType, NetUid, Spend};
use rtao_runtime::{CallBytes, calls::multisig, models::MultisigTimepoint};
use rtao_tx::{
    BuildCx, Built, Intent, IntentError, IntentInterface, IntentSafety, OriginView, PreflightCx,
    TxError,
    multisig::{FundsRequest, check_multisig_funds, multisig_opening_shortfall},
};
use serde_json::{Map, Value, json};
use smallvec::SmallVec;
use std::collections::BTreeSet;

pub use crate::{MultisigApprove, MultisigCancel, MultisigExecute, MultisigThreshold1};

/// Bound every untrusted JSON carrier before generated deserialization copies it.
pub(crate) fn check_constructor_input(args: &Value) -> Result<(), IntentError> {
    crate::arguments::check_nested_json(args)
}

/// Keep typed interface serialization bounded before cloning nested carriers.
pub(crate) fn intent_json(
    op: &str,
    intent: &impl serde::Serialize,
    others: &[Value],
    call: Option<&Value>,
    timepoint: Option<&Value>,
) -> Value {
    if check_inputs(others, call.unwrap_or(&Value::Null), timepoint).is_err() {
        // There is no Python constructor value for a rejected local-budget
        // input. Preserve bounded diagnostics; validate() carries the refusal.
        return json!({"op":op,"invalid_nested_input":true});
    }
    crate::args_with_op(op, intent)
}

fn check_inputs(
    others: &[Value],
    call: &Value,
    timepoint: Option<&Value>,
) -> Result<(), IntentError> {
    crate::arguments::check_nested_json(call)?;
    crate::arguments::check_nested_items(others)?;
    if let Some(timepoint) = timepoint {
        crate::arguments::check_nested_json(timepoint)?;
    }
    Ok(())
}

/// Python's `validate_account_mode`, applied where Python derives the group.
fn account_mode(mode: &str) -> Result<AccountMode, IntentError> {
    crate::account_modes::validate_account_mode(mode)
}

/// A member identity: SS58, or a receiving address's account (members are
/// identities, not payment destinations, so the descriptor is only validated).
fn member(value: &Value) -> Result<AccountId, IntentError> {
    let text = value
        .as_str()
        .ok_or_else(|| IntentError::validation("multisig signatories must be SS58 strings"))?;
    Ok(rtao_primitives::receiving::parse_recipient(text)?.account)
}

fn addresses(others: &[Value]) -> Result<Vec<AccountId>, IntentError> {
    others.iter().map(member).collect()
}

fn validate_multisig(
    threshold: u16,
    others: &[Value],
    signer: AccountId,
) -> Result<(), IntentError> {
    // Python normalizes the members first: spellings of one account count once.
    let others = sorted_others(others)?;
    if threshold < 2 {
        return Err(IntentError::validation(format!(
            "multisig threshold must be at least 2, got {threshold} (use multisig_threshold_1 for 1-of-N)"
        )));
    }
    if usize::from(threshold) > others.len().saturating_add(1) {
        return Err(IntentError::validation(format!(
            "multisig threshold {threshold} exceeds the signatory count {} (signer plus other_signatories)",
            others.len().saturating_add(1)
        )));
    }
    for address in others {
        if address == signer {
            return Err(IntentError::validation(format!(
                "other_signatories must not include the signer's own account ({signer}); list only the other members"
            )));
        }
    }
    Ok(())
}

fn dispatch_group(
    runtime: &rtao_runtime::RuntimeHandle,
    signer: AccountId,
    threshold: u16,
    others: &[Value],
    mode: &str,
) -> Result<rtao_tx::Multisig, IntentError> {
    let mode = account_mode(mode)?;
    let mut members = sorted_others(others)?;
    members.push(signer);
    // D-039: use the existing runtime-cap and duplicate-set refusal before
    // returning any funding address. Core still owns sorting and derivation.
    rtao_tx::Multisig::with_mode(runtime, &members, threshold, mode).map_err(intent_error)
}

fn sorted_others(others: &[Value]) -> Result<Vec<AccountId>, IntentError> {
    // Python v488 deduplicates by account, not spelling, then sorts by bytes.
    let unique: BTreeSet<AccountId> = addresses(others)?.into_iter().collect();
    Ok(unique.into_iter().collect())
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64() != Some(0.0),
        Value::String(value) => !value.is_empty(),
        Value::Array(value) => !value.is_empty(),
        Value::Object(value) => !value.is_empty(),
    }
}

fn op_label(call: &Value) -> String {
    if crate::arguments::check_nested_json(call).is_err() {
        return "<invalid inner call>".into();
    }
    match call.get("op") {
        None | Some(Value::Null) => "None".into(),
        Some(Value::String(value)) => value.clone(),
        Some(Value::Bool(true)) => "True".into(),
        Some(Value::Bool(false)) => "False".into(),
        Some(value) => value.to_string(),
    }
}

fn inner_intent(call: &Value) -> Result<crate::AnyIntent, IntentError> {
    crate::arguments::check_nested_json(call)?;
    let fields = call
        .as_object()
        .ok_or_else(|| IntentError::validation("multisig inner call must be an intent object"))?;
    let op = fields
        .get("op")
        .filter(|value| truthy(value))
        .ok_or_else(|| IntentError::validation("multisig inner call needs an 'op' key"))?;
    let op = op.as_str().ok_or_else(|| {
        IntentError::validation("multisig inner call 'op' must name a registered intent")
    })?;
    crate::AnyIntent::from_tool(op, call.clone())
}

fn inner_safety(
    op: &'static str,
    call: &Value,
    shield_required: bool,
) -> Result<IntentSafety, IntentError> {
    let mut safety = inner_intent(call)?.as_dyn().safety_dyn()?;
    safety.op = op;
    safety.mev_shield_required |= shield_required;
    Ok(safety)
}

async fn inner_safety_at<V: View + ?Sized>(
    cx: &BuildCx<'_, V>,
    group: &rtao_tx::Multisig,
    call: &Value,
    shield_required: bool,
) -> Result<IntentSafety, IntentError> {
    let intent = inner_intent(call)?;
    let borrowed = cx.view;
    let mut safety = intent
        .as_dyn()
        .safety_at_dyn(&BuildCx {
            view: &borrowed as &dyn rtao_client::DynView,
            origin: OriginView::Keys(group),
            runtime: cx.runtime,
            clock: cx.clock,
            spec: intent.spec(),
        })
        .await?;
    safety.op = cx.spec.name;
    safety.mev_shield_required |= shield_required;
    Ok(safety)
}

/// Compose the inner call as a direct submission from the multisig would be:
/// its recipient checks, its sudo wrapper and adapters, with its extras.
async fn compose_inner<V: View + ?Sized>(
    cx: &BuildCx<'_, V>,
    group: &rtao_tx::Multisig,
    call: &Value,
) -> Result<Built, IntentError> {
    let intent = inner_intent(call)?;
    let borrowed = cx.view;
    rtao_tx::compose_nested_intent_call(
        &BuildCx {
            view: &borrowed as &dyn rtao_client::DynView,
            origin: cx.origin,
            runtime: cx.runtime,
            clock: cx.clock,
            spec: intent.spec(),
        },
        intent.as_dyn(),
        OriginView::Keys(group),
        "multisig",
    )
    .await
}

/// Whether the inner operation needs its build for policy in a later round.
fn inner_requires_build_for_policy(call: &Value) -> bool {
    inner_intent(call).is_ok_and(|intent| intent.as_dyn().requires_build_for_policy_dyn())
}

fn timepoint(value: Option<&Value>) -> Result<Option<MultisigTimepoint>, IntentError> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let fields = value
        .as_object()
        .ok_or_else(|| IntentError::validation("multisig timepoint must be an object"))?;
    let integer = |field: &str| {
        let value = fields.get(field).ok_or_else(|| {
            IntentError::validation(format!("multisig timepoint needs '{field}'"))
        })?;
        // The commitment policy checks the original JSON fields before
        // encoding. Truncating a fraction could select a different opening.
        let integer = match value {
            Value::Number(number) => number.as_u64().and_then(|n| u32::try_from(n).ok()),
            Value::String(text) if text.bytes().all(|b| b.is_ascii_digit()) => {
                text.parse::<u32>().ok()
            }
            _ => None,
        };
        integer.ok_or_else(|| {
            IntentError::validation(format!(
                "multisig timepoint {field} must be an unsigned 32-bit integer"
            ))
        })
    };
    Ok(Some(MultisigTimepoint {
        height: integer("height")?,
        index: integer("index")?,
    }))
}

fn inner_extras(inner: &CallBytes) -> Map<String, Value> {
    Map::from_iter([
        (
            "multisig_call_hash".into(),
            json!(format!("0x{}", hex::encode(inner.hash()))),
        ),
        (
            "multisig_call_data".into(),
            json!(format!("0x{}", hex::encode(inner.as_bytes()))),
        ),
        (
            "multisig_call_spec_version".into(),
            json!(inner.spec_version()),
        ),
    ])
}

fn intent_error(error: TxError) -> IntentError {
    match error {
        TxError::Intent(error) => error,
        TxError::Chain(error) => IntentError::Chain(error),
        TxError::Signer(error) => IntentError::Signer(error),
        TxError::UnitMismatch(error) => IntentError::UnitMismatch(error),
        error => IntentError::validation(error.to_string()),
    }
}

#[derive(Clone, Copy)]
enum Dispatch {
    Execute,
    Approve,
}

struct ApprovalCommitment<'a> {
    data: Option<&'a str>,
    hash: Option<&'a str>,
    spec_version: Option<u64>,
}

#[allow(clippy::too_many_arguments)]
async fn build_approval<V: View + ?Sized>(
    cx: &BuildCx<'_, V>,
    dispatch: Dispatch,
    threshold: u16,
    others: &[Value],
    call: &Value,
    when: Option<&Value>,
    mode: &str,
    commitment: ApprovalCommitment<'_>,
) -> Result<Built, IntentError> {
    check_inputs(others, call, when)?;
    let signer = cx.coldkey_address()?;
    if matches!(dispatch, Dispatch::Approve) {
        // Approve checks threshold/self membership before building the child;
        // Execute deliberately performs this check after composing the child.
        validate_multisig(threshold, others, signer)?;
    }
    let group = dispatch_group(cx.runtime, signer, threshold, others, mode)?;
    let mode = group.account_mode;
    if commitment
        .spec_version
        .is_some_and(|spec| spec != u64::from(cx.runtime.spec_version()))
    {
        return Err(IntentError::validation(
            "runtime changed since multisig approval; verify the original call",
        ));
    }
    if commitment.data.is_none() || when.is_none_or(Value::is_null) {
        crate::registration_policy::require_explicit_burn_limits(std::slice::from_ref(call))?;
    }
    let expected_hash = commitment.hash.map(committed_call_hash).transpose()?;
    let build_inner = compose_inner(cx, &group, call);
    let built = if let Some(saved) = commitment.data {
        let digits = saved.strip_prefix("0x").unwrap_or(saved);
        if digits.len() > crate::nested_json::MAX_CALL_JSON_BYTES {
            return Err(IntentError::validation(
                "saved multisig call_data exceeds the input size limit",
            ));
        }
        let bytes = hex::decode(digits)
            .map_err(|_| IntentError::validation("saved multisig call_data must be byte hex"))?;
        let saved = CallBytes::decode(&bytes, cx.runtime)?;
        let inputs = rtao_tx::pinned::PinnedInputs::decode(&saved, cx.runtime)?;
        let rebuilt = rtao_tx::pinned::scope(inputs, build_inner).await?;
        if rebuilt.call.as_bytes() != saved.as_bytes() {
            return Err(IntentError::validation(
                "saved multisig call_data differs from the verified intent and recipient guards",
            ));
        }
        rebuilt
    } else {
        build_inner.await?
    };
    let Built {
        call: inner,
        extras: nested,
    } = built;
    if expected_hash.is_some_and(|hash| hash != inner.hash()) {
        return Err(IntentError::validation(
            "multisig call differs from the committed hash",
        ));
    }
    if matches!(dispatch, Dispatch::Execute) {
        validate_multisig(threshold, others, signer)?;
    }
    let snapshot = cx.view.pin().await?;
    let when = timepoint(when)?;
    // Without saved bytes the recomposed hash must still identify the
    // operation that opened at this timepoint.
    if let Some(expected) = &when {
        let pending = snapshot
            .storage(
                &rtao_runtime::storage::multisig::MULTISIGS,
                (group.address, inner.hash()),
            )
            .await?;
        if pending.is_none_or(|operation| &operation.when != expected) {
            return Err(IntentError::validation(
                "no pending multisig operation matches the committed hash and timepoint",
            ));
        }
    }
    let estimate = snapshot
        .client()
        .estimate_weight(inner.clone(), signer, CryptoType::Sr25519)
        .await?;
    let weight = DynValue::new(estimate.weight);
    let others = sorted_others(others)?;
    let outer = match (
        matches!(dispatch, Dispatch::Approve) && when.is_some(),
        mode,
    ) {
        (true, AccountMode::Legacy) => {
            multisig::approve_as_multi(threshold, others, when.clone(), inner.hash(), weight)
        }
        (true, AccountMode::Safe) => {
            multisig::approve_as_multi_safe(threshold, others, when.clone(), inner.hash(), weight)
        }
        (false, AccountMode::Legacy) => {
            multisig::as_multi(threshold, others, when.clone(), inner.clone(), weight)
        }
        (false, AccountMode::Safe) => {
            multisig::as_multi_safe(threshold, others, when.clone(), inner.clone(), weight)
        }
    }
    .compose(cx.runtime)?;
    // The approval origin reserves the opening deposit; the executor combines
    // this obligation with fees paid by the actual outer signer, which can
    // differ when a proxy dispatches this call (Python v488).
    check_multisig_funds(
        snapshot.client(),
        cx.view,
        FundsRequest {
            signer,
            threshold,
            opening: when.is_none(),
            outer_call: None,
            crypto_type: CryptoType::Sr25519,
            descriptor: None,
            signer_label: None,
            shielded: false,
        },
    )
    .await
    .map_err(intent_error)?;
    let mut approval = inner_extras(&inner);
    approval.insert(
        "multisig_defers_inner".into(),
        Value::Bool(matches!(dispatch, Dispatch::Approve) || when.is_none()),
    );
    approval.insert(
        "multisig_approvals".into(),
        json!([{
            "payer": signer.to_string(),
            "threshold": threshold,
            "opening": when.is_none(),
        }]),
    );
    // An approval records the call without dispatching it, so only an
    // executing dispatch carries the inner call's extras.
    let extras = match dispatch {
        Dispatch::Execute => rtao_tx::multisig::merge_approval_metadata(&[&nested, &approval]),
        Dispatch::Approve => approval,
    };
    Ok(Built {
        call: outer,
        extras,
    })
}

fn approval_count_unavailable() -> String {
    "could not determine the multisig approval count; approve_as_multi cannot execute the call"
        .into()
}

// Inspect the reviewed wire call, since rebuilding a timed or randomized child
// can produce another hash. Follow only known call carriers, and refuse an
// ambiguous set of approvals rather than attributing another call's state.
fn reviewed_approval_hash(
    call: &CallBytes,
    runtime: &rtao_runtime::RuntimeHandle,
    threshold: u16,
    others: &[AccountId],
    when: &Option<MultisigTimepoint>,
) -> Option<[u8; 32]> {
    use rtao_core::{codec::Value as CoreValue, value_ext::ValueExt};
    fn list(value: &CoreValue) -> Option<&[CoreValue]> {
        match value {
            CoreValue::List(values) | CoreValue::Tuple(values) => Some(values),
            _ => None,
        }
    }
    fn arg<'a>(value: &'a CoreValue, name: &str) -> Option<&'a CoreValue> {
        value
            .field("call_args")
            .and_then(list)?
            .iter()
            .find(|arg| arg.field("name").and_then(ValueExt::as_str) == Some(name))?
            .field("value")
    }
    let decoded = runtime
        .core()
        .decode_spec(&rtao_core::runtime::TypeSpec::Call, call.as_bytes(), true)
        .ok()?;
    let mut stack = vec![&decoded];
    let mut found = None;
    let mut visited = 0usize;
    while let Some(value) = stack.pop() {
        visited += 1;
        if visited > 4096 {
            return None;
        }
        match (
            value.field("call_module").and_then(ValueExt::as_str)?,
            value.field("call_function").and_then(ValueExt::as_str)?,
        ) {
            ("Multisig", "approve_as_multi" | "approve_as_multi_safe") => {
                let signatories = arg(value, "other_signatories").and_then(list)?;
                let matches = arg(value, "threshold").and_then(ValueExt::as_u128)
                    == Some(u128::from(threshold))
                    && signatories.len() == others.len()
                    && signatories.iter().zip(others).all(|(value, expected)| {
                        value
                            .as_str()
                            .and_then(|address| address.parse::<AccountId>().ok())
                            == Some(*expected)
                    })
                    && DynValue::new(arg(value, "maybe_timepoint")?.clone()).to_json()
                        == json!(when);
                if matches {
                    let hash: [u8; 32] = arg(value, "call_hash")?.value_bytes()?.try_into().ok()?;
                    if found.replace(hash).is_some() {
                        return None;
                    }
                }
            }
            ("Proxy", "proxy" | "proxy_announced")
            | ("Sudo", "sudo" | "sudo_unchecked_weight")
            | (
                "Multisig",
                "as_multi" | "as_multi_threshold_1" | "as_multi_safe" | "as_multi_threshold_1_safe",
            ) => {
                stack.push(arg(value, "call")?);
            }
            ("Utility", "batch" | "batch_all" | "force_batch") => {
                let calls = arg(value, "calls").and_then(list)?;
                if calls.len().saturating_add(stack.len()) > 4096 {
                    return None;
                }
                stack.extend(calls);
            }
            _ => {}
        }
    }
    found
}

impl Intent for MultisigExecute {
    async fn safety_at<V: View + ?Sized>(
        &self,
        cx: &BuildCx<'_, V>,
    ) -> Result<IntentSafety, IntentError> {
        self.validate()?;
        let group = dispatch_group(
            cx.runtime,
            cx.coldkey_address()?,
            self.threshold,
            &self.other_signatories,
            &self.account_mode,
        )?;
        inner_safety_at(cx, &group, &self.call, Self::SPEC.mev_shield_required).await
    }

    fn safety(&self) -> Result<IntentSafety, IntentError> {
        self.validate()?;
        inner_safety(Self::SPEC.name, &self.call, Self::SPEC.mev_shield_required)
    }

    fn spend(&self) -> Spend {
        self.safety()
            .map_or(Spend::Unbounded, |safety| safety.spend)
    }

    // The composite account funds the call. The member may still owe a deposit and fees.
    fn origin_spend(&self) -> Spend {
        Spend::None
    }

    fn touches_netuids(&self) -> SmallVec<[NetUid; 2]> {
        self.safety()
            .map(|safety| safety.netuids)
            .unwrap_or_default()
    }

    fn affects_all_subnets(&self) -> bool {
        self.safety()
            .map_or(true, |safety| safety.affects_all_subnets)
    }

    fn summary(&self) -> String {
        format!(
            "multisig {}-of-{} execute {}",
            self.threshold,
            self.other_signatories.len().saturating_add(1),
            op_label(&self.call)
        )
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        account_mode(&self.account_mode)?;
        build_approval(
            cx,
            Dispatch::Execute,
            self.threshold,
            &self.other_signatories,
            &self.call,
            self.timepoint.as_ref(),
            &self.account_mode,
            ApprovalCommitment {
                data: self.call_data.as_deref(),
                hash: self.call_hash.as_deref(),
                spec_version: self.call_spec_version,
            },
        )
        .await
    }

    fn requires_build_for_policy(&self) -> bool {
        inner_requires_build_for_policy(&self.call)
    }

    async fn warnings<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        Ok(if self.timepoint.is_none() {
            multisig_opening_shortfall(cx.view, cx.dispatch_origin, self.threshold)
                .await
                .into_iter()
                .collect()
        } else {
            vec![]
        })
    }

    fn validate(&self) -> Result<(), IntentError> {
        account_mode(&self.account_mode)?;
        check_inputs(&self.other_signatories, &self.call, self.timepoint.as_ref())?;
        crate::registry::check_child_arguments(&self.call)
    }
}

impl MultisigApprove {
    fn approval_safety(&self, mut safety: IntentSafety) -> Result<IntentSafety, IntentError> {
        // A later approve_as_multi carries only the hash. Keep all policy
        // bounds on what it authorizes. Openings send the full inner call.
        if timepoint(self.timepoint.as_ref())?.is_some() {
            safety.mev_shield_required = Self::SPEC.mev_shield_required;
        }
        Ok(safety)
    }
}

impl Intent for MultisigApprove {
    async fn safety_at<V: View + ?Sized>(
        &self,
        cx: &BuildCx<'_, V>,
    ) -> Result<IntentSafety, IntentError> {
        self.validate()?;
        let group = dispatch_group(
            cx.runtime,
            cx.coldkey_address()?,
            self.threshold,
            &self.other_signatories,
            &self.account_mode,
        )?;
        let safety =
            inner_safety_at(cx, &group, &self.call, Self::SPEC.mev_shield_required).await?;
        self.approval_safety(safety)
    }

    // Approval authorizes the same child even when this particular extrinsic
    // only stores its hash. Policy caps apply to that authorization as well.
    fn safety(&self) -> Result<IntentSafety, IntentError> {
        self.validate()?;
        let safety = inner_safety(Self::SPEC.name, &self.call, Self::SPEC.mev_shield_required)?;
        self.approval_safety(safety)
    }

    fn spend(&self) -> Spend {
        self.safety()
            .map_or(Spend::Unbounded, |safety| safety.spend)
    }

    // The composite account funds the call. The member may still owe a deposit and fees.
    fn origin_spend(&self) -> Spend {
        Spend::None
    }

    fn touches_netuids(&self) -> SmallVec<[NetUid; 2]> {
        self.safety()
            .map(|safety| safety.netuids)
            .unwrap_or_default()
    }

    fn affects_all_subnets(&self) -> bool {
        self.safety()
            .map_or(true, |safety| safety.affects_all_subnets)
    }

    fn summary(&self) -> String {
        format!(
            "multisig {}-of-{} approve {}",
            self.threshold,
            self.other_signatories.len().saturating_add(1),
            op_label(&self.call)
        )
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        account_mode(&self.account_mode)?;
        build_approval(
            cx,
            Dispatch::Approve,
            self.threshold,
            &self.other_signatories,
            &self.call,
            self.timepoint.as_ref(),
            &self.account_mode,
            ApprovalCommitment {
                data: self.call_data.as_deref(),
                hash: self.call_hash.as_deref(),
                spec_version: self.call_spec_version,
            },
        )
        .await
    }

    fn requires_build_for_policy(&self) -> bool {
        inner_requires_build_for_policy(&self.call)
    }

    async fn warnings<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        let expected = timepoint(self.timepoint.as_ref())?;
        if expected.is_none() {
            return Ok(
                multisig_opening_shortfall(cx.view, cx.dispatch_origin, self.threshold)
                    .await
                    .into_iter()
                    .collect(),
            );
        }
        let group = dispatch_group(
            cx.runtime,
            cx.dispatch_origin,
            self.threshold,
            &self.other_signatories,
            &self.account_mode,
        )?;
        let Some(hash) = reviewed_approval_hash(
            cx.call,
            cx.runtime,
            self.threshold,
            &sorted_others(&self.other_signatories)?,
            &expected,
        ) else {
            return Ok(vec![approval_count_unavailable()]);
        };
        let pending = match tokio::time::timeout(
            std::time::Duration::from_secs(2),
            cx.view.storage(
                &rtao_runtime::storage::multisig::MULTISIGS,
                (group.address, hash),
            ),
        )
        .await
        {
            Ok(Ok(pending)) => pending,
            Ok(Err(_)) | Err(_) => {
                return Ok(vec![approval_count_unavailable()]);
            }
        };
        Ok(
            if pending.is_some_and(|pending| {
                Some(pending.when) == expected
                    && !pending.approvals.contains(&cx.dispatch_origin)
                    && pending.approvals.len() >= usize::from(self.threshold.saturating_sub(1))
            }) {
                vec!["this approval cannot execute the call; send multisig_execute".into()]
            } else {
                vec![]
            },
        )
    }

    fn validate(&self) -> Result<(), IntentError> {
        account_mode(&self.account_mode)?;
        check_inputs(&self.other_signatories, &self.call, self.timepoint.as_ref())?;
        crate::registry::check_child_arguments(&self.call)
    }
}

impl Intent for MultisigThreshold1 {
    async fn safety_at<V: View + ?Sized>(
        &self,
        cx: &BuildCx<'_, V>,
    ) -> Result<IntentSafety, IntentError> {
        self.validate()?;
        let group = dispatch_group(
            cx.runtime,
            cx.coldkey_address()?,
            1,
            &self.other_signatories,
            &self.account_mode,
        )?;
        inner_safety_at(cx, &group, &self.call, Self::SPEC.mev_shield_required).await
    }

    fn safety(&self) -> Result<IntentSafety, IntentError> {
        self.validate()?;
        inner_safety(Self::SPEC.name, &self.call, Self::SPEC.mev_shield_required)
    }

    fn spend(&self) -> Spend {
        self.safety()
            .map_or(Spend::Unbounded, |safety| safety.spend)
    }

    // The composite account funds the call. The member may still owe a deposit and fees.
    fn origin_spend(&self) -> Spend {
        Spend::None
    }

    fn touches_netuids(&self) -> SmallVec<[NetUid; 2]> {
        self.safety()
            .map(|safety| safety.netuids)
            .unwrap_or_default()
    }

    fn affects_all_subnets(&self) -> bool {
        self.safety()
            .map_or(true, |safety| safety.affects_all_subnets)
    }

    fn summary(&self) -> String {
        format!("multisig (1-of-N) dispatch {}", op_label(&self.call))
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        account_mode(&self.account_mode)?;
        check_inputs(&self.other_signatories, &self.call, None)?;
        let signer = cx.coldkey_address()?;
        let group = dispatch_group(
            cx.runtime,
            signer,
            1,
            &self.other_signatories,
            &self.account_mode,
        )?;
        crate::registration_policy::require_explicit_burn_limits(std::slice::from_ref(&self.call))?;
        let inner = compose_inner(cx, &group, &self.call).await?;
        let others = sorted_others(&self.other_signatories)?;
        Ok(Built {
            call: match group.account_mode {
                AccountMode::Legacy => multisig::as_multi_threshold_1(others, inner.call),
                AccountMode::Safe => multisig::as_multi_threshold_1_safe(others, inner.call),
            }
            .compose(cx.runtime)?,
            extras: inner.extras,
        })
    }

    fn requires_build_for_policy(&self) -> bool {
        inner_requires_build_for_policy(&self.call)
    }

    fn validate(&self) -> Result<(), IntentError> {
        account_mode(&self.account_mode)?;
        check_inputs(&self.other_signatories, &self.call, None)?;
        crate::registry::check_child_arguments(&self.call)
    }
}

fn committed_call_hash(text: &str) -> Result<[u8; 32], IntentError> {
    let mut hash = [0; 32];
    hex::decode_to_slice(text.strip_prefix("0x").unwrap_or(text), &mut hash)
        .map_err(|_| IntentError::validation("multisig call hash must be 32 hexadecimal bytes"))?;
    Ok(hash)
}

impl Intent for MultisigCancel {
    fn summary(&self) -> String {
        self.call.as_ref().map_or_else(
            || "cancel multisig operation".into(),
            |call| format!("cancel multisig operation for {}", op_label(call)),
        )
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        self.validate()?;
        let signer = cx.coldkey_address()?;
        validate_multisig(self.threshold, &self.other_signatories, signer)?;
        let mode = account_mode(&self.account_mode)?;
        let group = dispatch_group(
            cx.runtime,
            signer,
            self.threshold,
            &self.other_signatories,
            &self.account_mode,
        )?;
        let when = timepoint(Some(&self.timepoint))?
            .ok_or_else(|| IntentError::validation("multisig cancellation requires a timepoint"))?;
        // Cancellation must use the committed call hash. The displayed intent may
        // rebuild differently once the runtime or chain state has moved.
        let hash = if let Some(hash) = &self.call_hash {
            committed_call_hash(hash)?
        } else {
            let snapshot = cx.view.pin().await?;
            let pending = snapshot.storage_iter(
                &rtao_runtime::storage::multisig::MULTISIGS,
                (group.address,),
            );
            futures::pin_mut!(pending);
            let mut committed = None;
            while let Some((keys, entry)) = pending.try_next().await? {
                if entry.when != when {
                    continue;
                }
                if committed.is_some() {
                    return Err(IntentError::validation(
                        "multiple pending operations share this timepoint; pass the committed call_hash",
                    ));
                }
                let encoded = match keys.as_slice() {
                    [hash] => hash.as_str(),
                    _ => None,
                }
                .ok_or_else(|| {
                    IntentError::validation("pending multisig storage key is missing its call hash")
                })?;
                committed = Some(committed_call_hash(encoded)?);
            }
            committed.ok_or_else(|| IntentError::validation("no pending multisig operation at this timepoint; pass the original committed call_hash"))?
        };
        let others = sorted_others(&self.other_signatories)?;
        Ok(Built::new(
            match mode {
                AccountMode::Legacy => {
                    multisig::cancel_as_multi(self.threshold, others, when, hash)
                }
                AccountMode::Safe => {
                    multisig::cancel_as_multi_safe(self.threshold, others, when, hash)
                }
            }
            .compose(cx.runtime)?,
        ))
    }

    fn validate(&self) -> Result<(), IntentError> {
        account_mode(&self.account_mode)?;
        check_inputs(
            &self.other_signatories,
            self.call.as_ref().unwrap_or(&Value::Null),
            Some(&self.timepoint),
        )?;
        if let Some(hash) = &self.call_hash {
            committed_call_hash(hash)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    #[cfg(feature = "transfer")]
    use rtao_client::DynView;
    use rtao_client::{BlockRef, Client, ClientConfig, Network, Snapshot};
    #[cfg(feature = "transfer")]
    use rtao_primitives::H256;
    #[cfg(any(feature = "transfer", feature = "evm", feature = "registration"))]
    use rtao_runtime::RuntimeHandle;
    #[cfg(feature = "transfer")]
    use rtao_testkit::RecordingView;
    use rtao_testkit::{FakeChain, FakeState, rpc::RpcClient};
    #[cfg(feature = "transfer")]
    use rtao_tx::{DynIntent, IntentOutput};
    use rtao_tx::{IntentInterface, OriginView, SystemClock};

    const MEMBER: AccountId = AccountId([7; 32]);
    const OTHER: AccountId = AccountId([8; 32]);

    fn group_account(
        runtime: &rtao_runtime::RuntimeHandle,
        signer: AccountId,
        threshold: u16,
        others: &[Value],
        mode: &str,
    ) -> Result<AccountId, IntentError> {
        Ok(dispatch_group(runtime, signer, threshold, others, mode)?.address)
    }

    async fn fixture(free: u64) -> anyhow::Result<(FakeChain, Client, Snapshot)> {
        let mut state = FakeState::try_default()?;
        state.fee = 7;
        state.weight = json!({"ref_time":1,"proof_size":2});
        state.seed_constant("Multisig", "DepositBase", json!(100))?;
        state.seed_constant("Multisig", "DepositFactor", json!(10))?;
        state.seed_python(
            "System",
            "Account",
            &[json!(MEMBER)],
            json!({"data":{"free":free}}),
        )?;
        let chain = FakeChain::from_state(state);
        let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
        config.track_heads = false;
        config.runtime_cache_dir = None;
        config.config_store = None;
        let client = Client::from_rpc(RpcClient::new(chain.clone()), config).await?;
        let snapshot = client.at(BlockRef::Finalized).await?;
        Ok((chain, client, snapshot))
    }

    #[cfg(any(feature = "transfer", feature = "evm", feature = "registration"))]
    fn decode(call: &CallBytes, runtime: &RuntimeHandle) -> anyhow::Result<Value> {
        let decoded = runtime
            .core()
            .decode_spec(&rtao_core::runtime::TypeSpec::Call, call.as_bytes(), true)
            .map_err(rtao_core::CoreError::from)?;
        Ok(rtao_core::codec::value::to_corpus_json(&decoded))
    }

    #[cfg(any(feature = "transfer", feature = "evm", feature = "registration"))]
    fn arg<'a>(call: &'a Value, name: &str) -> anyhow::Result<&'a Value> {
        call["call_args"]
            .as_array()
            .and_then(|args| args.iter().find(|arg| arg["name"] == name))
            .map(|arg| &arg["value"])
            .ok_or_else(|| anyhow::anyhow!("missing {name}"))
    }

    #[cfg(feature = "proxy")]
    #[tokio::test]
    async fn pure_proxy_inherits_multisig_mode_unless_explicit() -> anyhow::Result<()> {
        let (_chain, client, snapshot) = fixture(1_000).await?;
        let runtime = &snapshot.block().runtime;
        let cx = BuildCx {
            view: &snapshot,
            origin: OriginView::Account(MEMBER),
            runtime,
            clock: &SystemClock,
            spec: MultisigThreshold1::SPEC,
        };
        for (mode, explicit, safe) in [
            ("safe", None, true),
            ("legacy", None, false),
            ("safe", Some("legacy"), false),
            ("legacy", Some("safe"), true),
        ] {
            let mut call = json!({"op":"create_pure_proxy","proxy_type":"Any"});
            if let Some(value) = explicit {
                call["account_mode"] = json!(value);
            }
            let built = MultisigThreshold1 {
                account_mode: mode.to_owned(),
                other_signatories: vec![json!(OTHER)],
                call,
            }
            .build(&cx)
            .await?;
            let decoded = runtime
                .core()
                .decode_spec(
                    &rtao_core::runtime::TypeSpec::Call,
                    built.call.as_bytes(),
                    true,
                )
                .map_err(rtao_core::CoreError::from)?;
            let outer = rtao_core::codec::value::to_corpus_json(&decoded);
            let inner = &outer["call_args"][1]["value"];
            assert_eq!(
                inner["call_function"],
                if safe {
                    "create_safe_pure"
                } else {
                    "create_pure"
                },
                "{mode} with {explicit:?}"
            );
            assert_eq!(built.extras.get("pure_proxy_account_mode").is_some(), safe);
        }
        client.close().await;
        Ok(())
    }

    #[cfg(feature = "proxy")]
    #[tokio::test]
    async fn safe_multisig_rejects_legacy_pure_proxy_bytes_without_an_explicit_override()
    -> anyhow::Result<()> {
        use rtao_runtime::{calls::proxy, models::ProxyType};
        let (_chain, client, snapshot) = fixture(1_000).await?;
        let runtime = &snapshot.block().runtime;
        let cx = BuildCx {
            view: &snapshot,
            origin: OriginView::Account(MEMBER),
            runtime,
            clock: &SystemClock,
            spec: MultisigApprove::SPEC,
        };
        let safe = proxy::create_safe_pure(ProxyType::Any, 0, 2).compose(runtime)?;
        let legacy = proxy::create_pure(ProxyType::Any, 0, 2).compose(runtime)?;
        let mut approve = MultisigApprove {
            threshold: 2,
            other_signatories: vec![json!(OTHER)],
            account_mode: "safe".into(),
            call: json!({"op":"create_pure_proxy","proxy_type":"Any","index":2}),
            timepoint: None,
            call_data: Some(hex::encode(safe.as_bytes())),
            call_hash: Some(hex::encode(safe.hash())),
            call_spec_version: Some(u64::from(runtime.spec_version())),
        };
        approve.build(&cx).await?;
        approve.call_data = Some(hex::encode(legacy.as_bytes()));
        approve.call_hash = Some(hex::encode(legacy.hash()));
        let err = approve.build(&cx).await.expect_err("legacy commitment");
        assert!(err.to_string().contains("differs from the verified intent"));
        approve.call["account_mode"] = json!("legacy");
        approve.build(&cx).await?;
        client.close().await;
        Ok(())
    }

    #[cfg(feature = "proxy")]
    #[test]
    fn multisig_approval_forwards_the_child_policy_build_requirement() -> anyhow::Result<()> {
        for (child, expected) in [("create_pure_proxy", true), ("remove_proxies", false)] {
            let call = json!({"op": child});
            assert_eq!(
                inner_intent(&call)?
                    .as_dyn()
                    .requires_build_for_policy_dyn(),
                expected
            );
            for op in [
                "multisig_approve",
                "multisig_execute",
                "multisig_threshold_1",
            ] {
                let mut args = json!({"other_signatories": [OTHER], "call": call});
                if op != "multisig_threshold_1" {
                    args["threshold"] = json!(2);
                }
                let intent = crate::AnyIntent::from_tool(op, args)?;
                assert_eq!(
                    intent.as_dyn().requires_build_for_policy_dyn(),
                    expected,
                    "{op} wrapping {child}"
                );
            }
        }
        Ok(())
    }

    #[cfg(feature = "transfer")]
    fn transfer() -> Value {
        json!({"op":"transfer","dest_ss58":AccountId([1;32]).to_string(),"amount_tao":"0.000000001","keep_alive":false})
    }

    #[cfg(feature = "transfer")]
    fn transfer_bytes() -> Vec<u8> {
        let mut bytes = vec![5, 0, 0];
        bytes.extend_from_slice(&[1; 32]);
        bytes.push(4);
        bytes
    }

    #[cfg(feature = "transfer")]
    fn seed_pending_transfer(
        chain: &FakeChain,
        runtime: &RuntimeHandle,
        mode: &str,
    ) -> anyhow::Result<()> {
        let account = group_account(runtime, MEMBER, 2, &[json!(OTHER)], mode)?;
        let hash = CallBytes::decode(&transfer_bytes(), runtime)?.hash();
        chain.mutate_state(|state| {
            state.seed_python(
                "Multisig",
                "Multisigs",
                &[json!(account), json!(format!("0x{}", hex::encode(hash)))],
                json!({"when":{"height":12,"index":3},"deposit":120,"depositor":OTHER,"approvals":[OTHER]}),
            )
        })?;
        Ok(())
    }

    #[cfg(feature = "transfer")]
    #[tokio::test]
    async fn timepoint_alone_requires_the_recomposed_call_to_be_pending() -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture(1_000).await?;
        let runtime = &snapshot.block().runtime;
        seed_pending_transfer(&chain, runtime, "legacy")?;
        for op in ["multisig_approve", "multisig_execute"] {
            for (index, amount) in [(4, "0.000000001"), (3, "0.000000002")] {
                let mut call = transfer();
                call["amount_tao"] = json!(amount);
                let intent = crate::AnyIntent::from_tool(
                    op,
                    json!({
                        "other_signatories": [OTHER],
                        "threshold": 2,
                        "account_mode": "legacy",
                        "call": call,
                        "timepoint": {"height": 12, "index": index}
                    }),
                )?;
                let intent = intent.as_dyn();
                let result = intent
                    .build_dyn(&BuildCx {
                        view: &snapshot as &dyn DynView,
                        origin: OriginView::Account(MEMBER),
                        runtime,
                        clock: &SystemClock,
                        spec: intent.spec(),
                    })
                    .await;
                let error = result.expect_err("stale timepoint or unmatched call");
                assert!(
                    error.to_string().contains("hash and timepoint"),
                    "{op}: {error}"
                );
            }
        }
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[cfg(feature = "transfer")]
    #[tokio::test]
    async fn raw_multisig_operations_encode_full_openings_hash_approvals_and_fixed_width_timepoints()
    -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture(1_000).await?;
        let runtime = &snapshot.block().runtime;
        seed_pending_transfer(&chain, runtime, "legacy")?;
        let inner_bytes = transfer_bytes();
        let inner = CallBytes::decode(&inner_bytes, runtime)?;
        let execute = MultisigExecute {
            call_data: None,
            call_hash: None,
            call_spec_version: None,
            account_mode: "legacy".to_owned(),
            threshold: 2,
            other_signatories: vec![json!(OTHER)],
            call: transfer(),
            timepoint: None,
        };
        let approve = MultisigApprove {
            call_data: None,
            call_hash: None,
            call_spec_version: None,
            account_mode: "legacy".to_owned(),
            threshold: 2,
            other_signatories: vec![json!(OTHER)],
            call: transfer(),
            timepoint: None,
        };
        let approve_later = MultisigApprove {
            timepoint: Some(json!({"height":"12","index":3,"ignored":true})),
            ..approve.clone()
        };
        let execute_later = MultisigExecute {
            timepoint: Some(json!({"height":12,"index":3})),
            ..execute.clone()
        };
        let cancel = MultisigCancel {
            account_mode: "legacy".to_owned(),
            threshold: 2,
            other_signatories: vec![json!(OTHER)],
            call: Some(transfer()),
            call_hash: Some(format!(
                "0x{}",
                hex::encode(CallBytes::decode(&transfer_bytes(), runtime)?.hash())
            )),
            timepoint: json!({"height":12,"index":3}),
        };
        let immediate = MultisigThreshold1 {
            account_mode: "legacy".to_owned(),
            other_signatories: vec![json!(OTHER)],
            call: transfer(),
        };
        for (intent, call_index, opening, hash_only) in [
            (&execute as &dyn DynIntent, 1, true, false),
            (&approve as &dyn DynIntent, 1, true, false),
            (&execute_later as &dyn DynIntent, 1, false, false),
            (&approve_later as &dyn DynIntent, 2, false, true),
            (&cancel as &dyn DynIntent, 3, false, true),
            (&immediate as &dyn DynIntent, 0, true, false),
        ] {
            let built = intent
                .build_dyn(&BuildCx {
                    view: &snapshot as &dyn DynView,
                    origin: OriginView::Account(MEMBER),
                    runtime,
                    clock: &SystemClock,
                    spec: intent.spec(),
                })
                .await?;
            let mut expected = vec![13, call_index];
            if call_index != 0 {
                expected.extend_from_slice(&[2, 0]);
            }
            expected.push(4);
            expected.extend_from_slice(&[8; 32]);
            // Pinned pallet_multisig::Timepoint<u32> has two ordinary u32
            // fields, unlike the compact WeightV2 fields below.
            if call_index == 3 {
                expected.extend_from_slice(&12u32.to_le_bytes());
                expected.extend_from_slice(&3u32.to_le_bytes());
            } else if call_index != 0 {
                expected.push(u8::from(!opening));
                if !opening {
                    expected.extend_from_slice(&12u32.to_le_bytes());
                    expected.extend_from_slice(&3u32.to_le_bytes());
                }
            }
            if hash_only {
                expected.extend_from_slice(&inner.hash());
            } else {
                expected.extend_from_slice(&inner_bytes);
            }
            if matches!(call_index, 1 | 2) {
                expected.extend_from_slice(&[4, 8]);
            }
            assert_eq!(built.call.as_bytes(), expected, "{}", intent.spec().name);
            assert_eq!(CallBytes::decode(&expected, runtime)?, built.call);
            let decoded = decode(&built.call, runtime)?;
            assert_eq!(decoded["call_module"], "Multisig");
            if matches!(call_index, 1 | 2) {
                // v488: the approval obligation travels to the executor,
                // which checks it with the actual outer signer's fees.
                let mut expected_extras = inner_extras(&inner);
                expected_extras.insert(
                    "multisig_defers_inner".into(),
                    json!(intent.spec().name == "multisig_approve" || opening),
                );
                expected_extras.insert(
                    "multisig_approvals".into(),
                    json!([{"payer": MEMBER.to_string(), "threshold": 2, "opening": opening}]),
                );
                assert_eq!(built.extras, expected_extras);
                let typed = rtao_tx::MultisigCall::from_data(&built.extras)?;
                assert_eq!(typed.call_hash, Some(H256(inner.hash())));
                assert_eq!(
                    built.extras["multisig_call_spec_version"],
                    json!(runtime.spec_version())
                );
                assert_eq!(typed.call_data, Some(inner_bytes.clone()));
                assert_eq!(
                    arg(&decoded, "max_weight")?,
                    &json!({"ref_time":1,"proof_size":2})
                );
            } else {
                assert!(built.extras.is_empty());
                assert_eq!(
                    rtao_tx::MultisigCall::from_data(&built.extras)?,
                    rtao_tx::MultisigCall::default()
                );
            }
            assert_eq!(
                intent.spend_dyn(),
                if call_index == 3 {
                    Spend::None
                } else {
                    Spend::Bounded(rtao_primitives::Balance::from_rao(1))
                }
            );
            assert_eq!(intent.origin_spend_dyn(), Spend::None);
            assert!(intent.touches_netuids_dyn().is_empty());
            assert!(!intent.affects_all_subnets_dyn());
            assert_eq!(intent.semantic_intent_dyn().spec().name, intent.spec().name);
        }
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[cfg(feature = "transfer")]
    #[tokio::test]
    async fn approval_verifies_saved_bytes_hash_version_and_timepoint() -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture(1_000).await?;
        let runtime = &snapshot.block().runtime;
        let others = vec![json!(OTHER)];
        let account = group_account(runtime, MEMBER, 2, &others, "safe")?;
        let inner = CallBytes::decode(&transfer_bytes(), runtime)?;
        let hash = format!("0x{}", hex::encode(inner.hash()));
        let timepoint = json!({"height":12,"index":3});
        chain.mutate_state(|state| {
            state.seed_python(
                "Multisig",
                "Multisigs",
                &[json!(account), json!(hash)],
                json!({"when":timepoint,"deposit":100,"depositor":OTHER,"approvals":[OTHER]}),
            )
        })?;
        let intent = MultisigApprove {
            account_mode: "safe".to_owned(),
            threshold: 2,
            other_signatories: others,
            call: transfer(),
            call_data: Some(format!("0x{}", hex::encode(inner.as_bytes()))),
            call_hash: Some(hash.clone()),
            call_spec_version: Some(u64::from(runtime.spec_version())),
            timepoint: Some(timepoint),
        };
        let cx = BuildCx {
            view: &snapshot,
            origin: OriginView::Account(MEMBER),
            runtime,
            clock: &SystemClock,
            spec: MultisigApprove::SPEC,
        };
        let built = intent.build(&cx).await?;
        assert_eq!(
            arg(&decode(&built.call, runtime)?, "call_hash")?,
            &json!(hash)
        );
        let mut mismatch = intent.clone();
        mismatch.call["amount_tao"] = json!("0.000000002");
        assert!(
            mismatch
                .build(&cx)
                .await
                .expect_err("changed intent")
                .to_string()
                .contains("differs from the verified intent")
        );
        let mut mismatch = intent.clone();
        mismatch.call_hash = Some(hex::encode([42; 32]));
        assert!(
            mismatch
                .build(&cx)
                .await
                .expect_err("changed hash")
                .to_string()
                .contains("committed hash")
        );
        let mut mismatch = intent.clone();
        mismatch.call_spec_version = Some(u64::from(runtime.spec_version()) + 1);
        assert!(
            mismatch
                .build(&cx)
                .await
                .expect_err("changed runtime")
                .to_string()
                .contains("runtime changed")
        );
        let mut mismatch = intent;
        mismatch.timepoint = Some(json!({"height":12,"index":4}));
        assert!(
            mismatch
                .build(&cx)
                .await
                .expect_err("changed timepoint")
                .to_string()
                .contains("hash and timepoint")
        );
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[cfg(feature = "registration")]
    #[tokio::test]
    async fn later_round_replays_the_original_registration_cap() -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture(1_000).await?;
        let runtime = &snapshot.block().runtime;
        let others = vec![json!(OTHER)];
        let account = group_account(runtime, MEMBER, 2, &others, "safe")?;
        let when = json!({"height":12,"index":3});
        let inner = rtao_runtime::calls::subtensor_module::register_limit(NetUid(3), OTHER, 17)
            .compose(runtime)?;
        let hash = format!("0x{}", hex::encode(inner.hash()));
        chain.mutate_state(|state| {
            state.seed_python("SubtensorModule", "Burn", &[json!(3)], json!(100))?;
            state.seed_python(
                "Multisig",
                "Multisigs",
                &[json!(account), json!(hash)],
                json!({"when":when,"deposit":100,"depositor":OTHER,"approvals":[OTHER]}),
            )
        })?;
        let mut intent = MultisigApprove {
            account_mode: "safe".to_owned(),
            threshold: 2,
            other_signatories: others,
            call: json!({"op":"burned_register","netuid":3,"hotkey_ss58":OTHER}),
            call_data: Some(format!("0x{}", hex::encode(inner.as_bytes()))),
            call_hash: Some(hash.clone()),
            call_spec_version: Some(u64::from(runtime.spec_version())),
            timepoint: Some(when),
        };
        let cx = BuildCx {
            view: &snapshot,
            origin: OriginView::Account(MEMBER),
            runtime,
            clock: &SystemClock,
            spec: MultisigApprove::SPEC,
        };
        let built = intent.build(&cx).await?;
        assert_eq!(
            arg(&decode(&built.call, runtime)?, "call_hash")?,
            &json!(hash)
        );
        intent.call["netuid"] = json!(4);
        let error = intent
            .build(&cx)
            .await
            .expect_err("changed registration subnet");
        assert!(
            error
                .to_string()
                .contains("differs from the verified intent")
        );
        intent.timepoint = None;
        let error = intent
            .build(&cx)
            .await
            .expect_err("new approval with implicit cap");
        assert!(
            error
                .to_string()
                .contains("requires an explicit max_burn_tao")
        );
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[cfg(feature = "transfer")]
    #[tokio::test]
    async fn cancellation_resolves_the_committed_hash_by_timepoint() -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture(1_000).await?;
        let runtime = &snapshot.block().runtime;
        let others = vec![json!(OTHER)];
        let account = group_account(runtime, MEMBER, 2, &others, "safe")?;
        let hash = format!("0x{}", hex::encode([42; 32]));
        let timepoint = json!({"height":12,"index":3});
        chain.mutate_state(|state| {
            state.seed_python(
                "Multisig",
                "Multisigs",
                &[json!(account), json!(hash)],
                json!({"when":timepoint,"deposit":100,"depositor":MEMBER,"approvals":[MEMBER]}),
            )
        })?;
        let intent = MultisigCancel {
            account_mode: "safe".to_owned(),
            threshold: 2,
            other_signatories: others,
            call: Some(transfer()),
            call_hash: None,
            timepoint,
        };
        let cx = BuildCx {
            view: &snapshot,
            origin: OriginView::Account(MEMBER),
            runtime,
            clock: &SystemClock,
            spec: MultisigCancel::SPEC,
        };
        let looked_up = intent.build(&cx).await?;
        let decoded = decode(&looked_up.call, runtime)?;
        assert_eq!(arg(&decoded, "call_hash")?, &json!(hash));
        let explicit = MultisigCancel {
            call_hash: Some(hash),
            ..intent
        };
        assert_eq!(
            looked_up.call.as_bytes(),
            explicit.build(&cx).await?.call.as_bytes()
        );
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[cfg(feature = "transfer")]
    #[tokio::test]
    async fn safe_groups_compose_the_safe_calls_from_their_safe_account() -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture(1_000).await?;
        let runtime = &snapshot.block().runtime;
        seed_pending_transfer(&chain, runtime, "safe")?;
        let others = vec![json!(OTHER)];
        let legacy = group_account(runtime, MEMBER, 2, &others, "legacy")?;
        let safe = group_account(runtime, MEMBER, 2, &others, "safe")?;
        assert_ne!(legacy, safe);
        let (expected, _) = rtao_primitives::multisig_account_id(
            &[MEMBER, OTHER],
            2,
            rtao_primitives::AccountMode::Safe,
        )?;
        assert_eq!(safe, expected);
        let execute = MultisigExecute {
            call_data: None,
            call_hash: None,
            call_spec_version: None,
            account_mode: "safe".to_owned(),
            threshold: 2,
            other_signatories: others.clone(),
            call: transfer(),
            timepoint: None,
        };
        let approve_later = MultisigApprove {
            call_data: None,
            call_hash: None,
            call_spec_version: None,
            account_mode: "safe".to_owned(),
            threshold: 2,
            other_signatories: others.clone(),
            call: transfer(),
            timepoint: Some(json!({"height":12,"index":3})),
        };
        let cancel = MultisigCancel {
            account_mode: "safe".to_owned(),
            threshold: 2,
            other_signatories: others.clone(),
            call: Some(transfer()),
            call_hash: Some(format!(
                "0x{}",
                hex::encode(CallBytes::decode(&transfer_bytes(), runtime)?.hash())
            )),
            timepoint: json!({"height":12,"index":3}),
        };
        let immediate = MultisigThreshold1 {
            account_mode: "safe".to_owned(),
            other_signatories: others.clone(),
            call: transfer(),
        };
        for (intent, function) in [
            (&execute as &dyn DynIntent, "as_multi_safe"),
            (&approve_later as &dyn DynIntent, "approve_as_multi_safe"),
            (&cancel as &dyn DynIntent, "cancel_as_multi_safe"),
            (&immediate as &dyn DynIntent, "as_multi_threshold_1_safe"),
        ] {
            let built = intent
                .build_dyn(&BuildCx {
                    view: &snapshot as &dyn DynView,
                    origin: OriginView::Account(MEMBER),
                    runtime,
                    clock: &SystemClock,
                    spec: intent.spec(),
                })
                .await?;
            let decoded = decode(&built.call, runtime)?;
            assert_eq!(decoded["call_function"], function, "{}", intent.spec().name);
            assert_eq!(
                arg(&decoded, "other_signatories")?,
                &json!([OTHER.to_string()])
            );
        }
        // An unknown mode is refused before anything is composed.
        let unknown = MultisigExecute {
            call_data: None,
            call_hash: None,
            call_spec_version: None,
            account_mode: "Safe".to_owned(),
            ..execute
        };
        assert_eq!(
            unknown.validate().expect_err("unknown mode").to_string(),
            "account_mode must be 'legacy' or 'safe'"
        );
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[cfg(feature = "transfer")]
    #[tokio::test]
    async fn raw_multisig_never_looks_up_pending_or_autofills_the_explicit_opening()
    -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture(1_000).await?;
        let runtime = &snapshot.block().runtime;
        let account = group_account(runtime, MEMBER, 2, &[json!(OTHER)], "legacy")?;
        let inner = CallBytes::decode(&transfer_bytes(), runtime)?;
        chain.mutate_state(|state|state.seed_python("Multisig","Multisigs",&[json!(account),json!(format!("0x{}",hex::encode(inner.hash())))],json!({"when":{"height":12,"index":3},"deposit":120,"depositor":MEMBER,"approvals":[MEMBER]})))?;
        let recorded = RecordingView::new(snapshot.clone());
        let intent = MultisigExecute {
            call_data: None,
            call_hash: None,
            call_spec_version: None,
            account_mode: "legacy".to_owned(),
            threshold: 2,
            other_signatories: vec![json!(OTHER)],
            call: transfer(),
            timepoint: None,
        };
        let built = intent
            .build(&BuildCx {
                view: &recorded,
                origin: OriginView::Account(MEMBER),
                runtime,
                clock: &SystemClock,
                spec: MultisigExecute::SPEC,
            })
            .await?;
        assert_eq!(
            arg(&decode(&built.call, runtime)?, "maybe_timepoint")?,
            &Value::Null
        );
        assert!(
            recorded
                .touches()
                .iter()
                .all(|touch| touch.pallet_or_api != "Multisig" || touch.item != "Multisigs")
        );
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[cfg(feature = "evm")]
    #[tokio::test]
    async fn raw_multisig_origin_default_resolves_to_composite_account() -> anyhow::Result<()> {
        let (_chain, client, snapshot) = fixture(1_000).await?;
        let runtime = &snapshot.block().runtime;
        let intent = MultisigThreshold1 {
            account_mode: "legacy".to_owned(),
            other_signatories: vec![json!(OTHER)],
            call: json!({"op":"evm_withdraw","amount_tao":"0.000000001"}),
        };
        let account = group_account(runtime, MEMBER, 1, &intent.other_signatories, "legacy")?;
        let built = intent
            .build(&BuildCx {
                view: &snapshot,
                origin: OriginView::Account(MEMBER),
                runtime,
                clock: &SystemClock,
                spec: MultisigThreshold1::SPEC,
            })
            .await?;
        let decoded = decode(&built.call, runtime)?;
        assert_eq!(
            arg(arg(&decoded, "call")?, "address")?,
            &json!(format!("0x{}", hex::encode(&account.0[..20])))
        );
        assert_eq!(intent.spend(), rtao_primitives::Spend::None);
        assert!(intent.touches_netuids().is_empty());
        client.close().await;
        Ok(())
    }

    #[cfg(feature = "transfer")]
    #[tokio::test]
    async fn raw_multisig_build_checks_the_approval_members_opening_deposit_only()
    -> anyhow::Result<()> {
        // v488: the build checks the opening deposit; the executor adds the
        // fees of the actual outer signer (`multisig_approvals`).
        for (free, when, accepted) in [
            (119, None, false),
            (120, None, true),
            (0, Some(json!({"height":12,"index":3})), true),
        ] {
            let (chain, client, snapshot) = fixture(free).await?;
            if when.is_some() {
                seed_pending_transfer(&chain, &snapshot.block().runtime, "legacy")?;
            }
            let intent = MultisigApprove {
                call_data: None,
                call_hash: None,
                call_spec_version: None,
                account_mode: "legacy".to_owned(),
                threshold: 2,
                other_signatories: vec![json!(OTHER)],
                call: transfer(),
                timepoint: when.clone(),
            };
            let result = intent
                .build(&BuildCx {
                    view: &snapshot,
                    origin: OriginView::Account(MEMBER),
                    runtime: &snapshot.block().runtime,
                    clock: &SystemClock,
                    spec: MultisigApprove::SPEC,
                })
                .await;
            if accepted {
                assert!(result.is_ok());
            } else {
                let IntentError::Chain(error) = result.expect_err("shortfall must refuse") else {
                    return Err(anyhow::anyhow!("expected funding error"));
                };
                assert_eq!(error.code, rtao_catalog::ErrorCode::InsufficientBalance);
                assert!(error.message.contains(&MEMBER.to_string()));
                assert!(error.message.contains("deposit plus the transaction fee"));
                assert!(
                    error
                        .remediation()
                        .starts_with(&format!("fund {MEMBER} with ≥"))
                );
            }
            let nonce_requests: Vec<_> = chain
                .requests()
                .into_iter()
                .filter(|request| {
                    matches!(
                        request.method.as_str(),
                        "system_accountNextIndex" | "account_nextIndex"
                    )
                })
                .collect();
            assert!(
                nonce_requests
                    .iter()
                    .all(|request| request.params[0] == MEMBER.to_string())
            );
            assert!(chain.mutate_state(|state| state.submissions.is_empty()));
            client.close().await;
        }
        Ok(())
    }

    #[cfg(feature = "transfer")]
    #[tokio::test]
    async fn raw_multisig_opening_warning_and_preflight_keep_base_policy() -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture(0).await?;
        let runtime = &snapshot.block().runtime;
        let call = rtao_runtime::calls::system::remark(vec![]).compose(runtime)?;
        let open = MultisigExecute {
            call_data: None,
            call_hash: None,
            call_spec_version: None,
            account_mode: "legacy".to_owned(),
            threshold: 2,
            other_signatories: vec![json!(OTHER)],
            call: transfer(),
            timepoint: None,
        };
        let later = MultisigExecute {
            call_data: None,
            call_hash: None,
            call_spec_version: None,
            timepoint: Some(json!({"height":12,"index":3})),
            ..open.clone()
        };
        for (intent, warnings) in [
            (
                &open as &dyn DynIntent,
                vec![format!(
                    "the opening approval reserves a τ0.00000012 multisig deposit the signer cannot cover: fund {MEMBER} with ≥ τ0.006 — the deposit is returned when the op executes"
                )],
            ),
            (&later as &dyn DynIntent, vec![]),
        ] {
            let preview = intent
                .preflight_dyn(&PreflightCx {
                    view: &snapshot as &dyn DynView,
                    runtime,
                    clock: &SystemClock,
                    spec: intent.spec(),
                    client: &client,
                    dispatch_origin: MEMBER,
                    fee_payer: OTHER,
                    call: &call,
                })
                .await?;
            assert_eq!(preview.effects, vec![intent.summary_dyn()]);
            assert_eq!(preview.warnings, warnings);
            assert!(preview.blocks.is_empty());
            assert!(preview.facts.is_empty());
            assert!(preview.required_free.is_none());
            assert!(preview.available_free.is_none());
            assert!(preview.estimated_fee.is_none());
        }
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[cfg(feature = "transfer")]
    #[tokio::test]
    async fn approve_at_threshold_warns_without_executing_or_changing_the_hash_only_call()
    -> anyhow::Result<()> {
        let third = AccountId([9; 32]);
        for (approvals, height, expected) in [
            (vec![OTHER], 12, false),
            (vec![OTHER, third], 12, true),
            (vec![OTHER, third], 13, false),
            (vec![MEMBER, OTHER], 12, false),
        ] {
            let (chain, client, snapshot) = fixture(1_000).await?;
            let runtime = &snapshot.block().runtime;
            let intent = MultisigApprove {
                call_data: None,
                call_hash: None,
                call_spec_version: None,
                account_mode: "legacy".to_owned(),
                threshold: 3,
                other_signatories: vec![json!(OTHER), json!(third)],
                call: transfer(),
                timepoint: Some(json!({"height":12,"index":3})),
            };
            let account = group_account(runtime, MEMBER, 3, &intent.other_signatories, "legacy")?;
            let inner = CallBytes::decode(&transfer_bytes(), runtime)?;
            let hash = format!("0x{}", hex::encode(inner.hash()));
            let seed = |height: u32| {
                chain.mutate_state(|state| {
                    state.seed_python(
                        "Multisig",
                        "Multisigs",
                        &[json!(account), json!(hash)],
                        json!({
                            "when": {"height": height, "index": 3},
                            "deposit": 130,
                            "depositor": OTHER,
                            "approvals": approvals
                        }),
                    )
                })
            };
            seed(12)?;
            let build = BuildCx {
                view: &snapshot,
                origin: OriginView::Account(MEMBER),
                runtime,
                clock: &SystemClock,
                spec: MultisigApprove::SPEC,
            };
            let before = intent.build(&build).await?;
            // A different opening may replace the operation before preflight.
            seed(height)?;
            let warnings = intent
                .warnings(&PreflightCx {
                    view: &snapshot,
                    runtime,
                    clock: &SystemClock,
                    spec: MultisigApprove::SPEC,
                    client: &client,
                    dispatch_origin: MEMBER,
                    fee_payer: MEMBER,
                    call: &before.call,
                })
                .await?;
            assert_eq!(
                warnings,
                if expected {
                    vec!["this approval cannot execute the call; send multisig_execute".to_owned()]
                } else {
                    vec![]
                }
            );
            if height == 12 {
                assert_eq!(before.call, intent.build(&build).await?.call);
            } else {
                assert!(intent.build(&build).await.is_err());
            }
            let decoded = decode(&before.call, runtime)?;
            assert_eq!(decoded["call_function"], "approve_as_multi");
            assert_eq!(
                arg(&decoded, "call_hash")?,
                &json!(format!("0x{}", hex::encode(inner.hash())))
            );
            assert!(chain.mutate_state(|state| state.submissions.is_empty()));
            client.close().await;
        }
        Ok(())
    }

    #[cfg(feature = "transfer")]
    #[tokio::test]
    async fn approval_warning_uses_exact_reviewed_hash_through_wrappers_without_child_rpc()
    -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture(1_000).await?;
        let runtime = &snapshot.block().runtime;
        let intent = MultisigApprove {
            call_data: None,
            call_hash: None,
            call_spec_version: None,
            account_mode: "legacy".to_owned(),
            threshold: 2,
            other_signatories: vec![json!(OTHER)],
            call: transfer(),
            timepoint: Some(json!({"height":12,"index":3})),
        };
        // Timed or randomized builds can produce a different hash on a later
        // build. The reviewed wire hash, not this recipe, identifies the state.
        let reviewed_hash = [0x9d; 32];
        assert_ne!(
            CallBytes::decode(&transfer_bytes(), runtime)?.hash(),
            reviewed_hash
        );
        let opening = timepoint(intent.timepoint.as_ref())?;
        let reviewed = multisig::approve_as_multi(
            2,
            vec![OTHER],
            opening.clone(),
            reviewed_hash,
            DynValue::new(rtao_core::codec::Value::record(vec![
                ("ref_time".into(), rtao_core::codec::Value::Uint(1)),
                ("proof_size".into(), rtao_core::codec::Value::Uint(2)),
            ])),
        )
        .compose(runtime)?;
        let account = group_account(runtime, MEMBER, 2, &intent.other_signatories, "legacy")?;
        chain.mutate_state(|state| state.seed_python(
            "Multisig", "Multisigs",
            &[json!(account), json!(format!("0x{}", hex::encode(reviewed_hash)))],
            json!({"when":{"height":12,"index":3},"deposit":120,"depositor":OTHER,"approvals":[OTHER]}),
        ))?;
        chain.mutate_state(|state| {
            state.set_handler("state_call", |_, _| {
                rtao_testkit::Reply::error(-32601, "child rebuild must not request RPC", None)
            });
        });
        let before = chain.requests().len();
        let sudo = rtao_runtime::calls::sudo::sudo(reviewed.clone()).compose(runtime)?;
        let batch =
            rtao_runtime::calls::utility::batch_all(vec![reviewed.clone()]).compose(runtime)?;
        let proxy = rtao_runtime::calls::proxy::proxy(
            DynValue::new(rtao_core::codec::Value::hex(&MEMBER.0)),
            None,
            reviewed.clone(),
        )
        .compose(runtime)?;
        for call in [&reviewed, &sudo, &batch, &proxy] {
            assert_eq!(
                intent
                    .warnings(&PreflightCx {
                        view: &snapshot,
                        runtime,
                        clock: &SystemClock,
                        spec: MultisigApprove::SPEC,
                        client: &client,
                        dispatch_origin: MEMBER,
                        fee_payer: MEMBER,
                        call,
                    })
                    .await?,
                ["this approval cannot execute the call; send multisig_execute"]
            );
        }
        assert!(
            chain
                .requests()
                .iter()
                .skip(before)
                .all(|request| request.method != "state_call")
        );
        let duplicate = rtao_runtime::calls::utility::batch_all(vec![reviewed.clone(), reviewed])
            .compose(runtime)?;
        assert_eq!(
            reviewed_approval_hash(&duplicate, runtime, 2, &[OTHER], &opening),
            None
        );
        assert_eq!(
            reviewed_approval_hash(&sudo, runtime, 3, &[OTHER], &opening),
            None
        );
        assert_eq!(
            reviewed_approval_hash(&sudo, runtime, 2, &[MEMBER], &opening),
            None
        );
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[cfg(feature = "transfer")]
    #[tokio::test]
    async fn null_timepoint_uses_opening_warnings_and_preserves_as_multi() -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture(1_000).await?;
        let runtime = &snapshot.block().runtime;
        let ordinary = MultisigApprove {
            call_data: None,
            call_hash: None,
            call_spec_version: None,
            account_mode: "legacy".to_owned(),
            threshold: 2,
            other_signatories: vec![json!(OTHER)],
            call: transfer(),
            timepoint: None,
        };
        let null = MultisigApprove {
            call_data: None,
            call_hash: None,
            call_spec_version: None,
            timepoint: Some(Value::Null),
            ..ordinary.clone()
        };
        let build = BuildCx {
            view: &snapshot,
            origin: OriginView::Account(MEMBER),
            runtime,
            clock: &SystemClock,
            spec: MultisigApprove::SPEC,
        };
        let call = null.build(&build).await?.call;
        assert_eq!(call, ordinary.build(&build).await?.call);
        assert_eq!(decode(&call, runtime)?["call_function"], "as_multi");
        let preflight = PreflightCx {
            view: &snapshot,
            runtime,
            clock: &SystemClock,
            spec: MultisigApprove::SPEC,
            client: &client,
            dispatch_origin: MEMBER,
            fee_payer: MEMBER,
            call: &call,
        };
        assert_eq!(
            null.warnings(&preflight).await?,
            ordinary.warnings(&preflight).await?
        );
        assert!(
            !null
                .warnings(&preflight)
                .await?
                .iter()
                .any(|warning| warning.contains("approve_as_multi"))
        );
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[cfg(feature = "transfer")]
    #[tokio::test(start_paused = true)]
    async fn stalled_approval_count_returns_a_warning_within_two_seconds() -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture(1_000).await?;
        let runtime = &snapshot.block().runtime;
        seed_pending_transfer(&chain, runtime, "legacy")?;
        let intent = MultisigApprove {
            call_data: None,
            call_hash: None,
            call_spec_version: None,
            account_mode: "legacy".to_owned(),
            threshold: 2,
            other_signatories: vec![json!(OTHER)],
            call: transfer(),
            timepoint: Some(json!({"height":12,"index":3})),
        };
        let call = intent
            .build(&BuildCx {
                view: &snapshot,
                origin: OriginView::Account(MEMBER),
                runtime,
                clock: &SystemClock,
                spec: MultisigApprove::SPEC,
            })
            .await?
            .call;
        chain.mutate_state(|state| {
            for method in ["state_getStorage", "state_queryStorageAt"] {
                state.set_handler(method, |_, _| rtao_testkit::Reply::silent());
            }
        });
        let started = tokio::time::Instant::now();
        let warnings = intent
            .warnings(&PreflightCx {
                view: &snapshot,
                runtime,
                clock: &SystemClock,
                spec: MultisigApprove::SPEC,
                client: &client,
                dispatch_origin: MEMBER,
                fee_payer: MEMBER,
                call: &call,
            })
            .await?;
        assert_eq!(warnings, [approval_count_unavailable()]);
        assert_eq!(started.elapsed(), std::time::Duration::from_secs(2));
        assert!(chain.requests().iter().any(|request| matches!(
            request.method.as_str(),
            "state_getStorage" | "state_queryStorageAt"
        )));
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[cfg(feature = "transfer")]
    #[tokio::test]
    async fn approval_count_read_failure_preserves_the_explicit_hash_only_approval()
    -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture(1_000).await?;
        let runtime = &snapshot.block().runtime;
        seed_pending_transfer(&chain, runtime, "legacy")?;
        let intent = MultisigApprove {
            call_data: None,
            call_hash: None,
            call_spec_version: None,
            account_mode: "legacy".to_owned(),
            threshold: 2,
            other_signatories: vec![json!(OTHER)],
            call: transfer(),
            timepoint: Some(json!({"height":12,"index":3})),
        };
        let build = BuildCx {
            view: &snapshot,
            origin: OriginView::Account(MEMBER),
            runtime,
            clock: &SystemClock,
            spec: MultisigApprove::SPEC,
        };
        let before = intent.build(&build).await?;
        chain.mutate_state(|state| {
            for method in ["state_getStorage", "state_queryStorageAt"] {
                state.set_handler(method, |_, _| {
                    rtao_testkit::Reply::error(-32601, "storage unavailable", None)
                });
            }
        });
        let warnings = intent
            .warnings(&PreflightCx {
                view: &snapshot,
                runtime,
                clock: &SystemClock,
                spec: MultisigApprove::SPEC,
                client: &client,
                dispatch_origin: MEMBER,
                fee_payer: MEMBER,
                call: &before.call,
            })
            .await?;
        assert_eq!(
            warnings,
            [
                "could not determine the multisig approval count; approve_as_multi cannot execute the call"
            ]
        );
        let decoded = decode(&before.call, runtime)?;
        assert_eq!(decoded["call_function"], "approve_as_multi");
        assert_eq!(
            arg(&decoded, "call_hash")?,
            &json!(format!(
                "0x{}",
                hex::encode(CallBytes::decode(&transfer_bytes(), runtime)?.hash())
            ))
        );
        // A warning lookup is advisory. A new approval needs a verified opening.
        assert!(intent.build(&build).await.is_err());
        assert!(chain.requests().iter().any(|request| matches!(
            request.method.as_str(),
            "state_getStorage" | "state_queryStorageAt"
        )));
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn raw_multisig_threshold_self_duplicate_and_error_order_refuse_before_signing()
    -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture(1_000).await?;
        let runtime = &snapshot.block().runtime;
        for (threshold,others,message) in [
            (1,vec![json!(OTHER)],"multisig threshold must be at least 2, got 1 (use multisig_threshold_1 for 1-of-N)".into()),
            (3,vec![json!(OTHER)],"multisig threshold 3 exceeds the signatory count 2 (signer plus other_signatories)".into()),
            (2,vec![json!(MEMBER)],format!("other_signatories must not include the signer's own account ({MEMBER}); list only the other members")),
        ] {
            let intent=MultisigApprove{ account_mode: "legacy".to_owned(),threshold,other_signatories:others,call:json!({}),timepoint:None,call_data:None,call_hash:None,call_spec_version:None};
            intent.validate()?;
            let error=intent.build(&BuildCx{view:&snapshot,origin:OriginView::Account(MEMBER),runtime,clock:&SystemClock,spec:MultisigApprove::SPEC}).await.expect_err("invalid group");
            assert_eq!(error.to_string(),message);
        }
        assert!(group_account(runtime, MEMBER, 1, &[], "legacy").is_err());
        // Python v488 normalizes members by account: repeated spellings of one
        // member are one signatory, never a second one or a refusal.
        let single = group_account(runtime, MEMBER, 1, &[json!(OTHER)], "legacy")?;
        for others in [
            vec![json!(OTHER), json!(OTHER)],
            vec![json!(OTHER), json!(OTHER.to_ss58(0))],
        ] {
            assert_eq!(
                group_account(runtime, MEMBER, 1, &others, "legacy")?,
                single
            );
        }
        // The signer listed again is still a duplicate member.
        assert!(group_account(runtime, MEMBER, 1, &[json!(MEMBER)], "legacy").is_err());
        let intent = MultisigExecute {
            call_data: None,
            call_hash: None,
            call_spec_version: None,
            account_mode: "legacy".to_owned(),
            threshold: 1,
            other_signatories: vec![json!(OTHER)],
            call: json!({}),
            timepoint: None,
        };
        assert_eq!(
            intent
                .build(&BuildCx {
                    view: &snapshot,
                    origin: OriginView::Account(MEMBER),
                    runtime,
                    clock: &SystemClock,
                    spec: MultisigExecute::SPEC
                })
                .await
                .expect_err("inner error precedes execute threshold validation")
                .to_string(),
            "multisig inner call needs an 'op' key"
        );
        assert_eq!(
            sorted_others(&[json!(AccountId([9; 32])), json!(OTHER), json!(OTHER)])?,
            vec![OTHER, AccountId([9; 32])]
        );
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn raw_multisig_rechecks_live_member_cap_before_nested_call_work() -> anyhow::Result<()> {
        let mut state = FakeState::try_default()?;
        state.seed_constant("Multisig", "MaxSignatories", json!(2))?;
        let chain = FakeChain::from_state(state);
        let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
        config.track_heads = false;
        config.runtime_cache_dir = None;
        config.config_store = None;
        let client = Client::from_rpc(RpcClient::new(chain.clone()), config).await?;
        let snapshot = client.at(BlockRef::Finalized).await?;
        let intent = MultisigThreshold1 {
            account_mode: "legacy".to_owned(),
            other_signatories: vec![json!(OTHER), json!(AccountId([9; 32]))],
            call: json!({}),
        };
        let requests = chain.requests().len();
        let error = intent
            .build(&BuildCx {
                view: &snapshot,
                origin: OriginView::Account(MEMBER),
                runtime: &snapshot.block().runtime,
                clock: &SystemClock,
                spec: MultisigThreshold1::SPEC,
            })
            .await
            .expect_err("cap rejects unusable account before nested op");
        assert!(error.to_string().contains("MaxSignatories (2)"));
        assert_eq!(chain.requests().len(), requests);
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[test]
    fn raw_multisig_timepoint_coercion_defaults_and_bounded_nested_inputs() -> anyhow::Result<()> {
        assert_eq!(
            timepoint(Some(&json!({"height":"0012","index":3,"unused":"extra"})))?,
            Some(MultisigTimepoint {
                height: 12,
                index: 3
            })
        );
        assert_eq!(
            timepoint(Some(&json!({"height":u32::MAX,"index":"4294967295"})))?,
            Some(MultisigTimepoint {
                height: u32::MAX,
                index: u32::MAX
            })
        );
        for value in [
            json!({}),
            json!({"height":1}),
            json!({"height":true,"index":false}),
            json!({"height":"١_٢","index":3}),
            json!({"height":"12","index":3.9}),
            json!({"height":12.0,"index":3}),
            json!({"height":12,"index":"+3"}),
            json!({"height":12,"index":" 3"}),
            json!({"height":12,"index":"4294967296"}),
            json!({"height":-1,"index":0}),
            json!({"height":4294967296u64,"index":0}),
            json!({"height":"12.0","index":0}),
            json!([]),
        ] {
            assert!(timepoint(Some(&value)).is_err());
        }
        let args = json!({"threshold":1,"other_signatories":[OTHER],"call":{}});
        let intent = crate::AnyIntent::from_tool("multisig_execute", args)?;
        assert_eq!(intent.to_json()["timepoint"], Value::Null);
        assert_eq!(
            intent.as_dyn().summary_dyn(),
            "multisig 1-of-2 execute None"
        );
        let malicious = json!({"$serde_json::private::RawValue":"{}"});
        for field in ["call", "other_signatories", "timepoint"] {
            let mut args =
                json!({"threshold":2,"other_signatories":[OTHER],"call":{},"timepoint":null});
            args[field] = if field == "other_signatories" {
                json!([malicious])
            } else {
                malicious.clone()
            };
            assert!(check_constructor_input(&args).is_err());
            assert!(crate::AnyIntent::from_tool("multisig_execute", args).is_err());
        }
        let mut deep = Value::Null;
        for _ in 0..128 {
            deep = json!([deep]);
        }
        assert!(check_inputs(&[json!(OTHER)], &deep, None).is_err());
        let invalid = MultisigThreshold1 {
            account_mode: "legacy".to_owned(),
            other_signatories: vec![json!(OTHER)],
            call: deep,
        };
        assert!(invalid.validate().is_err());
        assert_eq!(
            invalid.to_json(),
            json!({"op":"multisig_threshold_1","invalid_nested_input":true})
        );
        assert_eq!(
            invalid.summary(),
            "multisig (1-of-N) dispatch <invalid inner call>"
        );
        let cancel = json!({"threshold":2,"other_signatories":[OTHER],"call":{}});
        assert!(crate::AnyIntent::from_tool("multisig_cancel", cancel).is_err());
        for op in [
            "multisig_execute",
            "multisig_approve",
            "multisig_threshold_1",
        ] {
            let mut args = json!({"other_signatories":[OTHER],"call":{}});
            if op != "multisig_threshold_1" {
                args["threshold"] = json!(2);
            }
            assert!(crate::AnyIntent::from_tool(op, args.clone()).is_ok());
            args["unexpected"] = json!(true);
            assert!(crate::AnyIntent::from_tool(op, args).is_err());
        }
        Ok(())
    }

    #[cfg(feature = "root")]
    #[tokio::test]
    async fn raw_multisig_child_policy_propagates_and_root_children_gain_sudo() -> anyhow::Result<()>
    {
        let (_chain, client, snapshot) = fixture(1_000).await?;
        let runtime = &snapshot.block().runtime;
        let intent = MultisigThreshold1 {
            account_mode: "legacy".to_owned(),
            other_signatories: vec![json!(OTHER)],
            call: json!({"op":"set_subnet_emission_enabled","netuids":[3],"enabled":true}),
        };
        let built = intent
            .build(&BuildCx {
                view: &snapshot,
                origin: OriginView::Account(MEMBER),
                runtime,
                clock: &SystemClock,
                spec: MultisigThreshold1::SPEC,
            })
            .await?;
        let decoded = runtime
            .core()
            .decode_spec(
                &rtao_core::runtime::TypeSpec::Call,
                built.call.as_bytes(),
                true,
            )
            .map_err(rtao_core::CoreError::from)?;
        let decoded = rtao_core::codec::value::to_corpus_json(&decoded);
        let inner = decoded["call_args"]
            .as_array()
            .and_then(|args| args.iter().find(|arg| arg["name"] == "call"))
            .map(|arg| &arg["value"])
            .ok_or_else(|| anyhow::anyhow!("missing inner"))?;
        // The inner call is composed as the multisig's direct submission
        // would be, so a root operation gains its Sudo.sudo wrapper.
        assert_eq!(inner["call_module"], "Sudo");
        assert_eq!(inner["call_function"], "sudo");
        let inner = &inner["call_args"][0]["value"];
        assert_eq!(inner["call_module"], "AdminUtils");
        assert_eq!(inner["call_function"], "sudo_set_subnet_emission_enabled");
        assert_eq!(intent.spend(), rtao_primitives::Spend::None);
        assert_eq!(intent.touches_netuids().as_slice(), &[NetUid(3)]);
        assert!(!intent.affects_all_subnets());
        assert!(built.extras.is_empty());
        client.close().await;
        Ok(())
    }

    #[cfg(feature = "transfer")]
    #[tokio::test]
    async fn raw_multisig_build_probes_only_the_inner_weight_and_leaves_fees_to_the_executor()
    -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture(0).await?;
        let runtime = &snapshot.block().runtime;
        seed_pending_transfer(&chain, runtime, "legacy")?;
        let info = rtao_core::codec::Value::record(vec![
            (
                "weight".into(),
                rtao_core::codec::Value::record(vec![
                    ("ref_time".into(), rtao_core::codec::Value::Uint(1)),
                    ("proof_size".into(), rtao_core::codec::Value::Uint(2)),
                ]),
            ),
            (
                "class".into(),
                rtao_core::codec::Value::Str("Normal".into()),
            ),
            ("partial_fee".into(), rtao_core::codec::Value::Uint(7)),
        ]);
        let method = rtao_core::ops::runtime_api::runtime_api_method(
            runtime.core(),
            "TransactionPaymentApi",
            "query_info",
        )?;
        let encoded = runtime
            .core()
            .encode_spec(&rtao_core::runtime::TypeSpec::Id(method.output), &info)
            .map_err(rtao_core::CoreError::from)?;
        chain.mutate_state(|state| {
            state.queue_reply(
                "state_call",
                rtao_testkit::Reply::result(json!(format!("0x{}", hex::encode(encoded)))),
            );
            state.queue_reply(
                "state_call",
                rtao_testkit::Reply::error(-32603, "fee estimate unavailable", None),
            );
        });
        let intent = MultisigApprove {
            call_data: None,
            call_hash: None,
            call_spec_version: None,
            account_mode: "legacy".to_owned(),
            threshold: 2,
            other_signatories: vec![json!(OTHER)],
            call: transfer(),
            timepoint: Some(json!({"height":12,"index":3})),
        };
        // Connection setup also calls Metadata_metadata_at_version. Count
        // only this build's business probes, keeping their order observable.
        let before = chain.requests().len();
        let recorded = RecordingView::new(snapshot.clone());
        let built = intent
            .build(&BuildCx {
                view: &recorded,
                origin: OriginView::Account(MEMBER),
                runtime,
                clock: &SystemClock,
                spec: MultisigApprove::SPEC,
            })
            .await?;
        assert_eq!(
            arg(&decode(&built.call, runtime)?, "max_weight")?,
            &json!({"ref_time":1,"proof_size":2})
        );
        let requests = chain.requests();
        let probes: Vec<_> = requests[before..]
            .iter()
            .filter(|request| {
                request.method == "state_call"
                    && request.params[0] == "TransactionPaymentApi_query_info"
            })
            .collect();
        assert_eq!(probes.len(), 1);
        // Python requires the inner call's dispatch weight; v488 leaves the
        // outer approval's fee to the executor's reserve check.
        let inner_bytes = transfer_bytes();
        for (probe, call) in probes.into_iter().zip([inner_bytes.as_slice()]) {
            let bytes = hex::decode(
                probe.params[1]
                    .as_str()
                    .and_then(|value| value.strip_prefix("0x"))
                    .ok_or_else(|| anyhow::anyhow!("fee probe omitted hexadecimal input"))?,
            )?;
            let length_at = bytes
                .len()
                .checked_sub(4)
                .ok_or_else(|| anyhow::anyhow!("fee probe omitted extrinsic length"))?;
            let (extrinsic, length) = bytes.split_at(length_at);
            assert_eq!(length, u32::try_from(extrinsic.len())?.to_le_bytes());
            assert!(extrinsic.ends_with(call));
            assert_eq!(probe.params[2], Value::Null);
        }
        // The failed outer fee estimate skips the funding check even with
        // an empty signatory balance; it must not query System.Account.
        assert!(
            recorded
                .touches()
                .iter()
                .all(|touch| { touch.pallet_or_api != "System" || touch.item != "Account" })
        );
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }
}
