// Derived from RaoFoundation/subtensor sdk/python/bittensor/result.py @ e51a5410a594c9e9db91ea3cac66c093e0c832ce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/_substrate.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
//! Typed views of Python result data and JSON-compatible submission results.

use crate::{ChainError, IntentError};
use rtao_client::{EventRecord, ExtrinsicReport, Inclusion};
use rtao_primitives::{AccountId, Balance, H256, NetUid, Tao};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

const SUBMISSION_OUTCOME_UNKNOWN: &str = "submission_outcome_unknown";
const OUTCOME_UNKNOWN_HELP: &str = "the outcome is unknown and the transaction may still land; check the account or an explorer before resubmitting";

/// Typed interpretation of the unchanged operation-specific data map.
pub trait IntentOutput: Send + Sync + 'static + Sized {
    /// Decode only this output's fields, preserving the original data separately.
    fn from_data(data: &Map<String, Value>) -> Result<Self, IntentError>;
}
impl IntentOutput for () {
    fn from_data(_: &Map<String, Value>) -> Result<Self, IntentError> {
        Ok(())
    }
}

/// Result of weight submission or commitment.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeightsSubmitted {
    /// Drand reveal round for a timelocked commitment.
    pub reveal_round: Option<u64>,
}
/// Resolved subnet registration details, absent for failed or nonwaiting results.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubnetRegistered {
    /// Newly registered subnet.
    pub netuid: Option<NetUid>,
    /// Registration mode supplied by Python's completion path.
    #[serde(rename = "registration_mode", alias = "mode")]
    pub mode: Option<String>,
    /// Height at which registration completed.
    pub registered_at_block: Option<u64>,
}
/// A newly created pure proxy.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PureCreated {
    /// Derived proxy account.
    #[serde(rename = "pure_proxy", alias = "pure")]
    pub pure: Option<AccountId>,
    /// Account which created it.
    pub spawner: Option<AccountId>,
    /// Creation height.
    pub height: Option<u64>,
    /// Extrinsic position at creation.
    pub ext_index: Option<u32>,
}
/// Pinned multisig call identity and bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MultisigCall {
    /// Hash agreed by the signatories.
    pub call_hash: Option<H256>,
    /// Exact first-approval call bytes.
    pub call_data: Option<Vec<u8>>,
}
macro_rules! output {($($ty:ty),+)=>{$(impl IntentOutput for $ty {fn from_data(data:&Map<String,Value>)->Result<Self,IntentError> {serde_json::from_value(Value::Object(data.clone())).map_err(IntentError::from)}})+};}
output!(WeightsSubmitted, SubnetRegistered, PureCreated);
impl IntentOutput for MultisigCall {
    fn from_data(data: &Map<String, Value>) -> Result<Self, IntentError> {
        let call_hash = data
            .get("multisig_call_hash")
            .or_else(|| data.get("call_hash"))
            .filter(|value| !value.is_null())
            .map(|value| {
                if let Some(text) = value.as_str() {
                    let bytes = hex::decode(text.strip_prefix("0x").unwrap_or(text))
                        .map_err(|error| IntentError::Validation(error.to_string()))?;
                    let bytes = bytes.try_into().map_err(|_: Vec<u8>| {
                        IntentError::Validation("multisig call hash must contain 32 bytes".into())
                    })?;
                    Ok(H256(bytes))
                } else {
                    serde_json::from_value(value.clone()).map_err(IntentError::from)
                }
            })
            .transpose()?;
        let call_data = data
            .get("multisig_call_data")
            .or_else(|| data.get("call_data"))
            .filter(|value| !value.is_null())
            .map(|value| {
                let text = value.as_str().ok_or_else(|| {
                    IntentError::Validation("multisig call_data is not hexadecimal text".into())
                })?;
                hex::decode(text.strip_prefix("0x").unwrap_or(text))
                    .map_err(|error| IntentError::Validation(error.to_string()))
            })
            .transpose()?;
        Ok(Self {
            call_hash,
            call_data,
        })
    }
}

/// A resolved transaction outcome, including the original Python data map.
#[derive(Clone, Debug)]
pub struct ExtrinsicResult<O = ()> {
    /// Dispatch success or pool acceptance before dispatch.
    pub success: bool,
    /// Human-readable outcome.
    pub message: String,
    /// Extrinsic identity retained by this receipt for native recovery.
    /// A resolved shield result identifies its inner extrinsic; an unresolved
    /// result retains the attempted identity. This is not always the author-RPC
    /// carrier hash. Canonical Python-compatible JSON omits this field.
    pub extrinsic_hash: Option<H256>,
    /// Inclusion block when known.
    pub block_hash: Option<H256>,
    /// Explorer-style block and position identity.
    pub extrinsic_id: Option<String>,
    /// Public-network explorer URL.
    pub explorer_url: Option<String>,
    /// Actual fee in checked native TAO.
    pub fee: Option<Balance<Tao>>,
    /// Decoded receipt events, including failed dispatch and nested execution.
    ///
    /// Native multisig/recovery checks inspect these on failed receipts too,
    /// as Python's results also keep them. JSON output omits events (D-023).
    pub events: Vec<EventRecord>,
    /// Python-shaped classified chain failure.
    pub error: Option<ChainError>,
    /// Operation-specific data, including any Python submission outcome marker.
    pub data: Map<String, Value>,
    /// Typed view decoded from the same data.
    pub output: O,
    /// Observed pool/inclusion/finality state.
    pub inclusion: Inclusion,
    /// Unknown transmitted fate, distinguished from a definite rejection.
    pub fate_unknown: Option<H256>,
}
impl ExtrinsicResult {
    pub(crate) fn from_report(
        report: ExtrinsicReport,
        network: &str,
        data: Map<String, Value>,
    ) -> Self {
        let error = report.error.as_ref().map(|error| {
            ChainError::new(report.message.clone(), Some(error.name.clone()))
                .with_pallet(error.pallet.clone())
        });
        let explorer_url = report.extrinsic_id.as_ref().and_then(|id| {
            rtao_catalog::py::EXPLORER_EXTRINSIC_URLS
                .iter()
                .find(|(name, _)| *name == network)
                .map(|(_, template)| template.replace("{id}", id))
        });
        Self {
            success: report.success,
            message: report.message,
            extrinsic_hash: Some(report.hash),
            block_hash: report.block_hash,
            extrinsic_id: report.extrinsic_id,
            explorer_url,
            // Python v488 `_result_from_report`: an included receipt keeps its
            // known fee, success or failure, and an unknown one stays unknown.
            fee: report.fee.map(|fee| Balance::<Tao>::from_rao(fee.0)),
            events: report.events,
            error,
            data: if report.success { data } else { Map::new() },
            output: (),
            inclusion: report.inclusion,
            fate_unknown: None,
        }
    }
    pub(crate) fn rejected(error: ChainError, fate_unknown: Option<H256>) -> Self {
        let mut data = Map::new();
        if fate_unknown.is_some() {
            data.insert(SUBMISSION_OUTCOME_UNKNOWN.into(), Value::Bool(true));
        }
        Self {
            success: false,
            message: error.message.clone(),
            extrinsic_hash: fate_unknown,
            block_hash: None,
            extrinsic_id: None,
            explorer_url: None,
            fee: None,
            events: Vec::new(),
            error: Some(error),
            data,
            output: (),
            inclusion: Inclusion::Unobserved,
            fate_unknown,
        }
    }
    /// Decode the typed output from the unchanged data map.
    pub fn with_output<O: IntentOutput>(self) -> Result<ExtrinsicResult<O>, IntentError> {
        let output = O::from_data(&self.data)?;
        Ok(ExtrinsicResult {
            success: self.success,
            message: self.message,
            extrinsic_hash: self.extrinsic_hash,
            block_hash: self.block_hash,
            extrinsic_id: self.extrinsic_id,
            explorer_url: self.explorer_url,
            fee: self.fee,
            events: self.events,
            error: self.error,
            data: self.data,
            output,
            inclusion: self.inclusion,
            fate_unknown: self.fate_unknown,
        })
    }
}
impl<O> ExtrinsicResult<O> {
    /// Raise the attached chain error when execution failed.
    pub fn raise_for_failure(self) -> Result<Self, ChainError> {
        if self.success {
            Ok(self)
        } else {
            Err(self.error.clone().unwrap_or_else(|| {
                ChainError::new(
                    if self.message.is_empty() {
                        "Extrinsic failed.".into()
                    } else {
                        self.message.clone()
                    },
                    None,
                )
            }))
        }
    }
    /// Guidance when the submission may still land, even if its hash is unavailable.
    pub fn outcome_unknown_remediation(&self) -> Option<&'static str> {
        ((self.fate_unknown.is_some() && !self.success)
            || self.data.get(SUBMISSION_OUTCOME_UNKNOWN) == Some(&Value::Bool(true)))
        .then_some(OUTCOME_UNKNOWN_HELP)
    }

    /// Match Python's to_dict field-presence and float-TAO conventions.
    pub fn to_json(&self) -> Value {
        let mut payload = Map::from_iter([
            ("success".into(), json!(self.success)),
            ("message".into(), json!(self.message)),
        ]);
        if let Some(hash) = self.block_hash {
            payload.insert(
                "block_hash".into(),
                json!(format!("0x{}", hex::encode(hash.0))),
            );
        }
        if let Some(id) = self.extrinsic_id.as_ref().filter(|id| !id.is_empty()) {
            payload.insert("extrinsic_id".into(), json!(id));
        }
        if let Some(url) = self.explorer_url.as_ref().filter(|url| !url.is_empty()) {
            payload.insert("explorer_url".into(), json!(url));
        }
        if let Some(fee) = self.fee {
            payload.insert("fee_tao".into(), tao_json(fee));
        }
        let unknown_help = self.outcome_unknown_remediation();
        if let Some(error) = &self.error {
            let mut diagnostic = error.to_json();
            if let Some(help) = unknown_help {
                diagnostic["remediation"] = json!(help);
            }
            payload.insert("error".into(), diagnostic);
        }
        let mut data = self.data.clone();
        if unknown_help.is_some() {
            data.insert(SUBMISSION_OUTCOME_UNKNOWN.into(), Value::Bool(true));
        }
        if !data.is_empty() {
            payload.insert("data".into(), Value::Object(data));
        }
        Value::Object(payload)
    }
}
pub(crate) fn tao_json(balance: Balance<Tao>) -> Value {
    json!(rtao_primitives::pyfmt::rao_to_f64(balance.rao()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Python v488 `test_included_receipt_retains_known_fee_and_events`.
    #[test]
    fn included_receipts_keep_a_known_fee_and_an_unknown_one_stays_unknown() {
        for success in [false, true] {
            for fee in [None, Some(0), Some(1_320_116)] {
                let report = ExtrinsicReport {
                    hash: H256([1; 32]),
                    success,
                    message: "Success".into(),
                    inclusion: Inclusion::InBlock,
                    block_hash: Some(H256([2; 32])),
                    block_number: Some(26),
                    extrinsic_index: Some(7),
                    extrinsic_id: Some("26-0007".into()),
                    fee: fee.map(rtao_primitives::TaoBalance),
                    weight: rtao_core::DynValue::new(rtao_core::codec::Value::Null),
                    events: Vec::new(),
                    error: (!success).then(|| rtao_core::ops::dispatch_error::DispatchErrorInfo {
                        kind: rtao_core::ops::dispatch_error::DispatchErrorKind::Module,
                        pallet: Some("Lending".into()),
                        name: "InsufficientBalance".into(),
                        docs: rtao_core::codec::Value::str("Lending fixture"),
                    }),
                    shield: None,
                };
                let result = ExtrinsicResult::from_report(report, "finney", Map::new());
                assert_eq!(result.success, success);
                assert_eq!(result.extrinsic_id.as_deref(), Some("26-0007"));
                assert_eq!(result.fee.map(|fee| fee.rao()), fee);
                if let Some(error) = &result.error {
                    assert_eq!(error.pallet(), Some("Lending"));
                    assert_eq!(result.to_json()["error"]["guide"]["code"], "LEND-E012");
                    assert!(result.to_json()["error"].get("pallet").is_none());
                }
            }
        }
    }
    #[test]
    fn typed_outputs_read_python_keys_and_preserve_extra_data() -> Result<(), IntentError> {
        let data = Map::from_iter([
            ("registration_mode".into(), json!("after_deregistration")),
            ("netuid".into(), json!(42)),
            ("registered_at_block".into(), json!(100)),
            ("queued_at_block".into(), json!(90)),
        ]);
        let typed = SubnetRegistered::from_data(&data)?;
        assert_eq!(typed.mode.as_deref(), Some("after_deregistration"));
        assert_eq!(typed.netuid, Some(NetUid(42)));
        assert_eq!(typed.registered_at_block, Some(100));
        let pure = AccountId([1; 32]);
        let typed = PureCreated::from_data(&Map::from_iter([("pure_proxy".into(), json!(pure))]))?;
        assert_eq!(typed.pure, Some(pure));
        assert_eq!(
            WeightsSubmitted::from_data(&Map::new())?,
            WeightsSubmitted::default()
        );
        assert_eq!(
            SubnetRegistered::from_data(&Map::new())?,
            SubnetRegistered::default()
        );
        assert_eq!(PureCreated::from_data(&Map::new())?, PureCreated::default());
        Ok(())
    }
    #[test]
    fn rejected_result_has_only_python_failure_fields_and_retains_native_fate() {
        let failure = ChainError::new("The author response was lost.", Some("Future".into()));
        let definite = ExtrinsicResult::rejected(failure.clone(), None);
        let expected = json!({"success":false,"message":failure.message,"error":failure.to_json()});
        assert_eq!(definite.to_json(), expected);

        let hash = H256([3; 32]);
        let uncertain = ExtrinsicResult::rejected(failure.clone(), Some(hash));
        assert_eq!(uncertain.inclusion, Inclusion::Unobserved);
        assert_eq!(uncertain.fate_unknown, Some(hash));
        let mut expected_uncertain = expected;
        expected_uncertain["error"]["remediation"] = json!(OUTCOME_UNKNOWN_HELP);
        expected_uncertain["data"] = json!({"submission_outcome_unknown":true});
        assert_eq!(
            uncertain.data[SUBMISSION_OUTCOME_UNKNOWN],
            Value::Bool(true)
        );
        assert_eq!(uncertain.to_json(), expected_uncertain);
        assert_eq!(uncertain.raise_for_failure().err(), Some(failure));
    }
    #[test]
    fn multisig_hex_is_checked_without_erasing_original_fields() -> Result<(), IntentError> {
        let data = Map::from_iter([
            ("call_data".into(), json!("0x000102")),
            ("unrelated".into(), json!(9)),
        ]);
        assert_eq!(
            MultisigCall::from_data(&data)?.call_data,
            Some(vec![0, 1, 2])
        );
        assert_eq!(data["unrelated"], json!(9));
        assert!(
            MultisigCall::from_data(&Map::from_iter([("call_data".into(), json!("0x0"))])).is_err()
        );
        Ok(())
    }
    #[test]
    fn multisig_output_reads_python_extras_before_legacy_native_aliases() -> Result<(), IntentError>
    {
        let hash = H256([7; 32]);
        let data = Map::from_iter([
            (
                "multisig_call_hash".into(),
                json!(format!("0x{}", hex::encode(hash.0))),
            ),
            ("multisig_call_data".into(), json!("0x000102")),
            ("call_hash".into(), json!(H256([8; 32]))),
            ("call_data".into(), json!("0xff")),
        ]);
        assert_eq!(
            MultisigCall::from_data(&data)?,
            MultisigCall {
                call_hash: Some(hash),
                call_data: Some(vec![0, 1, 2]),
            }
        );
        assert_eq!(data["multisig_call_data"], "0x000102");
        for value in [json!("0x0"), json!(7)] {
            assert!(
                MultisigCall::from_data(&Map::from_iter([
                    ("multisig_call_data".into(), value),
                    ("call_data".into(), json!("0x00")),
                ]))
                .is_err()
            );
        }
        assert!(
            MultisigCall::from_data(&Map::from_iter([(
                "multisig_call_hash".into(),
                json!("0x01"),
            )]))
            .is_err()
        );
        Ok(())
    }
    #[test]
    fn json_tao_conversion_preserves_correct_rounding_through_native_maximum() {
        for (rao, bits) in [
            (9_007_199_254_740_995, 0x4161_2e0b_e826_d696_u64),
            (u64::MAX, 0x4211_2e0b_e826_d695),
        ] {
            assert_eq!(
                tao_json(Balance::from_rao(rao)).as_f64().map(f64::to_bits),
                Some(bits)
            );
        }
    }
}
