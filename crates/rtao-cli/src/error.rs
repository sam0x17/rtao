// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/context.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
//! CLI failures carry the observable process status without secret material.

use std::fmt;

/// Typed context retained until the final CLI diagnostic is rendered.
#[derive(Debug)]
pub enum CliDiagnostic {
    /// Preserve the chain taxonomy, description and documentation.
    Chain(Box<rtao_tx::ChainError>),
    /// An ordinary connection failure awaiting the selected network's context.
    Connection,
    /// Active execution policy refused the operation.
    Policy {
        /// Documentation for the policy violation taxonomy.
        docs_url: String,
    },
}

/// A user-visible CLI failure and its process status.
#[derive(Debug)]
pub struct CliError {
    /// Status: 1 refusal/failure, 2 invalid or missing input, 130 interruption.
    pub code: u8,
    /// Safe diagnostic; never include secret values or captured native output.
    pub message: String,
    /// Optional actionable next step.
    pub help: Option<String>,
    /// Typed diagnostic metadata, independent of the displayed message.
    pub diagnostic: Option<CliDiagnostic>,
    /// Native observed receipt retained across post-submission failure.
    /// It is not added to canonical diagnostic or result JSON.
    pub submitted_receipt: Option<Box<rtao_tx::ExtrinsicResult>>,
}
impl CliError {
    /// A runtime failure or declined mutation.
    pub fn failure(message: impl Into<String>) -> Self {
        Self {
            code: 1,
            message: message.into(),
            help: None,
            diagnostic: None,
            submitted_receipt: None,
        }
    }
    /// Preserve typed chain, signer, gateway and submission recovery help.
    pub(crate) fn transaction(error: rtao_tx::TxError) -> Self {
        use rtao_tx::{IntentError, TxError};
        match error {
            TxError::PostSubmission { receipt, cause } => {
                let error = Self::transaction(*cause);
                let mut error = crate::context::known_receipt_error(error, &receipt);
                error.submitted_receipt = Some(receipt);
                error
            }
            TxError::Chain(error) | TxError::Intent(IntentError::Chain(error)) => Self {
                help: Some(error.remediation().to_owned()),
                diagnostic: Some(CliDiagnostic::Chain(Box::new(error.clone()))),
                ..Self::failure(error.to_string())
            },
            TxError::Policy(error) => Self {
                help: rtao_catalog::py::REMEDIATION
                    .iter()
                    .find_map(|(code, help)| (*code == error.code()).then(|| (*help).to_owned())),
                diagnostic: Some(CliDiagnostic::Policy {
                    docs_url: format!(
                        "{}/errors/{}",
                        rtao_catalog::py::DOCS_URL,
                        error.code().as_str().replace('_', "-"),
                    ),
                }),
                ..Self::failure(error.to_string())
            },
            TxError::Rpc(error) => Self::from(rtao_client::ClientError::Rpc(error)),
            TxError::Intent(IntentError::Client(error)) => Self::from(error),
            TxError::ConnectionNotReady => Self {
                diagnostic: Some(CliDiagnostic::Connection),
                ..Self::failure("connection is not ready")
            },
            error => {
                let help = match &error {
                    TxError::RpcPolicy(policy) => Some(rpc_policy_help(policy)),
                    TxError::Signer(error) | TxError::Intent(IntentError::Signer(error)) => {
                        error.help().map(str::to_owned)
                    }
                    _ => None,
                };
                Self {
                    help,
                    ..Self::failure(error.to_string())
                }
            }
        }
    }
    /// An invalid or missing argument.
    pub fn input(message: impl Into<String>) -> Self {
        Self {
            code: 2,
            ..Self::failure(message)
        }
    }
    /// User cancellation, terminal EOF or interrupt.
    pub fn aborted() -> Self {
        Self {
            code: 130,
            ..Self::failure("aborted.")
        }
    }
    /// Attach safe remediation.
    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }
    /// Attach endpoint guidance once, only for a typed connection failure.
    pub(crate) fn for_network(mut self, network: &str) -> Self {
        if self.message.is_empty() || self.submitted_receipt.is_some() {
            return self;
        }
        if matches!(self.diagnostic, Some(CliDiagnostic::Connection)) {
            self.diagnostic = None;
            let network = if network.starts_with("ws://") || network.starts_with("wss://") {
                rtao_jsonrpc::policy::safe_endpoint(network)
            } else {
                network.to_owned()
            };
            self.message = format!("could not reach {network}: {}", self.message);
            let retry = "check the endpoint and network connection, then retry";
            self.help = Some(match self.help.take() {
                Some(help) if !help.is_empty() => format!("{help}; {retry}"),
                _ => retry.into(),
            });
        }
        self
    }
}
impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for CliError {}

fn rpc_policy_help(policy: &rtao_jsonrpc::PolicyRefusal) -> String {
    match policy.retry_after.as_deref().filter(|raw| !raw.is_empty()) {
        Some(raw) if raw.bytes().all(|byte| byte.is_ascii_digit()) => {
            format!("wait {raw} seconds, then retry")
        }
        Some(raw) => format!("retry after {raw}"),
        None => "reduce the request or connection rate, then retry".into(),
    }
}

pub(crate) fn unknown_fate_help(hash: &[u8; 32]) -> String {
    format!(
        "inspect transaction 0x{} on chain before retrying; do not resubmit until its outcome is known",
        hex::encode(hash),
    )
}

fn client_help(error: &rtao_client::ClientError) -> Option<String> {
    match error {
        rtao_client::ClientError::Signing(error) => error.help().map(str::to_owned),
        rtao_client::ClientError::Rpc(rtao_jsonrpc::RpcError::FateUnknown { hash }) => {
            Some(unknown_fate_help(&hash.0))
        }
        error => error.policy().map(rpc_policy_help),
    }
}

fn ordinary_connection(error: &rtao_client::ClientError) -> bool {
    matches!(
        error,
        rtao_client::ClientError::Rpc(
            rtao_jsonrpc::RpcError::Transport(_)
                | rtao_jsonrpc::RpcError::Timeout { .. }
                | rtao_jsonrpc::RpcError::Handshake { .. }
                | rtao_jsonrpc::RpcError::MaxRetriesExceeded { .. }
                | rtao_jsonrpc::RpcError::Closed
        )
    )
}

impl From<rtao_tx::TxError> for CliError {
    fn from(error: rtao_tx::TxError) -> Self {
        Self::transaction(error)
    }
}

impl From<rtao_signer::SignerError> for CliError {
    fn from(error: rtao_signer::SignerError) -> Self {
        let help = error.help().map(str::to_owned);
        Self {
            help,
            ..Self::failure(error.to_string())
        }
    }
}

impl From<rtao_client::ClientError> for CliError {
    fn from(error: rtao_client::ClientError) -> Self {
        let help = client_help(&error);
        Self {
            help,
            diagnostic: ordinary_connection(&error).then_some(CliDiagnostic::Connection),
            ..Self::failure(error.to_string())
        }
    }
}

impl From<rtao_reads::ReadError> for CliError {
    fn from(error: rtao_reads::ReadError) -> Self {
        match error {
            rtao_reads::ReadError::Client(error) => Self::from(error),
            rtao_reads::ReadError::ModuleDispatch {
                pallet,
                name,
                message,
            } => {
                let error = rtao_tx::ChainError::new(message, Some(name)).with_pallet(Some(pallet));
                Self::transaction(rtao_tx::TxError::Chain(error))
            }
            error => Self::failure(error.to_string()),
        }
    }
}

impl From<rtao_intents::pow::PowError> for CliError {
    fn from(error: rtao_intents::pow::PowError) -> Self {
        match error {
            rtao_intents::pow::PowError::Client(error) => Self::from(error),
            rtao_intents::pow::PowError::Head(rtao_client::HeadError::Rpc(error)) => {
                Self::from(rtao_client::ClientError::from(error))
            }
            error => Self::failure(error.to_string()),
        }
    }
}
