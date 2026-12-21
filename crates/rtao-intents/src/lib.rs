// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/registry.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
//! Bittensor transaction intents.

#![deny(missing_docs)]
#![doc = include_str!("../README.md")]
#![cfg_attr(docsrs, feature(doc_cfg))]

mod account_modes;
mod arguments;
#[cfg(any(
    feature = "batch",
    feature = "crowdloan",
    feature = "multisig",
    feature = "proxy"
))]
mod nested_json;
mod registry;
#[cfg(any(feature = "collateral", feature = "lock", feature = "staking"))]
mod stake_availability;
/// Python's mapping-or-list weight input carrier.
pub use arguments::WeightsArg;
pub use registry::executor;

/// Interfaces and dispatch generated from the immutable Python catalog.
pub mod generated;
pub use generated::*;

/// Feature-scoped parser injected into [`rtao_tx::Executor`].
#[derive(Clone, Copy, Debug, Default)]
#[doc(alias = "bittensor.intents.registry.build")]
pub struct Registry;

impl rtao_tx::IntentRegistry for Registry {
    fn from_tool(
        &self,
        op: &str,
        args: serde_json::Value,
    ) -> Result<Box<dyn rtao_tx::DynIntent>, rtao_tx::IntentError> {
        Ok(AnyIntent::from_tool(op, args)?.into_dyn())
    }
}

#[cfg(feature = "gamma")]
#[cfg_attr(docsrs, doc(cfg(feature = "gamma")))]
pub mod gamma;
#[cfg(feature = "limit_orders")]
#[cfg_attr(docsrs, doc(cfg(feature = "limit_orders")))]
pub mod limit_orders;
#[cfg(feature = "serving")]
#[cfg_attr(docsrs, doc(cfg(feature = "serving")))]
pub mod serving;
#[cfg(feature = "transfer")]
#[cfg_attr(docsrs, doc(cfg(feature = "transfer")))]
pub mod transfer;

#[cfg(feature = "weights")]
#[cfg_attr(docsrs, doc(cfg(feature = "weights")))]
pub mod weights;

#[cfg(feature = "hyperparameters")]
#[cfg_attr(docsrs, doc(cfg(feature = "hyperparameters")))]
pub mod hyperparameters;

#[cfg(feature = "pow")]
#[cfg_attr(docsrs, doc(cfg(feature = "pow")))]
pub mod pow;

#[cfg(feature = "association")]
#[cfg_attr(docsrs, doc(cfg(feature = "association")))]
pub mod association;
#[cfg(feature = "batch")]
#[cfg_attr(docsrs, doc(cfg(feature = "batch")))]
pub mod batch;
#[cfg(feature = "children")]
#[cfg_attr(docsrs, doc(cfg(feature = "children")))]
pub mod children;
#[cfg(feature = "coldkey")]
#[cfg_attr(docsrs, doc(cfg(feature = "coldkey")))]
pub mod coldkey;
#[cfg(feature = "collateral")]
#[cfg_attr(docsrs, doc(cfg(feature = "collateral")))]
pub mod collateral;
#[cfg(feature = "commitments")]
#[cfg_attr(docsrs, doc(cfg(feature = "commitments")))]
pub mod commitments;
#[cfg(feature = "crowdloan")]
#[cfg_attr(docsrs, doc(cfg(feature = "crowdloan")))]
pub mod crowdloan;
#[cfg(feature = "emission_weights")]
#[cfg_attr(docsrs, doc(cfg(feature = "emission_weights")))]
pub mod emission_weights;
#[cfg(feature = "evm")]
#[cfg_attr(docsrs, doc(cfg(feature = "evm")))]
pub mod evm;
#[cfg(feature = "governance")]
#[cfg_attr(docsrs, doc(cfg(feature = "governance")))]
pub mod governance;
#[cfg(feature = "identity")]
#[cfg_attr(docsrs, doc(cfg(feature = "identity")))]
pub mod identity;
#[cfg(feature = "identity")]
mod identity_account;
#[cfg(feature = "leasing")]
#[cfg_attr(docsrs, doc(cfg(feature = "leasing")))]
pub mod leasing;
#[cfg(feature = "lending")]
mod lending_open;
#[cfg(feature = "lending")]
mod lending_open_long;
#[cfg(feature = "lending")]
mod lending_open_short;
#[cfg(feature = "lending_admin")]
mod lending_parameters;
#[cfg(feature = "lending")]
mod lending_trades;
#[cfg(feature = "lock")]
#[cfg_attr(docsrs, doc(cfg(feature = "lock")))]
pub mod lock;
#[cfg(feature = "multisig")]
#[cfg_attr(docsrs, doc(cfg(feature = "multisig")))]
pub mod multisig;
#[cfg(feature = "multisig")]
#[cfg_attr(docsrs, doc(cfg(feature = "multisig")))]
pub mod multisig_adapter;
#[cfg(feature = "multisig")]
#[cfg_attr(docsrs, doc(cfg(feature = "multisig")))]
pub use multisig_adapter::{MultisigAdapter, MultisigContinuation, MultisigThreshold1Adapter};
#[cfg(feature = "proxy")]
mod protected;
#[cfg(feature = "proxy")]
#[cfg_attr(docsrs, doc(cfg(feature = "proxy")))]
pub mod proxy;
#[cfg(feature = "registration")]
#[cfg_attr(docsrs, doc(cfg(feature = "registration")))]
pub mod registration;
#[cfg(any(feature = "batch", feature = "multisig", feature = "crowdloan"))]
mod registration_policy;
#[cfg(feature = "registration")]
mod registration_pow;
#[cfg(feature = "registration")]
mod registration_swap;
#[cfg(feature = "remark")]
mod remark_intent;
#[cfg(feature = "root")]
#[cfg_attr(docsrs, doc(cfg(feature = "root")))]
pub mod root;
#[cfg(any(feature = "registration", feature = "staking"))]
#[cfg_attr(docsrs, doc(cfg(any(feature = "registration", feature = "staking"))))]
pub mod root_claim;
#[cfg(feature = "staking")]
mod staking_baskets;
#[cfg(feature = "governance")]
mod staking_burn;
#[cfg(feature = "staking")]
#[cfg_attr(docsrs, doc(cfg(feature = "staking")))]
pub mod staking_claims;
#[cfg(feature = "staking")]
#[cfg_attr(docsrs, doc(cfg(feature = "staking")))]
pub mod staking_trades;

// The generated records contain only infallibly serializable primitive values.
#[allow(clippy::expect_used)]
#[cfg(any(
    feature = "association",
    feature = "batch",
    feature = "children",
    feature = "coldkey",
    feature = "collateral",
    feature = "commitments",
    feature = "crowdloan",
    feature = "emission_weights",
    feature = "evm",
    feature = "gamma",
    feature = "governance",
    feature = "hyperparameters",
    feature = "identity",
    feature = "leasing",
    feature = "lending",
    feature = "lending_admin",
    feature = "limit_orders",
    feature = "lock",
    feature = "multisig",
    feature = "proxy",
    feature = "registration",
    feature = "remark",
    feature = "root",
    feature = "serving",
    feature = "staking",
    feature = "transfer",
    feature = "weights"
))]
fn args_with_op(op: &str, intent: &impl serde::Serialize) -> serde_json::Value {
    let fields = serde_json::to_value(intent).expect("generated intent fields serialize");
    let mut result = serde_json::Map::new();
    result.insert("op".into(), serde_json::Value::String(op.into()));
    if let serde_json::Value::Object(fields) = fields {
        result.extend(fields);
    }
    serde_json::Value::Object(result)
}

#[cfg(any(feature = "transfer", feature = "proxy"))]
fn account_argument(account: rtao_primitives::AccountId) -> rtao_core::DynValue {
    rtao_core::DynValue::new(rtao_core::codec::Value::Bytes(account.0.to_vec()))
}

#[cfg(test)]
mod tests;

#[cfg(any(feature = "gamma", feature = "lending"))]
fn intent_read_error(error: rtao_reads::ReadError) -> rtao_tx::IntentError {
    use rtao_tx::{ChainError, IntentError};

    match error {
        rtao_reads::ReadError::Client(error) => IntentError::Client(error),
        rtao_reads::ReadError::Chain { name, message } => {
            IntentError::Chain(ChainError::new(message, name))
        }
        rtao_reads::ReadError::ModuleDispatch {
            pallet,
            name,
            message,
        } => IntentError::Chain(ChainError::new(message, Some(name)).with_pallet(Some(pallet))),
        error => IntentError::Chain(ChainError::with_code(error.to_string(), None, error.code())),
    }
}
