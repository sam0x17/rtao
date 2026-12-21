// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/registration.py @ e51a5410a594c9e9db91ea3cac66c093e0c832ce (Apache-2.0); modified by rtao.
//! Registration policy shared by transaction composition and deferred calls.

#[cfg(any(feature = "batch", feature = "multisig", feature = "proxy"))]
use rtao_tx::IntentError;
use serde_json::Value;

// A previously announced proxy call may still need to be reconstructed from
// its original intent when the saved call bytes are unavailable.
#[cfg(feature = "proxy")]
tokio::task_local! {
    pub(crate) static ANNOUNCED_REPLAY: ();
}

pub(crate) fn has_burned_registration(spec: &Value, implicit_only: bool) -> bool {
    match spec.get("op").and_then(Value::as_str) {
        Some("burned_register") => {
            !implicit_only || spec.get("max_burn_tao").is_none_or(Value::is_null)
        }
        Some("batch") => spec
            .get("intents")
            .and_then(Value::as_array)
            .is_some_and(|items| {
                items
                    .iter()
                    .any(|item| has_burned_registration(item, implicit_only))
            }),
        Some("multisig_execute" | "multisig_threshold_1" | "multisig_approve") => spec
            .get("call")
            .is_some_and(|call| has_burned_registration(call, implicit_only)),
        _ => false,
    }
}

#[cfg(any(feature = "batch", feature = "multisig", feature = "proxy"))]
pub(crate) fn require_explicit_burn_limits(specs: &[Value]) -> Result<(), IntentError> {
    #[cfg(feature = "proxy")]
    if ANNOUNCED_REPLAY.try_with(|_| ()).is_ok() {
        return Ok(());
    }
    if !rtao_tx::pinned::is_active() && specs.iter().any(|spec| has_burned_registration(spec, true))
    {
        return Err(IntentError::validation(
            "this burned registration requires an explicit max_burn_tao",
        ));
    }
    Ok(())
}
