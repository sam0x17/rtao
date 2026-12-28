// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/context.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/multisig_helpers.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
//! Shared public account, network, confirmation and submission context.

use crate::{
    books::{Books, FsAccountLookup, NameResolver},
    error::CliError,
    globals::Globals,
    output::{Output, OutputOptions, ReviewSection},
    prompt::Terminal,
};
use rtao_client::{CallBytes, Client, ClientConfig};
use rtao_primitives::AccountId;
use rtao_signer::{DynKeySource, SignerRole};
use rtao_tx::{DynIntent, ExecuteOptions, PlanOptions, ShieldOptions};
use rtao_wallet::{PasswordSources, PromptPolicy, Wallet};
use serde_json::{Map, Value};
use std::{
    future::Future,
    sync::{Arc, Mutex},
    time::Duration,
};

mod direct_multisig;
mod registration;

/// Python v488 `_vault_account_address`: Polkadot Vault signs standard keys.
const VAULT_STANDARD_ONLY: &str = "Polkadot Vault signing supports standard sr25519/ed25519 accounts only; use --signer wallet (or --signatory NAME=wallet) for hashed members. A standard Vault account can still co-sign the same multisig.";

/// The resolved shield choice and whether it can be downgraded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShieldChoice {
    /// Encrypt the submitted extrinsic.
    pub enabled: bool,
    /// A required, flag or config opt-in prevents fallback to clear submission.
    pub forced: bool,
}

// py: sdk/python/bittensor/cli/context.py::_can_pay_fee_in_alpha
// Check the outer call too. A proxy, registration or root claim can wrap
// an eligible intent in a dispatch that requires TAO.
const ALPHA_FEE_OPS: &[&str] = &[
    "remove_stake",
    "remove_stake_limit",
    "remove_stake_full_limit",
    "unstake_all",
    "unstake_all_alpha",
    "move_stake",
    "move_stake_limit",
    "transfer_stake",
    "transfer_stake_and_hotkey",
    "swap_stake",
    "swap_stake_limit",
    "swap_hotkey",
    "swap_hotkey_v2",
    "recycle_alpha",
    "burn_alpha",
];

async fn can_pay_fee_in_alpha(client: &Client, op: &str, call: Option<&CallBytes>) -> bool {
    let Some(call) = call else { return false };
    if !ALPHA_FEE_OPS.contains(&op) {
        return false;
    }
    let Ok(runtime) = rtao_client::View::runtime(client).await else {
        return false;
    };
    let [pallet, function, ..] = call.as_bytes() else {
        return false;
    };
    call.ensure_runtime(&runtime).is_ok()
        && runtime.pallet_index("SubtensorModule") == Some(*pallet)
        && ALPHA_FEE_OPS
            .iter()
            .any(|name| runtime.call_index("SubtensorModule", name) == Some(*function))
}

const FUND_TAO: &str =
    "fund the signing account with free TAO (this call cannot pay transaction fees in alpha)";

/// Application-owned context shared by all command handlers.
#[derive(Clone)]
pub struct AppContext {
    /// Flags after root and command resolution.
    pub globals: Globals,
    /// Authenticated shared config values, retained for runtime fallbacks.
    pub config: Map<String, Value>,
    /// Optional injected shared cache store used during chain startup.
    pub config_store: Option<rtao_client::config::Store>,
    /// Shared address/proxy/multisig book readers.
    pub books: Books,
    /// Data and diagnostic streams.
    pub output: Output,
    /// Password sources with CLI-only callbacks; no secret value is logged.
    pub passwords: PasswordSources,
    /// Injected terminal authority for prompts and non-interactive refusal.
    pub terminal: Arc<Mutex<Box<dyn Terminal>>>,
    /// Optional invocation-local interrupt latch. Library contexts install no
    /// process signal handler; clones share this handle when explicitly bound.
    pub interruption: Option<crate::prompt::TerminalCancel>,
    /// Maintain head subscriptions for the connection. Read-only commands turn
    /// this off: they never wait on heads, and the subscriptions would spend
    /// paced public-endpoint requests before the command's first read.
    pub track_heads: bool,
}
impl AppContext {
    // py: sdk/python/bittensor/cli/context.py:711-714
    fn register_book_names(&self) {
        for entry in self.books.addresses.iter().chain(&self.books.proxies) {
            if let (Some(address), Some(name)) = (entry["address"].as_str(), entry["name"].as_str())
            {
                let _ = self.output.name_address(address, name);
            }
        }
    }

    /// Construct an application boundary without connecting or unlocking.
    pub fn new(
        globals: Globals,
        config: Map<String, Value>,
        books: Books,
        terminal: Arc<Mutex<Box<dyn Terminal>>>,
    ) -> Self {
        let output = Output::process(OutputOptions {
            json_mode: globals.json,
            quiet: globals.quiet,
            network: Some(globals.network.clone()),
        })
        .with_verbosity(globals.verbosity);
        let passwords = PasswordSources {
            prompt_callback: Some(Arc::new(crate::prompt::TerminalPasswordPrompt::new(
                terminal.clone(),
                crate::prompt::PromptContext::default(),
                false,
            ))),
            native_provider: Some(Arc::new(crate::macos_password::NativePasswordAdapter::new(
                crate::macos_password::MacosPasswords::new(
                    crate::process::SystemProcessRunner::default(),
                ),
            ))),
            password_file: globals.wallet_password_file.clone(),
            keychain: globals.keychain_password,
            macos_prompt: globals.macos_password,
            prompt: PromptPolicy::IfTty,
            ..PasswordSources::default()
        };
        Self {
            globals,
            config,
            config_store: None,
            books,
            output,
            passwords,
            terminal,
            interruption: None,
            track_heads: true,
        }
    }
    /// Bind an invocation handle without installing any signal handler.
    pub fn with_interruption(mut self, interruption: crate::prompt::TerminalCancel) -> Self {
        self.interruption = Some(interruption);
        self
    }
    /// Whether an explicitly bound invocation has been interrupted.
    pub fn is_interrupted(&self) -> bool {
        self.interruption
            .as_ref()
            .is_some_and(crate::prompt::TerminalCancel::is_cancelled)
    }
    /// Emit successful prompt replay guidance only for an uninterrupted command.
    pub fn finish_prompts(
        &self,
        history: &mut crate::prompt::PromptHistory,
        original_argv: &[String],
        success: bool,
    ) -> Result<(), CliError> {
        crate::application::finish_prompts(
            &self.output,
            history,
            original_argv,
            success && !self.is_interrupted(),
        )
    }
    pub(crate) fn ensure_not_interrupted(&self) -> Result<(), CliError> {
        if self.is_interrupted() {
            Err(CliError::aborted())
        } else {
            Ok(())
        }
    }
    /// Open public wallet layout and bind explicit CLI password sources.
    pub fn wallet(&self) -> Result<Wallet, CliError> {
        Wallet::new(
            &self.globals.wallet_name,
            &self.globals.hotkey_name,
            &self.globals.wallet_path,
        )
        .map(|wallet| wallet.with_password_sources(self.passwords.clone()))
        .map_err(|error| CliError::failure(error.to_string()))
    }
    /// Python v488 `resolve_account`: resolve an account-identity reference
    /// without unlocking (only canonical omitted key fields default). A
    /// complete receiving address names its account. Payment destinations
    /// that execution guards take [`Self::resolve_address_text`] instead
    /// (D-157 records each consumer).
    pub fn resolve_account(
        &self,
        param: &str,
        value: Option<&str>,
    ) -> Result<Option<AccountId>, CliError> {
        let Some(address) = self.resolve_address_text(param, value)? else {
            return Ok(None);
        };
        crate::books::account_of(&address)
            .map(Some)
            .map_err(|error| CliError::input(format!("cannot resolve {param}: {error}")))
    }

    /// The account-identity resolution, as [`Self::resolve_account`]; kept
    /// for source compatibility (it refused receiving addresses before D-157).
    pub fn resolve_address(
        &self,
        param: &str,
        value: Option<&str>,
    ) -> Result<Option<AccountId>, CliError> {
        self.resolve_account(param, value)
    }

    /// Python v488 `resolve_address`: resolve a CLI account reference while
    /// preserving a complete receiving address (canonical SS58 otherwise),
    /// for intent fields whose execution guards the recipient.
    pub fn resolve_address_text(
        &self,
        param: &str,
        value: Option<&str>,
    ) -> Result<Option<String>, CliError> {
        let lookup = FsAccountLookup::new(self.globals.wallet_path.clone())
            .map_err(|e| CliError::failure(e.to_string()))?;
        let resolver = NameResolver::new(
            &self.books,
            &lookup,
            &self.globals.wallet_name,
            &self.globals.hotkey_name,
        );
        let resolved = resolver
            .resolve_address(param, value)
            .map_err(|e| CliError::failure(e.to_string()))?;
        let Some(resolved) = resolved else {
            return Ok(None);
        };
        if let Some(name) = &resolved.name {
            self.output
                .name_address(&resolved.address, name)
                .map_err(|e| CliError::failure(e.to_string()))?;
        }
        self.output
            .classify_address(&resolved.address, resolved.kind)
            .map_err(|e| CliError::failure(e.to_string()))?;
        if rtao_primitives::receiving::is_receiving_address(&resolved.address) {
            return Ok(Some(resolved.address));
        }
        resolved
            .address
            .parse::<AccountId>()
            .map(|account| Some(account.to_string()))
            .map_err(|error| CliError::input(format!("cannot resolve {param}: {error}")))
    }
    pub(crate) fn has_dispatch_proxy_override(&self) -> bool {
        self.globals.proxy_for.is_some() || self.config.get("proxy_for").is_some_and(json_truthy)
    }

    /// Resolve proxy flag > config; `self` explicitly bypasses the default.
    pub fn dispatch_proxy(&self, explicit: Option<&str>) -> Result<Option<AccountId>, CliError> {
        match explicit.or(self.globals.proxy_for.as_deref()) {
            Some("self") => Ok(None),
            Some("") => Err(CliError::input(
                "cannot resolve --proxy-for: empty account reference",
            )),
            Some(value) => self.resolve_address("proxy_for", Some(value)),
            None => {
                let Some(configured) = self
                    .config
                    .get("proxy_for")
                    .filter(|value| json_truthy(value))
                else {
                    return Ok(None);
                };
                let configured = crate::globals::config_string(configured);
                if configured == "self" {
                    return Ok(None);
                }
                self.output.message(&format!("dispatching via configured proxy_for {} — pass `--proxy-for self` to sign directly",rtao_primitives::pyfmt::string_repr(&configured))).map_err(|e|CliError::failure(e.to_string()))?;
                self.resolve_address("proxy_for", Some(&configured))
            }
        }
    }
    fn intent_shield_choice(
        &self,
        semantic: &dyn DynIntent,
        override_default: Option<bool>,
    ) -> Result<(ShieldChoice, bool), CliError> {
        let spec = semantic.spec();
        let required = semantic
            .safety_dyn()
            .map_err(|error| CliError::input(error.to_string()))?
            .mev_shield_required;
        let default = override_default.unwrap_or_else(|| {
            spec.mev_shield_default
                || (spec.name == "execute_proxy_announced"
                    && announced_shield_default(&semantic.to_json_dyn()))
        });
        Ok((
            self.resolve_mev_shield(default, required, spec.name)?,
            required,
        ))
    }

    /// Required shielding > flag > persistent config > intent default.
    pub fn resolve_mev_shield(
        &self,
        default: bool,
        required: bool,
        op: &str,
    ) -> Result<ShieldChoice, CliError> {
        let configured = self
            .config
            .get("mev_shield")
            .filter(|value| !value.is_null())
            .map(json_truthy);
        if required {
            if self.globals.mev_shield == Some(false)
                || self.config.get("mev_shield") == Some(&Value::Bool(false))
            {
                return Err(CliError::input(format!("{op} must be submitted MEV-shielded")).with_help("collateral / burned-registration AMM fills cannot run unshielded; omit --no-mev-shield"));
            }
            return Ok(ShieldChoice {
                enabled: true,
                forced: true,
            });
        }
        if let Some(enabled) = self.globals.mev_shield.or(configured) {
            Ok(ShieldChoice {
                enabled,
                forced: enabled,
            })
        } else {
            Ok(ShieldChoice {
                enabled: default,
                forced: false,
            })
        }
    }
    /// Python `confirm_registration_sponsorship`: approve an automatic
    /// recipient registration's permanent deposit. `--yes` never does;
    /// `--max-registration-deposit` or an interactive answer must.
    pub fn confirm_registration_sponsorship(
        &self,
        quote: &rtao_tx::RegistrationSponsorship,
    ) -> Result<(), CliError> {
        let amount = rtao_primitives::DynBalance::from(quote.deposit).to_decimal_string();
        let amount = amount
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned();
        let details = format!(
            "register recipient account {} on {} and permanently lock {amount} TAO from {}, in addition to the transfer and transaction fees",
            quote.recipient_account, self.globals.network, quote.payer_account
        );
        if let Some(maximum) = self.globals.max_registration_deposit {
            if quote.deposit.rao() > maximum.rao() {
                let maximum = maximum.to_decimal_string();
                let maximum = maximum.trim_end_matches('0').trim_end_matches('.');
                return Err(CliError::failure(format!(
                    "registration requires {amount} TAO, exceeding --max-registration-deposit {maximum}"
                ))
                .with_help("review the deposit and explicitly increase the limit if you accept it"));
            }
            return self
                .output
                .message(&format!("Registration sponsorship authorized: {details}."))
                .map_err(|error| CliError::failure(error.to_string()));
        }
        let interactive = !self.globals.json
            && self
                .terminal
                .lock()
                .map_err(|_| CliError::failure("terminal lock poisoned"))?
                .stdin_is_tty();
        if !interactive {
            return Err(CliError::failure(format!(
                "explicit registration sponsorship consent required to {details}"
            ))
            .with_help(format!(
                "pass --max-registration-deposit {amount} to authorize this deposit; --yes alone does not authorize registration sponsorship"
            )));
        }
        let mut question = details;
        if let Some(first) = question.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        let rendered = self.output.prose(&format!("{question}?"));
        let question = crate::output::terminal_text(&rendered);
        let mut terminal = self
            .terminal
            .lock()
            .map_err(|_| CliError::failure("terminal lock poisoned"))?;
        loop {
            let reply = terminal
                .read_line(&format!("{question} [y/N]: "))
                .map_err(|error| match error {
                    crate::prompt::PromptError::Aborted => CliError::aborted(),
                    _ => CliError::failure("could not read confirmation"),
                })?;
            match crate::prompt::python_strip(&reply).to_lowercase().as_str() {
                "y" | "yes" => return Ok(()),
                "" | "n" | "no" => {
                    return Err(CliError::failure("aborted; no transaction submitted."));
                }
                _ => terminal
                    .message("Please enter Y or N")
                    .map_err(|_| CliError::failure("could not write confirmation prompt"))?,
            }
        }
    }
    /// Confirm a mutation, refusing without `--yes` in JSON or piped sessions.
    pub fn confirm(&self, question: &str) -> Result<(), CliError> {
        if self.globals.assume_yes {
            return Ok(());
        }
        if self.globals.json
            || !self
                .terminal
                .lock()
                .map_err(|_| CliError::failure("terminal lock poisoned"))?
                .stdin_is_tty()
        {
            return Err(CliError::failure("refusing to submit without confirmation")
                .with_help("pass `--yes` to skip the prompt in non-interactive sessions"));
        }
        let rendered = self.output.prose(question);
        let question = crate::output::terminal_text(&rendered);
        let mut terminal = self
            .terminal
            .lock()
            .map_err(|_| CliError::failure("terminal lock poisoned"))?;
        loop {
            let reply = terminal
                .read_line(&format!("{question} [y/N]: "))
                .map_err(|error| match error {
                    crate::prompt::PromptError::Aborted => CliError::aborted(),
                    _ => CliError::failure("could not read confirmation"),
                })?;
            match crate::prompt::python_strip(&reply).to_lowercase().as_str() {
                "y" | "yes" => return Ok(()),
                "" | "n" | "no" => return Err(CliError::failure("aborted.")),
                _ => terminal
                    .message("Please enter Y or N")
                    .map_err(|_| CliError::failure("could not write confirmation prompt"))?,
            }
        }
    }
    /// Require an independently confirmed address for each immediate swap in the call.
    pub(crate) fn confirm_coldkey_swaps(
        &self,
        calls: &rtao_tx::pinned::PinnedInputs,
    ) -> Result<bool, CliError> {
        if self.globals.dry_run {
            return Ok(false);
        }
        let destinations = calls
            .matching("SubtensorModule", "swap_coldkey")
            .map(|args| {
                args.get("destination_coldkey")
                    .and_then(Value::as_str)
                    .and_then(|address| crate::books::account_of(address).ok())
                    .ok_or_else(|| {
                        CliError::input("could not read the composed coldkey swap destination")
                    })
            })
            .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
        for destination in &destinations {
            let confirmed = match &self.globals.confirm_destination {
                Some(address) => crate::books::account_of(address.trim()).ok(),
                None if !self.globals.json && !self.globals.quiet => {
                    let mut terminal = self
                        .terminal
                        .lock()
                        .map_err(|_| CliError::failure("terminal lock poisoned"))?;
                    if terminal.stdin_is_tty() && terminal.stderr_is_tty() {
                        terminal
                            .message(&format!(
                                "This irreversible swap moves ownership to {destination}."
                            ))
                            .map_err(|_| {
                                CliError::failure("could not write confirmation prompt")
                            })?;
                        let reply = terminal
                            .read_line("Retype the destination address: ")
                            .map_err(|error| match error {
                                crate::prompt::PromptError::Aborted => CliError::aborted(),
                                _ => CliError::failure("could not read confirmation"),
                            })?;
                        crate::books::account_of(reply.trim()).ok()
                    } else {
                        None
                    }
                }
                None => None,
            };
            if confirmed.as_ref() != Some(destination) {
                return Err(CliError::input(
                    "pass the full matching coldkey swap address with --confirm-destination",
                ));
            }
        }
        Ok(!destinations.is_empty())
    }

    /// Apply endpoint pool overrides without touching host settings.
    pub fn client_config(&self) -> Result<ClientConfig, CliError> {
        let mut config = ClientConfig::for_network(&self.globals.network)
            .map_err(|e| CliError::failure(e.to_string()))?;
        if let Some(value) = &self.globals.fallback_endpoints {
            let primary = config
                .session
                .pool
                .urls
                .first()
                .cloned()
                .ok_or_else(|| CliError::input("network has no primary endpoint"))?;
            config.session.pool.urls = std::iter::once(primary)
                .chain(endpoint_pool(value)?)
                .collect();
        }
        if let Some(value) = &self.globals.archive_endpoints {
            config.session.pool.archive = endpoint_pool(value)?;
        }
        config.session.retry_forever = self.globals.retry_forever;
        if let Some(endpoint) = &self.globals.submit_endpoint {
            if !(endpoint.starts_with("ws://") || endpoint.starts_with("wss://")) {
                return Err(CliError::input(format!(
                    "--submit-endpoint must be a ws:// or wss:// endpoint, got {endpoint:?}"
                )));
            }
            config
                .set_submit_endpoint(endpoint)
                .map_err(|e| CliError::input(e.to_string()))?;
        }
        config.config_store = self.config_store.clone();
        config.track_heads = self.track_heads;
        // A read-only command reports one block and pins it only once.
        config.read_at_one_block = !self.track_heads;
        Ok(config)
    }
    /// Connect, run real typed client work, then close on success or error.
    pub async fn run<T, F, Fut>(&self, work: F) -> Result<T, CliError>
    where
        F: FnOnce(Client) -> Fut,
        Fut: Future<Output = Result<T, CliError>>,
    {
        self.run_with(&NetworkConnector, work).await
    }
    /// Downgrade a default shield on an unavailable key; forced or
    /// required shielding refuses before key acquisition or submission.
    pub async fn honor_shield(
        &self,
        client: &Client,
        _payer: AccountId,
        choice: ShieldChoice,
        required: bool,
        op: &str,
    ) -> Result<ShieldChoice, CliError> {
        self.resolve_available_shield(client, choice, required, op)
            .await
    }

    pub(crate) async fn resolve_available_shield(
        &self,
        client: &Client,
        mut choice: ShieldChoice,
        required: bool,
        op: &str,
    ) -> Result<ShieldChoice, CliError> {
        if !choice.enabled {
            return Ok(choice);
        }
        let snapshot = rtao_client::View::pin(client).await?;
        let key = rtao_reads::generated::interfaces::mev_shield_next_key(&snapshot).await?;
        if key.is_none() {
            if choice.forced || required {
                return Err(CliError::input(
                    "MEV shield is not active on this network (MevShield.NextKey is unset)",
                )
                .with_help(if required {
                    format!("{op} cannot submit unshielded")
                } else {
                    "pass --no-mev-shield to submit unshielded".into()
                }));
            }
            rtao_tx::ensure_shield_fallback_allowed(&snapshot).await?;
            choice.enabled = false;
            self.output
                .message("MEV shield is not active on this network — submitting unshielded")
                .map_err(|e| CliError::failure(e.to_string()))?;
            return Ok(choice);
        }
        Ok(choice)
    }
    /// Best-effort carrier warning, including Python's second balance probe
    /// after a balance or fee failure. A known zero balance is sufficient.
    /// The carrier is quoted for the actual composed `call`; without one (or
    /// when it cannot be composed) only the zero-balance warning remains.
    pub async fn shield_fee_shortfall(
        &self,
        client: &Client,
        payer: AccountId,
        call: Option<&CallBytes>,
    ) -> Option<String> {
        let pair = async {
            let free = rtao_reads::generated::interfaces::balance(client, payer)
                .await
                .ok()?;
            let fee = client
                .estimate_shielded_carrier_fee(
                    payer,
                    call?.clone(),
                    rtao_catalog::py::MEV_SHIELD_ERA_PERIOD,
                )
                .await
                .ok()?;
            Some((free, fee))
        }
        .await;
        if let Some((free, fee)) = pair {
            if free.rao >= fee.rao() {
                return None;
            }
            let fee =
                rtao_primitives::DynBalance::from_rao(fee.rao(), rtao_primitives::NetUid::ROOT);
            return Some(format!(
                "free TAO ({free}) cannot cover the MEV-shield outer carrier fee (~{fee}); alpha fees only apply to the unshielded call — use --no-mev-shield"
            ));
        }
        let free = rtao_reads::generated::interfaces::balance(client, payer)
            .await
            .ok()?;
        (free.rao==0).then(||"free TAO cannot cover the MEV-shield outer carrier fee; alpha fees only apply to the unshielded call — use --no-mev-shield".into())
    }
    /// Resolve a local carrier shortfall before preview or confirmation.
    pub async fn preflight_shield_fee(
        &self,
        client: &Client,
        payer: AccountId,
        call: Option<&CallBytes>,
        mut choice: ShieldChoice,
        required: bool,
        op: &str,
    ) -> Result<ShieldChoice, CliError> {
        if choice.enabled
            && self
                .shield_fee_shortfall(client, payer, call)
                .await
                .is_some()
        {
            let alpha = can_pay_fee_in_alpha(client, op, call).await;
            if self.globals.dry_run && !alpha && !choice.forced && !required {
                // Keep the requested route visible with a funding warning.
                return Ok(choice);
            }
            if choice.forced || required || !alpha {
                let help = if required {
                    format!("{op} cannot submit unshielded")
                } else if !alpha {
                    FUND_TAO.into()
                } else {
                    "pass --no-mev-shield to submit unshielded (alpha fees work on the bare call), or fund the signing account with free TAO".into()
                };
                return Err(CliError::input(
                    "MEV-shielded submission needs free TAO for the outer carrier fee",
                )
                .with_help(help));
            }
            choice.enabled = false;
            self.output.message("free TAO cannot cover the outer carrier fee (alpha fees only work on the unshielded call)").map_err(|e|CliError::failure(e.to_string()))?;
        }
        Ok(choice)
    }
    /// Run the uniform plan/confirm/execute flow over a real dynamic intent.
    /// The executor is intentionally built without a library policy, as btcli is.
    pub async fn submit_with(
        &self,
        client: &Client,
        intent: &dyn DynIntent,
        keys: &dyn DynKeySource,
        wait_for_finalization: bool,
        replay: Option<&str>,
    ) -> Result<Option<rtao_tx::ExtrinsicResult>, CliError> {
        self.submit_with_hooks(client, intent, keys, wait_for_finalization, replay, None)
            .await
    }
    /// Run the same mutation flow with optional review and recovery callbacks.
    /// Dry runs only invoke the review hook.
    pub async fn submit_with_hooks(
        &self,
        client: &Client,
        intent: &dyn DynIntent,
        keys: &dyn DynKeySource,
        wait_for_finalization: bool,
        replay: Option<&str>,
        hooks: Option<&dyn SubmissionHooks>,
    ) -> Result<Option<rtao_tx::ExtrinsicResult>, CliError> {
        self.submit_with_keys_options(
            client,
            intent,
            keys,
            SubmissionOptions {
                wait_for_finalization,
                replay,
                hooks,
                period: None,
                execution: None,
                ..Default::default()
            },
        )
        .await
    }
    /// Inject keys while preserving every semantic execution option and hook.
    pub async fn submit_with_keys_options(
        &self,
        client: &Client,
        intent: &dyn DynIntent,
        keys: &dyn DynKeySource,
        options: SubmissionOptions<'_>,
    ) -> Result<Option<rtao_tx::ExtrinsicResult>, CliError> {
        let role = intent
            .signer_role_dyn()
            .map_err(|e| CliError::input(e.to_string()))?;
        crate::commands::proxy::check_controller_dispatch(self, client, role, intent.spec().name)
            .await?;
        let outcome = self
            .perform_submission(
                client,
                intent,
                keys,
                SubmissionControl {
                    mev_shield_default: options.mev_shield_default,
                    wait_for_finalization: options.wait_for_finalization,
                    replan_owner_rate_limit: options.replan_owner_rate_limit.unwrap_or(true),
                    bind_reviewed_call: options.bind_reviewed_call,
                    deadline: options.deadline,
                    replay: options.replay,
                    hooks: options.hooks,
                    review: options.review,
                    period: options.period,
                    execution: options.execution,
                    factory: None,
                    external: None,
                },
            )
            .await?;
        self.finish_direct_submission(
            client,
            intent,
            options.hooks,
            RootClaimSource::Keys(keys),
            outcome,
        )
        .await
    }
    async fn finish_direct_submission(
        &self,
        client: &Client,
        intent: &dyn DynIntent,
        hooks: Option<&dyn SubmissionHooks>,
        claim_source: RootClaimSource<'_>,
        mut outcome: Option<SubmissionOutcome>,
    ) -> Result<Option<rtao_tx::ExtrinsicResult>, CliError> {
        if let Some(outcome) = &mut outcome
            && outcome.hook_error.is_none()
            && direct_multisig::eligible(intent, &outcome.receipt)
        {
            // perform_submission already persisted the raw receipt. Cosmetic
            // followup failures cannot turn a successful dispatch into failure.
            if let Ok(Some(followup)) = direct_multisig::followup(
                self,
                client,
                intent,
                outcome.signer_address,
                &outcome.receipt,
            )
            .await
            {
                outcome
                    .receipt
                    .data
                    .insert("multisig_followup".into(), followup);
            }
            if let Some(hooks) = hooks {
                outcome.hook_error = hooks.after_followup(&outcome.receipt).await.err();
            }
        }
        let route = outcome
            .as_ref()
            .map(|outcome| (outcome.dispatch_owner, outcome.dispatch_proxy));
        let receipt = self.finish_submission(intent, outcome).await?;
        if let (Some((owner, proxy)), Some(receipt)) = (route, &receipt)
            && let Some(hotkey) = self
                .offer_root_claim(client, intent, owner, proxy)
                .await
                .map_err(|error| known_receipt_error(error, receipt))?
        {
            let claim = rtao_intents::AnyIntent::from_tool(
                "claim_root_with_hotkey",
                serde_json::json!({"hotkey_ss58": hotkey}),
            )
            .map_err(|error| known_receipt_error(CliError::input(error.to_string()), receipt))?;
            // An accepted offer starts a separate, normally reviewed mutation.
            // Never reuse the original operation's durable hooks or display
            // binding; external sources have already been released above.
            let followup = match claim_source {
                RootClaimSource::Keys(keys) => {
                    Box::pin(self.submit_with_keys_options(
                        client,
                        claim.as_dyn(),
                        keys,
                        SubmissionOptions::default(),
                    ))
                    .await
                }
                RootClaimSource::Factory(factory) => {
                    let mut fresh = self.clone();
                    Box::pin(fresh.submit_with_options(
                        client,
                        claim.as_dyn(),
                        SubmissionOptions::default(),
                        factory,
                        &mut crate::prompt::PromptHistory::default(),
                    ))
                    .await
                }
            };
            let _ = followup.map_err(|error| known_receipt_error(error, receipt))?;
        }
        Ok(receipt)
    }
    async fn offer_root_claim(
        &self,
        client: &Client,
        intent: &dyn DynIntent,
        owner: AccountId,
        proxy: Option<AccountId>,
    ) -> Result<Option<AccountId>, CliError> {
        use rtao_client::ViewExt;

        let args = intent.to_json_dyn();
        let op = intent.spec().name;
        if args.get("claim").and_then(Value::as_bool) == Some(true)
            || !["remove_stake", "remove_stake_limit", "unstake_all"].contains(&op)
            || (op != "unstake_all" && args.get("netuid").and_then(Value::as_u64) != Some(0))
        {
            return Ok(None);
        }
        let Some(hotkey) = args
            .get("hotkey_ss58")
            .and_then(Value::as_str)
            .and_then(|value| value.parse::<AccountId>().ok())
        else {
            return Ok(None);
        };
        // This is an advisory post-receipt probe. A failed/empty payout read
        // cannot turn the completed unstake into a failed transaction.
        let payout = match client
            .call(
                &rtao_runtime::runtime_apis::beta_basket_runtime_api::GET_BASKET_PAYOUT,
                (hotkey, owner),
            )
            .await
        {
            Ok(payout) if payout.0 > 0 => payout.0,
            _ => return Ok(None),
        };
        let amount = rtao_primitives::DynBalance::from_rao(payout, rtao_primitives::NetUid::ROOT);
        let proxy_flag = proxy.map_or_else(|| "self".to_owned(), |proxy| proxy.to_string());
        let mut command =
            format!("rtao root claim --hotkey {hotkey} --coldkey {owner} --proxy-for {proxy_flag}");
        // Python v488 `resolve_position_wallet`: an external signer replays
        // only with the position owner's account selected explicitly.
        if proxy.is_none() && self.globals.uses_external_signer() {
            command.push_str(&format!(" --signer-address {owner}"));
        }
        let hint = format!(
            "{amount} remains claimable via `{command}` (unstaking root principal does not claim basket yield). A claim pays this validator's whole entitlement, not a slice of the unstake. Use the same signing wallet, backend and proxy type as this unstake."
        );
        let interactive = {
            let terminal = self
                .terminal
                .lock()
                .map_err(|_| CliError::failure("terminal lock poisoned"))?;
            self.prompt_context().interactive(&**terminal)
        };
        if self.globals.assume_yes || !interactive {
            self.output
                .message(&hint)
                .map_err(|error| CliError::failure(error.to_string()))?;
            return Ok(None);
        }
        let question = format!(
            "{amount} remains claimable. Claim this validator's whole basket entitlement now?"
        );
        match self.confirm(&question) {
            Ok(()) => Ok(Some(hotkey)),
            Err(error) if error.code == 1 && error.message == "aborted." => {
                self.output
                    .message(&hint)
                    .map_err(|error| CliError::failure(error.to_string()))?;
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
    async fn finish_submission(
        &self,
        intent: &dyn DynIntent,
        outcome: Option<SubmissionOutcome>,
    ) -> Result<Option<rtao_tx::ExtrinsicResult>, CliError> {
        let Some(outcome) = outcome else {
            return Ok(None);
        };
        let shield = outcome.shield;
        let required_shield = outcome.required_shield;
        let result = outcome.into_receipt()?;
        let rendered = if result.success && intent.spec().name == "register_subnet" {
            self.output.registration_result(&result)
        } else {
            self.output.result_with_shield_context(
                &result,
                &format!("submitted {}", intent.spec().name),
                shield.enabled,
                required_shield,
            )
        };
        if !rendered
            .map_err(|error| known_receipt_error(CliError::failure(error.to_string()), &result))?
        {
            return Err(CliError::failure(""));
        }
        if let Some(verify) = intent.spec().verify.filter(|verify| !verify.is_empty()) {
            self.output
                .message(&format!(
                    "verify: `rtao query {} ...`",
                    verify.replace('_', "-")
                ))
                .map_err(|error| {
                    known_receipt_error(CliError::failure(error.to_string()), &result)
                })?;
        }
        Ok(Some(result))
    }
    fn shield_signing_notice(&self, backend: Option<&str>) -> Result<(), CliError> {
        let text = match crate::globals::normalize_signer_backend(backend.unwrap_or("")).as_str() {
            "vault" => {
                "MEV-shielded vault signing: two scans, ~90 seconds total — have the phone unlocked with Vault's scanner open"
            }
            "extension" => {
                "MEV-shielded extension signing: two approvals, ~90 seconds total — have the extension unlocked"
            }
            "ledger" => {
                "MEV-shielded Ledger signing: two approvals on the device, ~90 seconds total — keep the Polkadot app open"
            }
            _ => return Ok(()),
        };
        self.output
            .message(text)
            .map_err(|error| CliError::failure(error.to_string()))
    }

    async fn perform_submission(
        &self,
        client: &Client,
        intent: &dyn DynIntent,
        keys: &dyn DynKeySource,
        control: SubmissionControl<'_>,
    ) -> Result<Option<SubmissionOutcome>, CliError> {
        if let Some(review) = control.review {
            review.validate(intent)?;
        }
        self.register_book_names();
        let proxy_for = self.dispatch_proxy(None)?;
        let force_proxy_type = self
            .globals
            .force_proxy_type
            .as_deref()
            .map(|v| {
                serde_json::from_value(Value::String(v.into()))
                    .map_err(|e| CliError::input(e.to_string()))
            })
            .transpose()?;
        if force_proxy_type.is_some() && proxy_for.is_none() {
            return Err(CliError::input("--force-proxy-type requires --proxy-for"));
        }
        // The review decides the Shield route (D-159), as Python's CLI passes
        // an explicit `shielded`; execution follows it.
        let executor = rtao_intents::executor(client.clone()).with_auto_shield(false);
        let spec = intent.semantic_intent_dyn().spec();
        // py: sdk/python/bittensor/cli/context.py:1155-1161
        match spec.origin {
            "root" => self
                .output
                .message("requires: chain sudo key (call wrapped in Sudo.sudo)"),
            "subnet_owner" => self.output.message("requires: subnet owner coldkey"),
            _ => Ok(()),
        }
        .map_err(|error| CliError::failure(error.to_string()))?;
        let (mut choice, required_shield) =
            self.intent_shield_choice(intent.semantic_intent_dyn(), control.mev_shield_default)?;
        if let Some(period) = control.period
            && (!(4..=65_536).contains(&period) || !period.is_power_of_two())
        {
            return Err(CliError::input(
                "--period must be a power of two between 4 and 65536 blocks",
            ));
        }
        let role = intent
            .signer_role_dyn()
            .map_err(|error| CliError::input(error.to_string()))?;
        let payer: AccountId = match role {
            SignerRole::Hotkey => keys.hotkey_address(),
            SignerRole::Coldkey => keys.coldkey_address(),
        }
        .or_else(|error| keys.bare_signer_account().ok_or(error))
        .map_err(|e| CliError::failure(e.to_string()))?;
        if !self.globals.uses_external_signer() {
            // Python plans the intent to quote the carrier for its actual call;
            // a plan that cannot be composed leaves only the zero-balance check.
            let call = if choice.enabled {
                executor
                    .plan_dyn(
                        intent,
                        keys,
                        &PlanOptions {
                            proxy_for,
                            force_proxy_type,
                            ..Default::default()
                        },
                    )
                    .await
                    .ok()
                    .map(|plan| plan.call().clone())
            } else {
                None
            };
            choice = self
                .preflight_shield_fee(
                    client,
                    payer,
                    call.as_ref(),
                    choice,
                    required_shield,
                    spec.name,
                )
                .await?;
        }
        if control.period.is_some() || (!self.globals.dry_run && control.execution.is_some()) {
            choice = self
                .honor_shield(client, payer, choice, required_shield, spec.name)
                .await?;
            if choice.enabled
                && control
                    .period
                    .is_some_and(|period| !matches!(period, 4 | 8))
            {
                return Err(CliError::input("MEV shield period must be 4 or 8 blocks"));
            }
        }
        // Python v488: the review quotes the route execution takes, so a
        // Shield route's fees are both transactions (`_shielded_preview`).
        if choice.enabled
            && !self.globals.dry_run
            && control.period.is_none()
            && control.execution.is_none()
        {
            choice = self
                .honor_shield(client, payer, choice, required_shield, spec.name)
                .await?;
        }
        let mut plan_options = PlanOptions {
            proxy_for,
            force_proxy_type,
            deadline: control.deadline,
            shielded: choice.enabled,
            period: control
                .period
                .filter(|_| choice.enabled)
                .or(PlanOptions::default().period),
            ..Default::default()
        };
        // Strict SDK planning validates PoW freshness. Actual direct requests
        // can refresh public work first; previews never start CPU workers and
        // saved multisig rounds retain their already reviewed call bytes.
        let prepared = if !self.globals.dry_run && !choice.enabled {
            match control.execution {
                Some(execution) => {
                    execution
                        .prepare(client, intent, keys, &plan_options)
                        .await?
                }
                None => None,
            }
        } else {
            None
        };
        let intent = prepared.as_deref().unwrap_or(intent);
        if let Some(review) = control.review {
            review.validate(intent)?;
        }
        let (mut plan, mut preflight) = executor
            .plan_and_preflight_dyn(intent, keys, &plan_options)
            .await
            .map_err(CliError::transaction)?;
        // Python v488: account registration shields by default, unless the
        // flag or config opts out, MEV Shield is inactive, or free TAO cannot
        // cover the carrier (local signers; external ones are checked below).
        if !choice.enabled
            && preflight.account_registration
            && self.resolve_mev_shield(true, false, spec.name)?.enabled
        {
            let candidate = self
                .honor_shield(
                    client,
                    payer,
                    ShieldChoice {
                        enabled: true,
                        forced: false,
                    },
                    false,
                    spec.name,
                )
                .await?;
            let candidate = if candidate.enabled && !self.globals.uses_external_signer() {
                self.preflight_shield_fee(
                    client,
                    payer,
                    Some(plan.call()),
                    candidate,
                    false,
                    spec.name,
                )
                .await?
            } else {
                candidate
            };
            if candidate.enabled {
                choice = candidate;
                plan_options.shielded = true;
                (plan, preflight) = executor
                    .plan_and_preflight_dyn(intent, keys, &plan_options)
                    .await
                    .map_err(CliError::transaction)?;
            }
        }
        let approval = control
            .factory
            .as_ref()
            .and_then(|binding| binding.approval);
        if let Some(binding) = &control.factory
            && approval.is_none()
        {
            // Only the actual top-level Proxy.proxy_announced can use a
            // member as a fee payer. Never trust an operation label alone.
            let runtime = rtao_client::View::runtime(client).await?;
            plan.call()
                .ensure_runtime(&runtime)
                .map_err(|err| CliError::input(err.to_string()))?;
            let indices = runtime
                .pallet_index("Proxy")
                .zip(runtime.call_index("Proxy", "proxy_announced"));
            if binding.selection.address != Some(plan.signer_address)
                || plan.op != "execute_proxy_announced"
                || plan.signer != SignerRole::Coldkey
                || !indices.is_some_and(|(pallet, call)| {
                    plan.call().as_bytes().starts_with(&[pallet, call])
                })
            {
                return Err(CliError::input(
                    "announcement fee payer requires a direct Proxy.proxy_announced call",
                ));
            }
        }
        // A saved approval signs an outer multisig operation. Keep that round's
        // summary and effects, while its command context stays semantic below.
        if approval.is_none()
            && let Some(review) = control.review
        {
            let original = std::mem::replace(&mut plan.summary, review.summary.clone());
            for effect in &mut plan.effects {
                if *effect == original {
                    effect.clone_from(&review.summary);
                }
            }
        }
        if let Some(lending) = self.output.lending
            && lending.op == "close_short"
            && plan.op == lending.op
        {
            let source = if lending.explicit_tolerance {
                "set with --rate-tolerance"
            } else {
                "the default (change with --rate-tolerance)"
            };
            plan.effects.push(format!("rate tolerance: {source}"));
            preflight
                .facts
                .push(("rate tolerance".into(), source.into()));
        }
        if let Some(period) = control.period {
            plan.effects
                .push(format!("mortal transaction period: {period} blocks"));
        }
        if let Some(hooks) = control.hooks {
            match hooks.review_plan(&plan).await? {
                Some(PlanCheck::Warning(text)) => plan.warnings.push(text),
                Some(PlanCheck::Violation(text)) => plan.violations.push(text),
                None => {}
            }
        }
        if self.globals.dry_run {
            if choice.enabled {
                plan.effects.push("submitted MEV-shielded: the call stays encrypted in the mempool until the block author decrypts and executes it".into());
                if let Some(warning) = self
                    .shield_fee_shortfall(client, plan.signer_address, Some(plan.call()))
                    .await
                {
                    plan.warnings.push(
                        if can_pay_fee_in_alpha(client, plan.op, Some(plan.call())).await {
                            warning
                        } else {
                            format!(
                                "free TAO cannot cover the MEV-shield outer carrier fee. {FUND_TAO}"
                            )
                        },
                    );
                }
            }
            self.output
                .plan(&plan, control.replay)
                .map_err(|e| CliError::failure(e.to_string()))?;
            if !plan.ok() {
                return Err(CliError::failure("transaction preview contains violations"));
            }
            return Ok(None);
        }
        let runtime = rtao_client::View::runtime(client).await?;
        let calls = rtao_tx::pinned::PinnedInputs::decode(plan.call(), &runtime)
            .map_err(|error| CliError::input(error.to_string()))?;
        let registration_limits = calls
            .matching("SubtensorModule", "register_limit")
            .map(|args| {
                args.get("limit_price")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| {
                        CliError::input("missing registration price limit in reviewed call")
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let confirmed_swap = self.confirm_coldkey_swaps(&calls)?;
        for warning in &plan.warnings {
            self.output
                .message(&self.output.prose(warning))
                .map_err(|e| CliError::failure(e.to_string()))?;
        }
        if !plan.ok() {
            return Err(CliError::failure(format!(
                "transaction refused: {}",
                plan.violations.join("; ")
            )));
        }
        let payer = match plan.signer {
            SignerRole::Coldkey => keys.coldkey_address(),
            SignerRole::Hotkey => keys.hotkey_address(),
        }
        .or_else(|error| keys.bare_signer_account().ok_or(error))
        .map_err(|e| CliError::failure(e.to_string()))?;
        let mut choice = self
            .honor_shield(client, payer, choice, required_shield, spec.name)
            .await?;
        // External discovery has already bound this public payer. Repeat the
        // carrier check for live external submissions, before any private
        // acquisition; previews keep their warning-only behavior above.
        if choice.enabled
            && self.globals.uses_external_signer()
            && self
                .shield_fee_shortfall(client, payer, Some(plan.call()))
                .await
                .is_some()
        {
            let alpha = can_pay_fee_in_alpha(client, plan.op, Some(plan.call())).await;
            if choice.forced || required_shield || !alpha {
                return Err(CliError::failure(
                    "MEV-shielded submission needs free TAO for the outer carrier fee",
                )
                .with_help(if required_shield {
                    format!("{} cannot submit unshielded", spec.name)
                } else if !alpha {
                    FUND_TAO.into()
                } else {
                    "pass --no-mev-shield to submit unshielded (alpha fees work on the bare call)"
                        .into()
                }));
            }
            choice.enabled = false;
            self.output
                .message("MEV shield skipped: free TAO cannot cover the outer carrier fee (alpha fees only work on the unshielded call) — submitting unshielded")
                .map_err(|error| CliError::failure(error.to_string()))?;
        }
        // A live quote is disclosure only; it never changes the reviewed call
        // or the SDK's dry-run summary and output schema.
        let registration = registration::live(client, intent, self.globals.assume_yes).await?;
        let mut review_summary = plan.summary.clone();
        if let Some(registration) = &registration {
            review_summary.push_str(&registration.suffix);
            if !self.globals.assume_yes {
                for note in &registration.notes {
                    self.output
                        .message(note)
                        .map_err(|error| CliError::failure(error.to_string()))?;
                }
            }
        }
        let semantic = intent.semantic_intent_dyn();
        let mut sections = control
            .review
            .map_or_else(Vec::new, |review| review.sections.clone());
        if sections.is_empty() {
            let wallet = approval.map_or_else(
                || {
                    keys.coldkey_address()
                        .map(|account| account.to_string())
                        .unwrap_or_else(|_| self.globals.wallet_name.clone())
                },
                |group| group.address.to_string(),
            );
            sections.push(ReviewSection {
                title: review_title(semantic.spec().name),
                rows: vec![
                    ("wallet".into(), Value::String(wallet)),
                    (
                        "summary".into(),
                        Value::String(if approval.is_none() {
                            review_summary.clone()
                        } else {
                            control.review.map_or_else(
                                || semantic.summary_dyn(),
                                |review| review.summary.clone(),
                            )
                        }),
                    ),
                ],
            });
        }
        // Keep additional native review facts before the universal fee/routing
        // stages. The command's own rows and semantic JSON stay unchanged.
        let effects = plan
            .effects
            .iter()
            .filter(|effect| **effect != plan.summary && **effect != semantic.summary_dyn())
            .map(|effect| ("effect".into(), Value::String(effect.clone())))
            .collect::<Vec<_>>();
        if !effects.is_empty() {
            sections.push(ReviewSection {
                title: "Effects".into(),
                rows: effects,
            });
        }
        let facts = preflight
            .facts
            .iter()
            .map(|(name, value)| (name.clone(), Value::String(value.clone())))
            .collect::<Vec<_>>();
        if !facts.is_empty() && preflight.facts_title.as_str() != "Fees" {
            sections.push(ReviewSection {
                title: preflight.facts_title.as_str().into(),
                rows: facts.clone(),
            });
        }
        sections.push(ReviewSection {
            title: "Fees".into(),
            rows: if !facts.is_empty() && preflight.facts_title.as_str() == "Fees" {
                facts
            } else {
                vec![(
                    "estimated fee".into(),
                    Value::String(plan.fee.map_or_else(
                        || "unavailable".into(),
                        |fee| {
                            format!(
                                "~{}",
                                self.output
                                    .balance(fee.rao(), rtao_primitives::NetUid::ROOT)
                                    .0
                                    .to_python_string()
                            )
                        },
                    )),
                )]
            },
        });
        let backend = self.globals.signer_backend.as_deref().unwrap_or("wallet");
        let mut signer = vec![
            (
                "signer".into(),
                Value::String(if self.globals.uses_external_signer() {
                    format!("{} via {backend}", plan.signer_address)
                } else {
                    plan.signer_address.to_string()
                }),
            ),
            ("role".into(), Value::String(plan.signer.as_str().into())),
        ];
        if let Some(binding) = &control.factory
            && let Some(group) = approval
        {
            signer.extend([
                (
                    "approval member".into(),
                    Value::String(format!(
                        "{} via {}",
                        binding.selection.display_wallet(),
                        binding.selection.backend
                    )),
                ),
                (
                    "multisig".into(),
                    Value::String(format!("{} ({})", binding.wallet_name, group.address)),
                ),
                (
                    "threshold".into(),
                    Value::String(if group.threshold == 1 {
                        format!("1 of {} — executes immediately", group.signatories.len())
                    } else {
                        format!("{} of {}", group.threshold, group.signatories.len())
                    }),
                ),
                // Each approval still authorizes the actual outer round.
                ("approval".into(), Value::String(plan.summary.clone())),
            ]);
        } else if let Some(binding) = &control.factory {
            signer.push((
                "announcement fee payer".into(),
                Value::String(format!(
                    "{} via {}",
                    binding.selection.display_wallet(),
                    binding.selection.backend
                )),
            ));
        }
        if let Some(proxy) = proxy_for {
            signer.push(("proxy for".into(), serde_json::json!(proxy)));
        }
        signer.push((
            "mev shield".into(),
            Value::String(if choice.enabled {
                "on — encrypted in the mempool until executed".into()
            } else {
                "off — no protection (call is visible in the mempool)".into()
            }),
        ));
        sections.push(ReviewSection {
            title: "Signer".into(),
            rows: signer,
        });
        let mut transaction = vec![(
            "operation".into(),
            Value::String(semantic.spec().name.into()),
        )];
        if let Some(registration) = &registration {
            transaction.push(("cost".into(), serde_json::json!(registration.cost)));
        }
        for &limit in &registration_limits {
            transaction.push((
                "maximum registration cost".into(),
                Value::String(format!(
                    "{} TAO",
                    rtao_primitives::DynBalance::from_rao(limit, rtao_primitives::NetUid::ROOT)
                        .to_decimal_string()
                )),
            ));
        }
        if let Some(period) = control.period {
            transaction.push(("period (blocks)".into(), serde_json::json!(period)));
        }
        let arguments = semantic.to_json_dyn();
        if semantic.spec().name == "batch" {
            if let Some(children) = arguments.get("intents").and_then(Value::as_array) {
                for (index, child) in children.iter().enumerate() {
                    let op = child
                        .get("op")
                        .and_then(Value::as_str)
                        .ok_or_else(|| CliError::input("batched review child has no operation"))?;
                    let child = rtao_intents::AnyIntent::from_tool(op, child.clone())
                        .map_err(|error| CliError::input(error.to_string()))?;
                    transaction.push((
                        format!("call {}", index + 1),
                        Value::String(child.as_dyn().summary_dyn()),
                    ));
                }
            }
        } else if let Some(fields) = arguments.as_object() {
            // Dataclass declaration order is part of the Python card. JSON's
            // machine key ordering does not choose the human review order.
            let names = semantic.spec().fields.iter().map(|field| field.name).chain(
                fields
                    .keys()
                    .filter(|name| {
                        !semantic
                            .spec()
                            .fields
                            .iter()
                            .any(|field| field.name == name.as_str())
                    })
                    .map(String::as_str),
            );
            for name in names.filter(|name| *name != "op") {
                let Some(value) = fields.get(name).filter(|value| !value.is_null()) else {
                    continue;
                };
                let money = semantic
                    .spec()
                    .fields
                    .iter()
                    .find(|field| field.name == name)
                    .and_then(|field| field.annotation)
                    .is_some_and(|annotation| annotation.contains("Money"));
                let display = if money {
                    let subnet = if name.ends_with("_tao") || name == "threshold" {
                        Some(0)
                    } else if name == "min_amount_out" {
                        arguments.get("dest_netuid").and_then(Value::as_u64)
                    } else {
                        arguments
                            .get("origin_netuid")
                            .or_else(|| arguments.get("netuid"))
                            .and_then(Value::as_u64)
                    }
                    .and_then(|netuid| u16::try_from(netuid).ok())
                    .map(rtao_primitives::NetUid);
                    subnet
                        .and_then(|netuid| {
                            serde_json::from_value::<rtao_primitives::Amount>(value.clone())
                                .ok()
                                .and_then(|amount| amount.resolve(netuid, true).ok())
                                .map(|amount| match amount {
                                    rtao_primitives::ResolvedAmount::All => "all".into(),
                                    rtao_primitives::ResolvedAmount::Exact(amount) => self
                                        .output
                                        .balance(amount.rao, amount.netuid)
                                        .0
                                        .to_python_string(),
                                })
                        })
                        .unwrap_or_else(|| self.output.review_value(name, value))
                } else {
                    self.output.review_value(name, value)
                };
                let label = name.strip_suffix("_ss58").unwrap_or(name).replace('_', " ");
                // Python v488 `record_rows`: one card row per record (spends).
                if let Some(records) = crate::output::record_list(value) {
                    transaction.extend(crate::output::record_rows(
                        &label,
                        records,
                        |key, value| self.output.review_value(key, value),
                    ));
                    continue;
                }
                transaction.push((label, Value::String(display)));
            }
        }
        sections.push(ReviewSection {
            title: "Transaction".into(),
            rows: transaction,
        });
        self.output
            .transaction_card(&sections)
            .map_err(|error| CliError::failure(error.to_string()))?;
        let question = if approval.is_some() {
            control
                .review
                .map_or(review_summary.as_str(), |review| review.summary.as_str())
        } else {
            review_summary.as_str()
        };
        self.confirm(&format!("{question}?"))?;
        // A general --yes is not permission to lock an additional deposit
        // (D-148): the composed call's registration reserve is approved here,
        // and execution accepts only this exact quote.
        let approved_sponsorship =
            rtao_tx::sponsorship::registration_sponsorship_quote(&plan.extras, plan.signer_address)
                .map_err(|error| CliError::failure(error.to_string()))?;
        if let Some(quote) = &approved_sponsorship {
            self.confirm_registration_sponsorship(quote)?;
        }
        if let Some(hooks) = control.hooks {
            hooks.before_submit_with_plan(&plan).await?;
        }
        self.ensure_not_interrupted()?;
        let acquired = match &control.factory {
            Some(binding) => Some(binding.factory.source(self, binding.selection).await?),
            None => None,
        };
        let signing = acquired.as_deref().unwrap_or(keys);
        let mut signing_summary = review_summary;
        if let Some(proxy) = proxy_for {
            signing_summary.push_str(&format!(" [as {proxy} via proxy]"));
        }
        if choice.enabled {
            signing_summary.push_str(" [MEV-shielded]");
        }
        if let Some(binding) = &control.factory {
            binding
                .factory
                .set_summary(binding.selection, signing, &signing_summary);
        } else if let Some(factory) = control.external {
            factory.set_summary(signing, &signing_summary);
        }
        let (progress, progress_receiver) = if spec.name == "register_subnet"
            && !self.output.options.json_mode
            && !self.output.options.quiet
        {
            let (sender, receiver) = tokio::sync::mpsc::channel(16);
            (Some(sender), Some(receiver))
        } else {
            (None, None)
        };
        // Python v488: a rotating account signs only from finalized authority,
        // so a local one waits for finality and the next command can use its
        // next generation.
        let rotating = !self.globals.uses_external_signer()
            && signing
                .authority_descriptor(role)
                .is_some_and(|descriptor| {
                    !rtao_primitives::receiving::is_stateless_pq_descriptor(&descriptor)
                });
        let opts = ExecuteOptions {
            expected_call: (control.bind_reviewed_call
                || confirmed_swap
                || !registration_limits.is_empty())
            .then(|| plan.call().clone()),
            period: control.period.or(ExecuteOptions::default().period),
            proxy_for,
            force_proxy_type,
            wait_for_finalization: control.wait_for_finalization || rotating,
            replan_owner_rate_limit: control.replan_owner_rate_limit,
            deadline: control.deadline,
            // Durable callers own any replay decision. No additional pool
            // attempts are introduced by the CLI execution wrapper.
            retries: 0,
            shielded: choice.enabled,
            progress,
            max_registration_deposit: self.globals.max_registration_deposit,
            on_registration_sponsorship: Some(rtao_tx::SponsorshipConsent::new(move |quote| {
                let approved = approved_sponsorship.as_ref() == Some(&quote);
                async move { approved }
            })),
            ..Default::default()
        };
        // Keep the SDK future out of this frame and both progress branches;
        // composed client operations otherwise duplicate its large inline state.
        let operation = Box::pin(async {
            if acquired.is_some() {
                let actual = match role {
                    SignerRole::Hotkey => signing.hotkey_address(),
                    SignerRole::Coldkey => signing.coldkey_address(),
                }
                .or_else(|error| signing.bare_signer_account().ok_or(error))
                .map_err(|error| CliError::failure(error.to_string()))?;
                if actual != plan.signer_address {
                    return Err(CliError::input(if approval.is_some() {
                        "selected signing source does not match the reviewed approval member"
                    } else {
                        "selected signing source does not match the reviewed announcement fee payer"
                    }));
                }
            }
            if choice.enabled {
                let backend = control
                    .factory
                    .as_ref()
                    .map_or(self.globals.signer_backend.as_deref(), |binding| {
                        Some(binding.selection.backend.as_str())
                    });
                self.shield_signing_notice(backend)?;
                executor
                    .submit_shielded_dyn(
                        intent,
                        signing,
                        &ShieldOptions {
                            period: if control.period == Some(4) {
                                rtao_client::ShieldPeriod::P4
                            } else {
                                rtao_client::ShieldPeriod::P8
                            },
                            execute: opts.clone(),
                            ..Default::default()
                        },
                    )
                    .await
            } else if let Some(execution) = control.execution {
                return execution.execute(client, intent, signing, &opts).await;
            } else {
                executor.execute_dyn(intent, signing, &opts).await
            }
            .map_err(CliError::transaction)
        });
        let (result, progress_error) = match progress_receiver {
            Some(receiver) => registration::with_progress(&self.output, receiver, operation).await,
            None => (operation.await, None),
        };
        // The raw receipt must reach durable storage before releasing an
        // external signer or performing fallible follow-up work. A failed
        // journal write still releases the source and retains the receipt.
        let observed = match &result {
            Ok(receipt) => Some(receipt),
            Err(error) => error.submitted_receipt.as_deref(),
        };
        let chain_success = observed.is_some_and(|receipt| receipt.success);
        let hook_error = match (observed, control.hooks) {
            (Some(receipt), Some(hooks)) => hooks.on_result(receipt).await.err(),
            _ => None,
        }
        // A broken progress sink never skips the raw receipt hook or signer
        // release. Report it through the known-receipt path only afterward.
        .or(progress_error);
        let release_error = if let (Some(binding), Some(acquired)) = (&control.factory, &acquired) {
            binding
                .factory
                .release(binding.selection, acquired.as_ref(), chain_success)
                .await
                .err()
        } else {
            None
        };
        // A submission error remains primary when closing the source also
        // fails. Successful submissions retain their receipt for recovery.
        let result = result.map_err(|mut error| {
            // Keep completion failure primary even if durable storage or
            // source release also failed. Neither may erase the receipt.
            for secondary in [hook_error.as_ref(), release_error.as_ref()]
                .into_iter()
                .flatten()
            {
                let note = format!("post-submission cleanup also failed: {}", secondary.message);
                error.help = Some(match error.help.take() {
                    Some(help) => format!("{help}; {note}"),
                    None => note,
                });
            }
            error
        })?;
        Ok(Some(SubmissionOutcome {
            signer_address: plan.signer_address,
            dispatch_owner: proxy_for.unwrap_or(plan.signer_address),
            dispatch_proxy: proxy_for,
            shield: choice,
            required_shield,
            receipt: result,
            release_error,
            hook_error,
        }))
    }
}

// py: sdk/python/bittensor/cli/context.py:86-120
fn review_title(op: &str) -> String {
    match op {
        "claim_root" | "claim_root_with_hotkey" => "Claim",
        "stake_into_basket" => "Allocate",
        "swap_basket" | "swap_stake" => "Swap",
        "add_stake" | "add_stake_limit" => "Stake",
        "remove_stake" | "remove_stake_limit" | "unstake_all" | "unstake_all_alpha" => "Unstake",
        "transfer" | "transfer_all" => "Transfer",
        "move_stake" | "move_swap_stake" => "Move",
        "transfer_stake" => "Transfer stake",
        "root_register" | "burned_register" | "register_subnet" => "Register",
        "set_weights" | "commit_weights" | "reveal_weights" => "Weights",
        "stake_burn" => "Burn",
        "fund_evm_key" => "Fund",
        "associate_evm_key" => "Associate",
        _ => {
            let words = op.replace('_', " ");
            let mut letters = words.chars();
            return letters.next().map_or_else(String::new, |first| {
                format!(
                    "{}{}",
                    first.to_uppercase(),
                    letters.as_str().to_lowercase()
                )
            });
        }
    }
    .into()
}

enum RootClaimSource<'a> {
    Keys(&'a dyn DynKeySource),
    Factory(Option<&'a dyn ExternalSignerFactory>),
}

struct MemberSource<'a> {
    factory: &'a dyn crate::call::RawSignerFactory,
    selection: &'a crate::call::SigningSelection,
    wallet_name: &'a str,
    approval: Option<&'a rtao_tx::Multisig>,
}
struct SubmissionControl<'a> {
    mev_shield_default: Option<bool>,
    bind_reviewed_call: bool,
    replan_owner_rate_limit: bool,
    deadline: Option<Duration>,
    period: Option<u32>,
    execution: Option<&'a dyn SubmissionExecution>,
    wait_for_finalization: bool,
    replay: Option<&'a str>,
    hooks: Option<&'a dyn SubmissionHooks>,
    review: Option<&'a CommandReview>,
    factory: Option<MemberSource<'a>>,
    external: Option<&'a dyn ExternalSignerFactory>,
}
struct SubmissionOutcome {
    signer_address: AccountId,
    dispatch_owner: AccountId,
    dispatch_proxy: Option<AccountId>,
    shield: ShieldChoice,
    required_shield: bool,
    receipt: rtao_tx::ExtrinsicResult,
    release_error: Option<CliError>,
    hook_error: Option<CliError>,
}
impl SubmissionOutcome {
    fn into_receipt(self) -> Result<rtao_tx::ExtrinsicResult, CliError> {
        if let Some(error) = self.hook_error {
            return Err(known_receipt_error(error, &self.receipt));
        }
        if self.receipt.success
            && let Some(error) = self.release_error
        {
            return Err(known_receipt_error(error, &self.receipt));
        }
        Ok(self.receipt)
    }
}

pub(crate) fn known_receipt_error(
    mut error: CliError,
    receipt: &rtao_tx::ExtrinsicResult,
) -> CliError {
    let identity = format!(
        "the transaction was already submitted{}",
        receipt
            .extrinsic_id
            .as_ref()
            .map(|id| format!(" as {id}"))
            .unwrap_or_default(),
    );
    let identity = match receipt.extrinsic_hash {
        Some(hash) => format!("{identity} (transaction 0x{})", hex::encode(hash.0)),
        None => identity,
    };
    let recovery = match receipt.fate_unknown.as_ref() {
        Some(hash) => format!("{identity}; {}", crate::error::unknown_fate_help(&hash.0)),
        None => format!("{identity}; inspect that result before retrying"),
    };
    error.help = Some(match error.help.take() {
        Some(help) => format!("{help}; {recovery}"),
        None => recovery,
    });
    error
}

/// A command may add a warning or a refusal without changing the reviewed call.
pub enum PlanCheck {
    /// Nonfatal review finding.
    Warning(String),
    /// Refuse submission before confirmation.
    Violation(String),
}

/// Recovery callbacks owned by commands with sequential or durable workflows.
pub trait SubmissionHooks: Send + Sync {
    /// Add command-specific checks to the complete plan before displaying it.
    fn review_plan<'a>(
        &'a self,
        _plan: &'a rtao_tx::Plan,
    ) -> rtao_signer::BoxFuture<'a, Result<Option<PlanCheck>, CliError>> {
        Box::pin(async { Ok(None) })
    }
    /// Persist intent/recovery state after confirmation, before signing.
    fn before_submit(&self) -> rtao_signer::BoxFuture<'_, Result<(), CliError>>;
    /// Persist the reviewed outer call after confirmation, before acquiring an
    /// approval source or private signer. The default retains legacy hooks.
    fn before_submit_with_plan<'a>(
        &'a self,
        _plan: &'a rtao_tx::Plan,
    ) -> rtao_signer::BoxFuture<'a, Result<(), CliError>> {
        self.before_submit()
    }
    /// Persist each known raw outcome exactly once, before source release,
    /// follow-up lookup or rendering can fail. It has no follow-up annotation.
    fn on_result<'a>(
        &'a self,
        result: &'a rtao_tx::ExtrinsicResult,
    ) -> rtao_signer::BoxFuture<'a, Result<(), CliError>>;
    /// Update durable recovery details after multisig enrichment. This
    /// never replaces the earlier raw-receipt callback and must be idempotent.
    fn after_followup<'a>(
        &'a self,
        _result: &'a rtao_tx::ExtrinsicResult,
    ) -> rtao_signer::BoxFuture<'a, Result<(), CliError>> {
        Box::pin(async { Ok(()) })
    }
}
/// Command display context bound to the semantic transaction it describes.
///
/// Kept beside the intent: these facts never enter call arguments or signed bytes.
#[derive(Clone, Debug)]
pub struct CommandReview {
    semantic: Value,
    /// Plain-language semantic action for direct previews and confirmation.
    pub summary: String,
    /// Ordered human stages prepended to every actual approval's review card.
    pub sections: Vec<ReviewSection>,
}
impl CommandReview {
    /// Bind command facts to the unwrapped semantic transaction's public JSON.
    pub fn new(
        intent: &dyn DynIntent,
        summary: impl Into<String>,
        sections: Vec<ReviewSection>,
    ) -> Self {
        Self {
            semantic: intent.semantic_intent_dyn().to_json_dyn(),
            summary: summary.into(),
            sections,
        }
    }
    fn validate(&self, intent: &dyn DynIntent) -> Result<(), CliError> {
        if self.semantic != intent.semantic_intent_dyn().to_json_dyn() {
            return Err(CliError::input(
                "command review does not match the semantic transaction",
            ));
        }
        Ok(())
    }
}

/// Shared command submission settings, including durable recovery callbacks.
#[derive(Clone, Copy, Default)]
pub struct SubmissionOptions<'a> {
    /// Override the intent's shielding default without forcing the user's choice.
    /// Composed command workflows retain ordinary fallback and explicit flags.
    pub mev_shield_default: Option<bool>,
    /// Refuse rebuilt outer bytes or runtime stamps that differ from the
    /// reviewed plan. Durable workflows opt in; proof-refresh routes do not.
    pub bind_reviewed_call: bool,
    /// Override the direct owner retry; saved approvals always disable it.
    pub replan_owner_rate_limit: Option<bool>,
    /// Bound each preview and execution, including inclusion waiting.
    pub deadline: Option<Duration>,
    /// Optional explicit D030 mortal era; absent retains the existing defaults.
    pub period: Option<u32>,
    /// Optional public preparation and semantic execution strategy.
    /// Saved multisig rounds retain their exact reviewed inner call instead.
    pub execution: Option<&'a dyn SubmissionExecution>,
    /// Wait for finalized inclusion instead of in-block inclusion.
    pub wait_for_finalization: bool,
    /// Optional command displayed with a preview.
    pub replay: Option<&'a str>,
    /// Semantic command display facts, preserved through saved approval rounds.
    pub review: Option<&'a CommandReview>,
    /// Hooks applied to every submitted approval, but never to a preview.
    pub hooks: Option<&'a dyn SubmissionHooks>,
}
/// Public proof preparation and semantic execution after confirmation.
/// Shielded and saved multisig dispatch keep their ordinary executor.
pub trait SubmissionExecution: Send + Sync {
    /// Refresh public proof materials before strict planning on an actual run.
    /// Called without an unlock capability; omitted for previews and retained
    /// multisig calls. The registration target and dispatch origin must remain
    /// unchanged. The returned intent is both reviewed and executed.
    fn prepare<'a>(
        &'a self,
        _client: &'a Client,
        _intent: &'a dyn DynIntent,
        _public: &'a dyn rtao_signer::KeyView,
        _options: &'a PlanOptions,
    ) -> rtao_signer::BoxFuture<'a, Result<Option<Box<dyn DynIntent>>, CliError>> {
        Box::pin(async { Ok(None) })
    }
    /// Execute the reviewed semantic target with the selected signing source.
    fn execute<'a>(
        &'a self,
        client: &'a Client,
        intent: &'a dyn DynIntent,
        keys: &'a dyn DynKeySource,
        options: &'a ExecuteOptions,
    ) -> rtao_signer::BoxFuture<'a, Result<rtao_tx::ExtrinsicResult, CliError>>;
}
fn json_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(v) => *v,
        Value::String(v) => !v.is_empty(),
        Value::Number(v) => v.as_f64() != Some(0.0),
        Value::Array(v) => !v.is_empty(),
        Value::Object(v) => !v.is_empty(),
    }
}
/// Parse Python's endpoint override: unset is handled by the caller; `none`
/// becomes an empty pool, and comma separated URLs retain their order.
pub fn endpoint_pool(value: &str) -> Result<Vec<url::Url>, CliError> {
    if ["none", "off"]
        .iter()
        .any(|sentinel| crate::prompt::python_strip(value).eq_ignore_ascii_case(sentinel))
    {
        return Ok(Vec::new());
    }
    value
        .split(',')
        .map(crate::prompt::python_strip)
        .filter(|v| !v.is_empty())
        .map(|v| {
            let url = url::Url::parse(v)
                .map_err(|e| CliError::input(format!("invalid WebSocket endpoint {v:?}: {e}")))?;
            if !["ws", "wss"].contains(&url.scheme()) {
                return Err(CliError::input(format!(
                    "endpoint must use ws:// or wss://: {v:?}"
                )));
            }
            Ok(url)
        })
        .collect()
}

// Mirrors intents/proxy.py::_announced_mev_policy. The announcement's
// static catalog row has no default of its own. After safety_dyn validates
// the bounded intent tree, follow only dispatched children. Saved bytes
// and display metadata cannot choose a route. The executor still verifies
// the pinned call and mandatory protection independently.
fn announced_shield_default(announcement: &Value) -> bool {
    fn tagged(args: &Value) -> Option<(&str, &Value)> {
        Some((args.get("op")?.as_str()?, args))
    }
    let mut pending = vec![("execute_proxy_announced", announcement)];
    while let Some((op, args)) = pending.pop() {
        if rtao_catalog::intent(op).is_some_and(|spec| spec.mev_shield_default) {
            return true;
        }
        match op {
            "execute_proxy_announced" => {
                // The registry discards any op field inside inner_args.
                if let Some(inner) = args["inner_op"].as_str() {
                    pending.push((inner, &args["inner_args"]));
                }
            }
            "batch" => {
                if let Some(items) = args["intents"].as_array() {
                    pending.extend(items.iter().filter_map(tagged));
                }
            }
            "multisig_approve" | "multisig_execute" | "multisig_threshold_1" => {
                pending.extend(tagged(&args["call"]));
            }
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        application::command_tree,
        globals::{Tier, with_globals},
        output::{MemorySink, Stream},
        prompt::{LiveTerminal, PromptError},
    };
    use serde_json::json;
    use std::{collections::VecDeque, path::Path};
    struct TerminalFixture {
        tty: bool,
        replies: VecDeque<Result<String, PromptError>>,
        reads: usize,
    }
    impl Terminal for TerminalFixture {
        fn stdin_is_tty(&self) -> bool {
            self.tty
        }
        fn stderr_is_tty(&self) -> bool {
            self.tty
        }
        fn read_line(&mut self, _: &str) -> Result<String, PromptError> {
            self.reads += 1;
            self.replies
                .pop_front()
                .unwrap_or(Err(PromptError::Aborted))
        }
        fn read_secret(&mut self, _: &str) -> Result<rtao_wallet::SecretString, PromptError> {
            Err(PromptError::Unavailable)
        }
        fn message(&mut self, _: &str) -> Result<(), PromptError> {
            Ok(())
        }
    }
    fn context(
        flags: &[&str],
        config: Value,
        terminal: TerminalFixture,
    ) -> Result<AppContext, Box<dyn std::error::Error>> {
        let argv = std::iter::once("rtao")
            .chain(std::iter::once("submit"))
            .chain(flags.iter().copied());
        let parsed = command_tree([with_globals(clap::Command::new("submit"), Tier::Tx)])
            .try_get_matches_from(argv)?;
        let config = config.as_object().cloned().unwrap_or_default();
        let mut globals =
            Globals::resolve(&parsed, &config, Path::new("/isolated/home"), |_| None)?;
        globals.apply(parsed.subcommand().ok_or("submit")?.1, &[])?;
        Ok(AppContext::new(
            globals,
            config,
            Books::default(),
            Arc::new(Mutex::new(Box::new(terminal))),
        ))
    }
    fn terminal(tty: bool, reply: &str) -> TerminalFixture {
        TerminalFixture {
            tty,
            replies: VecDeque::from([Ok(reply.into())]),
            reads: 0,
        }
    }
    #[test]
    fn account_resolution_classifies_explicit_and_named_targets_without_chatter()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::books::AccountKind;

        let account = AccountId([7; 32]);
        let raw = AccountId([8; 32]);
        let mut ctx = context(&[], Value::Null, terminal(false, ""))?;
        let sink = MemorySink::default();
        ctx.output = Output::with_sink(Default::default(), Arc::new(sink.clone()));
        ctx.books = Books::from_values(
            json!([{"name":"operator","address":account},{"name":"alias","address":account}]),
            json!([]),
            json!([]),
        );
        let renderer = ctx.output.clone();
        assert_eq!(
            ctx.resolve_address("hotkey_ss58", Some("operator"))?,
            Some(account)
        );
        assert_eq!(
            ctx.resolve_address("dest_ss58", Some("alias"))?,
            Some(account)
        );
        assert_eq!(
            ctx.resolve_address("dest_ss58", Some(&raw.to_string()))?,
            Some(raw)
        );
        assert_eq!(
            renderer
                .address_names()?
                .get(&account.to_string())
                .map(String::as_str),
            Some("operator")
        );
        assert_eq!(
            renderer.address_kinds()?.get(&account.to_string()),
            Some(&AccountKind::Hotkey)
        );
        assert_eq!(
            renderer.address_kinds()?.get(&raw.to_string()),
            Some(&AccountKind::Coldkey)
        );
        assert!(sink.bytes(Stream::Stdout)?.is_empty());
        assert!(sink.bytes(Stream::Stderr)?.is_empty());
        Ok(())
    }
    #[test]
    fn noninteractive_mutations_refuse_before_any_prompt_and_yes_bypasses()
    -> Result<(), Box<dyn std::error::Error>> {
        let ctx = context(&[], Value::Null, terminal(false, "yes"))?;
        assert_eq!(ctx.confirm("submit?").err().ok_or("must refuse")?.code, 1);
        let ctx = context(&["--json"], Value::Null, terminal(true, "yes"))?;
        assert_eq!(ctx.confirm("submit?").err().ok_or("must refuse")?.code, 1);
        let ctx = context(&["--yes", "--json"], Value::Null, terminal(false, "yes"))?;
        ctx.confirm("submit?")?;
        let ctx = context(&[], Value::Null, terminal(true, "YES"))?;
        ctx.confirm("submit?")?;
        let ctx = context(&[], Value::Null, terminal(true, ""))?;
        assert_eq!(ctx.confirm("submit?").err().ok_or("decline")?.code, 1);
        Ok(())
    }
    #[test]
    fn announced_execution_inherits_shield_defaults_and_honors_explicit_choices()
    -> Result<(), Box<dyn std::error::Error>> {
        let stake =
            json!({"op":"add_stake","netuid":1,"hotkey_ss58":AccountId([3;32]),"amount_tao":"5"});
        let transfer = json!({"op":"transfer","dest_ss58":AccountId([4;32]),"amount_tao":"1"});
        let required = json!({"op":"add_collateral","netuid":1,"hotkey_ss58":AccountId([3;32]),"amount_alpha":"5"});
        for saved in [false, true] {
            for (child, default, forced) in [
                (stake.clone(), true, false),
                (transfer.clone(), false, false),
                (
                    json!({"op":"batch","intents":[transfer,stake]}),
                    true,
                    false,
                ),
                (
                    json!({"op":"multisig_threshold_1","other_signatories":[AccountId([2;32])],"call":stake}),
                    true,
                    false,
                ),
                (
                    json!({"op":"multisig_approve","threshold":2,"other_signatories":[AccountId([3;32])],"call":stake}),
                    true,
                    false,
                ),
                (
                    json!({"op":"multisig_execute","threshold":2,"other_signatories":[AccountId([3;32])],"call":stake}),
                    true,
                    false,
                ),
                (
                    json!({"op":"multisig_threshold_1","other_signatories":[AccountId([3;32])],"call":required}),
                    true,
                    true,
                ),
                (required.clone(), true, true),
                (
                    json!({"op":"batch","intents":[transfer,required]}),
                    true,
                    true,
                ),
            ] {
                let mut args = json!({
                    "delegate_ss58": AccountId([1;32]),
                    "real_ss58": AccountId([2;32]),
                    "inner_op":child["op"],
                    "inner_args":child
                });
                // A redundant inner op must never override inner_op.
                args["inner_args"]["op"] = json!(if default { "transfer" } else { "add_stake" });
                // Route selection precedes SCALE verification and never uses
                // opaque saved bytes to infer the declared operation's policy.
                if saved {
                    args["announced_call_data"] = json!("0x0102");
                }
                let intent = rtao_intents::AnyIntent::from_tool("execute_proxy_announced", args)?;
                let selected = |flags: &[&str], config: Value, override_default| {
                    let ctx = context(flags, config, terminal(false, ""))
                        .map_err(|e| CliError::input(e.to_string()))?;
                    ctx.intent_shield_choice(intent.as_dyn(), override_default)
                        .map(|(choice, _)| choice)
                };
                assert_eq!(
                    selected(&[], Value::Null, None)?,
                    ShieldChoice {
                        enabled: default,
                        forced
                    },
                    "{child} saved={saved}"
                );
                assert_eq!(
                    selected(&["--mev-shield"], Value::Null, None)?,
                    ShieldChoice {
                        enabled: true,
                        forced: true
                    }
                );
                for off in [
                    selected(&["--no-mev-shield"], Value::Null, None),
                    selected(&[], json!({"mev_shield":false}), None),
                ] {
                    if forced {
                        assert_eq!(off.err().ok_or("required Shield")?.code, 2);
                    } else {
                        assert_eq!(
                            off?,
                            ShieldChoice {
                                enabled: false,
                                forced: false
                            }
                        );
                    }
                }
                assert_eq!(selected(&[], Value::Null, Some(false))?.enabled, forced);
            }
        }
        Ok(())
    }

    #[test]
    fn shield_required_flag_config_default_and_forced_classification()
    -> Result<(), Box<dyn std::error::Error>> {
        let ctx = context(
            &[],
            serde_json::json!({"mev_shield":true}),
            terminal(false, ""),
        )?;
        assert_eq!(
            ctx.resolve_mev_shield(false, false, "call")?,
            ShieldChoice {
                enabled: true,
                forced: true
            }
        );
        let ctx = context(
            &["--no-mev-shield"],
            serde_json::json!({"mev_shield":true}),
            terminal(false, ""),
        )?;
        assert_eq!(
            ctx.resolve_mev_shield(true, false, "call")?,
            ShieldChoice {
                enabled: false,
                forced: false
            }
        );
        assert_eq!(
            ctx.resolve_mev_shield(true, true, "burned_register")
                .err()
                .ok_or("required")?
                .code,
            2
        );
        let ctx = context(
            &["--mev-shield"],
            serde_json::json!({"mev_shield":false}),
            terminal(false, ""),
        )?;
        // Python rejects an explicit persisted false even when the invocation
        // requests true for required operations.
        assert!(
            ctx.resolve_mev_shield(true, true, "burned_register")
                .is_err()
        );
        let ctx = context(&[], Value::Null, terminal(false, ""))?;
        assert_eq!(
            ctx.resolve_mev_shield(true, false, "call")?,
            ShieldChoice {
                enabled: true,
                forced: false
            }
        );
        Ok(())
    }
    #[tokio::test]
    async fn required_child_shield_refuses_batch_before_identity_fee_or_signer_acquisition()
    -> Result<(), Box<dyn std::error::Error>> {
        use rtao_signer::{BoxFuture, KeyView, Signer, SignerError};
        use rtao_testkit::{FakeChain, FakeState, rpc::RpcClient};
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct NoKeys(AtomicUsize);
        impl KeyView for NoKeys {
            fn hotkey_address(&self) -> Result<AccountId, SignerError> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Err(SignerError::KeyUnavailable(SignerRole::Hotkey))
            }
            fn hotkey_public_key(&self) -> Result<[u8; 32], SignerError> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Err(SignerError::KeyUnavailable(SignerRole::Hotkey))
            }
            fn coldkey_address(&self) -> Result<AccountId, SignerError> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Err(SignerError::KeyUnavailable(SignerRole::Coldkey))
            }
        }
        impl DynKeySource for NoKeys {
            fn signer_for<'a>(
                &'a self,
                role: SignerRole,
            ) -> BoxFuture<'a, Result<Arc<dyn Signer>, SignerError>> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Box::pin(async move { Err(SignerError::KeyUnavailable(role)) })
            }
        }
        let chain = FakeChain::from_state(FakeState::try_default()?);
        let mut config = ClientConfig::new(rtao_client::Network::resolve_with("local", |_| None)?)?;
        config.track_heads = false;
        config.runtime_cache_dir = None;
        config.config_store = None;
        let client = Client::from_rpc(RpcClient::new(chain.clone()), config).await?;
        let before = chain.requests().len();
        let keys = NoKeys(AtomicUsize::new(0));
        for child in [
            json!({"op":"burned_register","netuid":3}),
            json!({"op":"add_collateral","netuid":3,"amount_alpha":"all"}),
        ] {
            let batch = rtao_intents::Batch::new(vec![child])?;
            for external in [false, true] {
                for from_config in [false, true] {
                    let mut ctx = if from_config {
                        context(&[], json!({"mev_shield":false}), terminal(false, ""))?
                    } else {
                        context(&["--no-mev-shield"], Value::Null, terminal(false, ""))?
                    };
                    if external {
                        ctx.globals.signer_backend = Some("vault".into());
                    }
                    let error = ctx
                        .submit_with(&client, &batch, &keys, false, None)
                        .await
                        .err()
                        .ok_or("required batch shield was bypassed")?;
                    assert_eq!(error.code, 2);
                    assert_eq!(error.message, "batch must be submitted MEV-shielded");
                    assert_eq!(keys.0.load(Ordering::SeqCst), 0);
                    assert_eq!(chain.requests().len(), before);
                }
            }
        }
        client.close().await;
        Ok(())
    }

    #[test]
    fn endpoint_none_and_order_override_network_defaults() -> Result<(), Box<dyn std::error::Error>>
    {
        let ctx = context(
            &[
                "--network",
                "local",
                "--fallback-endpoints",
                "none",
                "--archive-endpoints",
                "ws://127.0.0.1:9945, wss://example.test",
                "--retry-forever",
            ],
            Value::Null,
            terminal(false, ""),
        )?;
        let config = ctx.client_config()?;
        assert_eq!(config.session.pool.urls.len(), 1);
        assert_eq!(config.session.pool.archive.len(), 2);
        assert!(config.session.retry_forever);
        assert!(endpoint_pool("https://example.test").is_err());
        assert_eq!(endpoint_pool(" NONE ")?, Vec::<url::Url>::new());
        let sink = MemorySink::default();
        let out = Output::new(
            OutputOptions {
                json_mode: true,
                ..Default::default()
            },
            Arc::new(sink.clone()),
        );
        out.message("diagnostic")?;
        assert_eq!(sink.text(Stream::Stdout)?, "");
        let _ = LiveTerminal;
        Ok(())
    }

    #[test]
    fn submit_endpoint_is_a_separate_pool_and_absent_by_default()
    -> Result<(), Box<dyn std::error::Error>> {
        let ctx = context(&["--network", "local"], Value::Null, terminal(false, ""))?;
        assert!(ctx.client_config()?.submit.is_none());
        let ctx = context(
            &[
                "--network",
                "local",
                "--submit-endpoint",
                "ws://127.0.0.1:9955",
                "--retry-forever",
            ],
            Value::Null,
            terminal(false, ""),
        )?;
        let config = ctx.client_config()?;
        let submit = config.submit.ok_or("submit endpoint missing")?;
        assert_eq!(submit.pool.urls.len(), 1);
        assert_eq!(submit.pool.urls[0].port(), Some(9955));
        assert!(submit.rate_limit.is_none());
        assert!(submit.retry_forever);
        assert_ne!(config.session.pool.urls, submit.pool.urls);
        let ctx = context(
            &["--network", "local", "--submit-endpoint", "finney"],
            Value::Null,
            terminal(false, ""),
        )?;
        assert_eq!(ctx.client_config().err().ok_or("name accepted")?.code, 2);
        Ok(())
    }

    #[tokio::test]
    async fn real_hotkey_batch_preview_uses_hotkey_payer_without_coldkey_access_or_unlock()
    -> Result<(), Box<dyn std::error::Error>> {
        use rtao_client::Network;
        use rtao_signer::{BoxFuture, KeyView, Signer, SignerError};
        use rtao_testkit::{FakeChain, FakeState, rpc::RpcClient};
        use std::sync::atomic::{AtomicUsize, Ordering};

        const HOTKEY: AccountId = AccountId([8; 32]);

        #[derive(Default)]
        struct PublicHotkeyOnly {
            hotkey_reads: AtomicUsize,
            coldkey_reads: AtomicUsize,
            acquisitions: AtomicUsize,
        }
        impl KeyView for PublicHotkeyOnly {
            fn hotkey_address(&self) -> Result<AccountId, SignerError> {
                self.hotkey_reads.fetch_add(1, Ordering::SeqCst);
                Ok(HOTKEY)
            }
            fn hotkey_public_key(&self) -> Result<[u8; 32], SignerError> {
                Ok(HOTKEY.0)
            }
            fn coldkey_address(&self) -> Result<AccountId, SignerError> {
                self.coldkey_reads.fetch_add(1, Ordering::SeqCst);
                Err(SignerError::KeyUnavailable(SignerRole::Coldkey))
            }
        }
        impl DynKeySource for PublicHotkeyOnly {
            fn signer_for<'a>(
                &'a self,
                _role: SignerRole,
            ) -> BoxFuture<'a, Result<Arc<dyn Signer>, SignerError>> {
                Box::pin(async move {
                    self.acquisitions.fetch_add(1, Ordering::SeqCst);
                    Err(SignerError::KeyView(
                        "preview must never acquire a private signer".into(),
                    ))
                })
            }
        }

        struct PublicFactory {
            keys: Arc<PublicHotkeyOnly>,
            requested_roles: Mutex<Vec<SignerRole>>,
            releases: AtomicUsize,
        }
        impl ExternalSignerFactory for PublicFactory {
            fn keys<'a>(
                &'a self,
                _globals: &'a Globals,
                role: SignerRole,
            ) -> BoxFuture<'a, Result<Arc<dyn DynKeySource>, CliError>> {
                Box::pin(async move {
                    self.requested_roles
                        .lock()
                        .map_err(|_| CliError::failure("fixture role lock poisoned"))?
                        .push(role);
                    Ok(self.keys.clone() as Arc<dyn DynKeySource>)
                })
            }
            fn release<'a>(
                &'a self,
                _globals: &'a Globals,
                _keys: &'a dyn DynKeySource,
                success: bool,
            ) -> BoxFuture<'a, Result<(), CliError>> {
                Box::pin(async move {
                    assert!(!success, "a preview has no submitted receipt");
                    self.releases.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                })
            }
        }

        let batch = rtao_intents::Batch::new(vec![
            serde_json::json!({"op":"reset_axon","netuid":3}),
            serde_json::json!({"op":"serve_prometheus","netuid":3,"ip":"127.0.0.1","port":9090}),
        ])?;
        assert_eq!(batch.signer_role()?, SignerRole::Hotkey);

        // Exercise both the injected-key path and the real submit entry point
        // with a public external source. No backend feature or device is needed.
        for external in [false, true] {
            let keys = Arc::new(PublicHotkeyOnly::default());
            let factory = PublicFactory {
                keys: keys.clone(),
                requested_roles: Mutex::new(Vec::new()),
                releases: AtomicUsize::new(0),
            };
            let mut state = FakeState::try_default()?;
            state.seed_python(
                "System",
                "Account",
                &[serde_json::json!(HOTKEY)],
                serde_json::json!({"data":{"free":1_000_000_000u64}}),
            )?;
            let chain = FakeChain::from_state(state);
            let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
            config.track_heads = false;
            config.runtime_cache_dir = None;
            config.config_store = None;
            let client = Client::from_rpc(RpcClient::new(chain.clone()), config).await?;
            let mut ctx = context(
                &["--dry-run", "--json", "--no-mev-shield"],
                Value::Null,
                terminal(false, ""),
            )?;
            let sink = MemorySink::default();
            ctx.output = Output::new(
                OutputOptions {
                    json_mode: true,
                    ..Default::default()
                },
                Arc::new(sink.clone()),
            );
            let receipt = if external {
                // The external factory seam is feature-independent; it returns
                // public identity without touching a Vault service or key file.
                ctx.globals.signer_backend = Some("vault".into());
                ctx.submit(
                    &client,
                    &batch,
                    false,
                    None,
                    Some(&factory),
                    &mut crate::prompt::PromptHistory::default(),
                )
                .await?
            } else {
                ctx.submit_with(&client, &batch, keys.as_ref(), false, None)
                    .await?
            };
            assert!(receipt.is_none());
            let preview: Value = serde_json::from_str(&sink.text(Stream::Stdout)?)?;
            assert_eq!(preview["op"], "batch");
            assert_eq!(preview["signer"], "hotkey");
            assert_eq!(preview["signer_address"], HOTKEY.to_string());
            assert_eq!(preview["ok"], true);
            assert_eq!(preview["violations"], serde_json::json!([]));
            assert!(!preview["fee_tao"].is_null());
            assert!(keys.hotkey_reads.load(Ordering::SeqCst) > 0);
            assert_eq!(keys.coldkey_reads.load(Ordering::SeqCst), 0);
            assert_eq!(keys.acquisitions.load(Ordering::SeqCst), 0);

            // A real fee probe queries this public payer's nonce. This checks
            // the RPC identity as well as the rendered signer label.
            let requests = chain.requests();
            let payer_queries: Vec<_> = requests
                .iter()
                .filter(|request| {
                    matches!(
                        request.method.as_str(),
                        "system_accountNextIndex" | "account_nextIndex"
                    )
                })
                .collect();
            assert!(!payer_queries.is_empty());
            for request in payer_queries {
                assert_eq!(request.params[0], HOTKEY.to_string());
            }
            assert!(chain.mutate_state(|state| state.submissions.is_empty()));
            assert_eq!(
                *factory
                    .requested_roles
                    .lock()
                    .map_err(|_| "fixture roles")?,
                if external {
                    vec![SignerRole::Hotkey]
                } else {
                    vec![]
                }
            );
            assert_eq!(
                factory.releases.load(Ordering::SeqCst),
                usize::from(external)
            );
            client.close().await;
        }
        Ok(())
    }
}

/// Application hook for external signer backends, implemented by their command
/// families when they ship. A missing backend always refuses instead of using
/// a local wallet key under a different signing identity.
pub trait ExternalSignerFactory: Send + Sync {
    /// Attach reviewed display-only text before the lazy source acquires its UI.
    fn set_summary(&self, _keys: &dyn DynKeySource, _summary: &str) {}
    /// Prepare public identity and a lazy source for the selected backend.
    /// This may discover an external account for an ordinary invocation but
    /// must not unlock a private key, sign, or submit: `signer_for` runs only
    /// after the durable plan hook. Previews require a public account without
    /// discovery that opens a device or browser.
    fn keys<'a>(
        &'a self,
        globals: &'a Globals,
        role: SignerRole,
    ) -> rtao_signer::BoxFuture<'a, Result<Arc<dyn DynKeySource>, CliError>>;
    /// Report a completed or failed external session, then release its UI.
    fn release<'a>(
        &'a self,
        _globals: &'a Globals,
        _keys: &'a dyn DynKeySource,
        _success: bool,
    ) -> rtao_signer::BoxFuture<'a, Result<(), CliError>> {
        Box::pin(async { Ok(()) })
    }
}

/// Public wallet view plus CLI-only lazy unlock and wrong-password retries.
#[derive(Clone)]
pub struct CliWalletKeys {
    wallet: Wallet,
    output: Output,
}
impl CliWalletKeys {
    /// Attach the CLI renderer without unlocking a private key.
    pub fn new(wallet: Wallet, output: Output) -> Self {
        // py: sdk/python/bittensor/cli/context.py:696-710
        // Only the concrete wallet path discovers both public identities.
        // Injected and role-only key sources never receive counterpart probes.
        for (role, name, kind) in [
            (
                SignerRole::Coldkey,
                wallet.name().to_owned(),
                crate::books::AccountKind::Coldkey,
            ),
            (
                SignerRole::Hotkey,
                format!("{}/{}", wallet.name(), wallet.reference().hotkey_name()),
                crate::books::AccountKind::Hotkey,
            ),
        ] {
            if let Ok(info) = wallet.public_info(role) {
                let address = info.account.to_string();
                let _ = output.name_address(&address, &name);
                let _ = output.classify_address(&address, kind);
            }
        }
        let sources = wallet.coldkey_file().password_sources().clone();
        Self {
            wallet: wallet.with_hotkey_unlock_sources(sources),
            output,
        }
    }
    /// Borrow the public layout and configured secret-source policy.
    pub fn wallet(&self) -> &Wallet {
        &self.wallet
    }
    async fn unlock(
        &self,
        role: SignerRole,
    ) -> Result<Arc<dyn rtao_signer::Signer>, rtao_wallet::WalletError> {
        for attempts_left in [2, 1, 0] {
            let result = match role {
                SignerRole::Coldkey => self.wallet.unlock_coldkey().await,
                SignerRole::Hotkey => self.wallet.unlock_hotkey().await,
            };
            match result {
                Err(rtao_wallet::WalletError::WrongPassword {
                    source: rtao_wallet::PasswordSource::Prompt,
                }) if role == SignerRole::Coldkey && attempts_left > 0 => {
                    self.output.message("error: wrong password").map_err(|_| {
                        rtao_wallet::WalletError::NativePassword("password diagnostic failed")
                    })?;
                }
                result => return result,
            }
        }
        Err(rtao_wallet::WalletError::PasswordRequired)
    }
}
impl rtao_signer::KeyView for CliWalletKeys {
    fn hotkey_address(&self) -> Result<AccountId, rtao_signer::SignerError> {
        self.wallet.hotkey_address()
    }
    fn hotkey_public_key(&self) -> Result<[u8; 32], rtao_signer::SignerError> {
        self.wallet.hotkey_public_key()
    }
    fn coldkey_address(&self) -> Result<AccountId, rtao_signer::SignerError> {
        self.wallet.coldkey_address()
    }
    fn hotkey_descriptor(&self) -> Option<Vec<u8>> {
        self.wallet.hotkey_descriptor()
    }
    fn local_descriptor(&self, account: &AccountId) -> Option<Vec<u8>> {
        self.wallet.local_descriptor(account)
    }
    fn authority_descriptor(&self, role: SignerRole) -> Option<Vec<u8>> {
        self.wallet.authority_descriptor(role)
    }
}
impl DynKeySource for CliWalletKeys {
    fn signer_for<'a>(
        &'a self,
        role: SignerRole,
    ) -> rtao_signer::BoxFuture<'a, Result<Arc<dyn rtao_signer::Signer>, rtao_signer::SignerError>>
    {
        Box::pin(async move {
            self.unlock(role)
                .await
                .map_err(|error| wallet_key_error(error, role))
        })
    }
}

// py: sdk/python/bittensor/cli/context.py:1900-1945
// Resolve remediation before the typed password source crosses the signer seam.
pub(crate) fn wallet_key_error(
    error: rtao_wallet::WalletError,
    role: SignerRole,
) -> rtao_signer::SignerError {
    use rtao_wallet::{PasswordSource, WalletError};

    let WalletError::WrongPassword { source } = &error else {
        return rtao_signer::SignerError::KeyView(error.to_string());
    };
    let help = match source {
        PasswordSource::Prompt => {
            format!("re-run and enter the {role} password used when the key was created")
        }
        PasswordSource::Keychain => {
            format!("check the {role} password saved with `rtao wallet keychain save`")
        }
        PasswordSource::WalletEnvironment => {
            "correct or unset BT_WALLET_PASSWORD, then retry".into()
        }
        PasswordSource::KeyfileEnvironment if role == SignerRole::Hotkey => {
            "check the encoded hotkey password variable and its coldkey fallback, then retry".into()
        }
        PasswordSource::KeyfileEnvironment => {
            "correct or remove the encoded password variable for this keyfile, then retry".into()
        }
        PasswordSource::PasswordFile => "correct the selected password file, then retry".into(),
        PasswordSource::MacosDialog => {
            format!("re-run and enter the {role} password in the macOS password dialog")
        }
        PasswordSource::Explicit => {
            format!("supply the {role} password used when the key was created")
        }
    };
    rtao_signer::SignerError::WithHelp {
        message: error.to_string(),
        help,
    }
}

impl AppContext {
    /// Resolve signing keys lazily through injected or native external backends.
    pub async fn signing_keys(
        &self,
        role: SignerRole,
        external: Option<&dyn ExternalSignerFactory>,
    ) -> Result<Arc<dyn DynKeySource>, CliError> {
        self.ensure_not_interrupted()?;
        let backend = crate::globals::normalize_signer_backend(
            self.globals.signer_backend.as_deref().unwrap_or("wallet"),
        );
        if backend == "wallet" {
            return Ok(Arc::new(CliWalletKeys::new(
                self.wallet()?,
                self.output.clone(),
            )));
        }
        match external {
            Some(factory) => factory.keys(&self.globals, role).await,
            None => {
                crate::signer_backends::NativeSignerFactory::new(self)
                    .keys(&self.globals, role)
                    .await
            }
        }
    }
    /// Resolve a public external account for prompts and public PoW preparation.
    ///
    /// Live account discovery does not acquire a signing session. A preview
    /// uses only an already pinned address and never opens a device or browser.
    pub async fn external_signer_public_account(&self) -> Result<Option<AccountId>, CliError> {
        if !self.globals.uses_external_signer() {
            return Ok(None);
        }
        if self.globals.dry_run {
            return self.external_signer_address();
        }
        let keys = self.signing_keys(SignerRole::Coldkey, None).await?;
        keys.bare_signer_account()
            .or_else(|| keys.coldkey_address().ok())
            .map(Some)
            .ok_or_else(|| CliError::input("external signer has no public account"))
    }
    /// Missing-input policy shared by generated and hand-written commands.
    pub fn prompt_context(&self) -> crate::prompt::PromptContext {
        crate::prompt::PromptContext {
            policy: PromptPolicy::IfTty,
            json: self.globals.json,
            quiet: self.globals.quiet,
            assume_yes: self.globals.assume_yes,
            external_signer: self.globals.uses_external_signer(),
            extension_signer: self
                .globals
                .signer_backend
                .as_deref()
                .is_some_and(|v| crate::globals::normalize_signer_backend(v) == "extension"),
            wallet_hotkey_given: self.globals.hotkey_given,
        }
    }
}

/// Inject the chain connection boundary while retaining the real client and
/// executor. Tests can serve authenticated metadata through a fake RPC chain.
pub trait ConnectionFactory: Send + Sync {
    /// Open the selected client configuration.
    fn connect<'a>(
        &'a self,
        config: ClientConfig,
    ) -> rtao_signer::BoxFuture<'a, Result<Client, CliError>>;
}
/// The normal WebSocket client connector.
#[derive(Clone, Copy, Debug, Default)]
pub struct NetworkConnector;
impl ConnectionFactory for NetworkConnector {
    fn connect<'a>(
        &'a self,
        config: ClientConfig,
    ) -> rtao_signer::BoxFuture<'a, Result<Client, CliError>> {
        Box::pin(async move { Client::connect(config).await.map_err(CliError::from) })
    }
}
impl AppContext {
    /// Load shared options/books through an injected store and environment.
    /// The caller controls the home path, command-owned global identifiers and
    /// terminal; tests never mutate the process environment or native settings.
    pub async fn from_store(
        root: &clap::ArgMatches,
        command: &clap::ArgMatches,
        reserved: &[&str],
        store: &rtao_client::config::Store,
        home: &std::path::Path,
        env: impl Fn(&str) -> Option<String>,
        terminal: crate::prompt::SharedTerminal,
    ) -> Result<Self, CliError> {
        let config = store
            .load()
            .await
            .map_err(|e| CliError::failure(e.to_string()))?;
        let mut globals = Globals::resolve(root, &config, home, &env).map_err(CliError::input)?;
        globals
            .apply_with_env(command, reserved, &env)
            .map_err(CliError::input)?;
        let books = Books::load(store.paths())
            .await
            .map_err(|e| CliError::failure(e.to_string()))?;
        let mut context = Self::new(globals, config, books, terminal);
        context.config_store = Some(store.clone());
        if let Ok(names) = store.load_subnet_names(&context.globals.network).await {
            context
                .output
                .update_subnet_names(
                    names
                        .chain_values()
                        .values
                        .into_iter()
                        .map(|(netuid, name)| (netuid.get(), name)),
                )
                .map_err(|e| CliError::failure(e.to_string()))?;
        }
        Ok(context)
    }
    /// Connect through a supplied boundary, retaining started work until its
    /// receipt hooks and signer release complete, including after interruption.
    ///
    /// Interruption closes the client and drains the exact same boxed future;
    /// it never drops/restarts potentially transmitted work. The original result
    /// remains authoritative; the invocation latch supplies final status 130.
    /// Arbitrary work, native providers and blocked OS operations have no forced
    /// shutdown bound. Callers must not externally abort this coordinator.
    pub async fn run_with<T, F, Fut>(
        &self,
        connector: &dyn ConnectionFactory,
        work: F,
    ) -> Result<T, CliError>
    where
        F: FnOnce(Client) -> Fut,
        Fut: Future<Output = Result<T, CliError>>,
    {
        self.ensure_not_interrupted()?;
        let mut connecting = connector.connect(self.client_config()?);
        let connected = if let Some(cancel) = &self.interruption {
            tokio::select! {
                biased;
                // If both are ready, take ownership of the client and close it
                // below. A ready client must never disappear into the loser.
                result = &mut connecting => result,
                _ = cancel.cancelled() => return Err(CliError::aborted()),
            }
        } else {
            connecting.await
        };
        let client = connected.map_err(|error| {
            if self.is_interrupted() {
                error
            } else {
                error.for_network(&self.globals.network)
            }
        })?;
        if self.is_interrupted() {
            client.close().await;
            return Err(CliError::aborted());
        }
        // Construct once, on the heap, before entering select branches. Work is
        // also boxed at its creation to avoid duplicated large async stack slots.
        let mut execution = Box::pin(async {
            self.output
                .update_token_symbols(
                    client
                        .token_symbols()
                        .await
                        .into_iter()
                        .map(|(netuid, symbol)| (netuid.get(), symbol.into())),
                )
                .map_err(|e| CliError::failure(e.to_string()))?;
            self.ensure_not_interrupted()?;
            let fresh = match &self.config_store {
                Some(store) => store
                    .subnet_names_fresh(&self.globals.network)
                    .await
                    .unwrap_or(false),
                None => false,
            };
            self.ensure_not_interrupted()?;
            let mut names_task = if fresh {
                None
            } else {
                let source = client.clone();
                Some(SubnetNamesTask(tokio::spawn(async move {
                    rtao_reads::generated::interfaces::subnet_names(&source).await
                })))
            };
            self.ensure_not_interrupted()?;
            let result = Box::pin(work(client.clone())).await;
            if let Some(task) = names_task.as_mut() {
                if result.is_err() || self.is_interrupted() {
                    task.0.abort();
                    let _ = (&mut task.0).await;
                } else {
                    let names = if let Some(cancel) = &self.interruption {
                        tokio::select! {
                            biased;
                            _ = cancel.cancelled() => {
                                task.0.abort();
                                (&mut task.0).await
                            }
                            names = &mut task.0 => names,
                        }
                    } else {
                        (&mut task.0).await
                    };
                    if let Ok(Ok(names)) = names
                        && !self.is_interrupted()
                    {
                        self.output
                            .update_subnet_names(
                                names
                                    .iter()
                                    .map(|(netuid, name)| (netuid.get(), name.clone())),
                            )
                            .map_err(|e| CliError::failure(e.to_string()))?;
                        if let Some(store) = &self.config_store {
                            let _ = store
                                .save_subnet_names(&self.globals.network, names.into())
                                .await;
                        }
                    }
                }
            }
            result
        });
        let result = if let Some(cancel) = &self.interruption {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    // Publish happened without output/terminal locks. Closing
                    // interrupts RPC waits; retain this future for recovery.
                    client.close().await;
                    execution.await
                }
                result = &mut execution => result,
            }
        } else {
            execution.await
        };
        client.close().await;
        if self.is_interrupted() {
            result
        } else {
            result.map_err(|error| error.for_network(&self.globals.network))
        }
    }
}

impl AppContext {
    /// Confirm defaulted local or public target wallet selections before a
    /// command's own required-input round; return a pasted target when allowed.
    pub fn confirm_wallet(
        &mut self,
        options: &crate::prompt::WalletConfirmation,
        history: &mut crate::prompt::PromptHistory,
    ) -> Result<Option<AccountId>, CliError> {
        let lookup = crate::prompt::FsWalletPromptLookup::new(self.globals.wallet_path.clone())
            .map_err(|e| CliError::failure(e.to_string()))?;
        let mut selection = crate::prompt::WalletSelection {
            wallet_name: self.globals.wallet_name.clone(),
            hotkey_name: self.globals.hotkey_name.clone(),
            wallet_given: self.globals.wallet_given,
            hotkey_given: self.globals.hotkey_given,
            selected_accounts: Vec::new(),
        };
        let mut terminal = self.terminal.clone();
        let target = crate::prompt::confirm_wallet(
            &self.prompt_context(),
            &mut terminal,
            &mut selection,
            &self.books,
            &lookup,
            options,
            history,
        )
        .map_err(|e| CliError {
            code: e.exit_code(),
            ..crate::error::CliError::failure(e.to_string())
        })?;
        self.globals.wallet_name = selection.wallet_name;
        self.globals.hotkey_name = selection.hotkey_name;
        self.globals.wallet_given = selection.wallet_given;
        self.globals.hotkey_given = selection.hotkey_given;
        for (name, address) in selection.selected_accounts {
            self.output
                .name_address(&address, &name)
                .map_err(|e| CliError::failure(e.to_string()))?;
        }
        target
            .map(|address| {
                address
                    .parse()
                    .map_err(|error| CliError::input(format!("invalid target account: {error}")))
            })
            .transpose()
    }
    /// Resolve an ordinary target flag and register its public display name.
    /// Only omitted canonical key fields trigger the default-wallet round.
    /// An account-identity consumer: a receiving address names its account.
    pub fn resolve_target(
        &mut self,
        param: &str,
        value: Option<&str>,
        history: &mut crate::prompt::PromptHistory,
    ) -> Result<Option<AccountId>, CliError> {
        let Some(address) = self.resolve_target_text(param, value, history)? else {
            return Ok(None);
        };
        crate::books::account_of(&address).map(Some).map_err(|e| {
            CliError::input(format!(
                "cannot resolve {}: {e}",
                crate::books::address_cli_name(param)
            ))
        })
    }
    /// [`Self::resolve_target`] for an intent field: a complete receiving
    /// address is kept (canonical SS58 otherwise), so execution applies the
    /// recipient's registration guard, as Python v488's `resolve_address`.
    pub fn resolve_target_text(
        &mut self,
        param: &str,
        value: Option<&str>,
        history: &mut crate::prompt::PromptHistory,
    ) -> Result<Option<String>, CliError> {
        let mut supplied = value.map(str::to_owned);
        if supplied.is_none() && ["coldkey_ss58", "hotkey_ss58"].contains(&param) {
            let options = crate::prompt::WalletConfirmation {
                help: format!(
                    "Wallet whose {} this command targets.",
                    if param == "hotkey_ss58" {
                        "hotkey"
                    } else {
                        "coldkey"
                    }
                ),
                require_coldkey: param == "coldkey_ss58",
                hotkey_help: (param == "hotkey_ss58")
                    .then(|| "Hotkey this command targets.".into()),
                accept_address: true,
                ..Default::default()
            };
            if let Some(target) = self.confirm_wallet(&options, history)? {
                supplied = Some(target.to_string());
            }
        }
        let lookup = FsAccountLookup::new(self.globals.wallet_path.clone())
            .map_err(|e| CliError::failure(e.to_string()))?;
        let resolver = NameResolver::new(
            &self.books,
            &lookup,
            &self.globals.wallet_name,
            &self.globals.hotkey_name,
        );
        let resolved = resolver
            .resolve_address(param, supplied.as_deref())
            .map_err(|e| CliError::failure(e.to_string()))?;
        let Some(resolved) = resolved else {
            return Ok(None);
        };
        if let Some(name) = resolved.name {
            self.output
                .name_address(&resolved.address, &name)
                .map_err(|e| CliError::failure(e.to_string()))?;
        }
        let account = crate::books::account_of(&resolved.address).map_err(|e| {
            CliError::input(format!(
                "cannot resolve {}: {e}",
                crate::books::address_cli_name(param)
            ))
        })?;
        Ok(Some(
            if rtao_primitives::receiving::is_receiving_address(&resolved.address) {
                resolved.address
            } else {
                account.to_string()
            },
        ))
    }
    /// Confirm the signing wallet then run a real intent through the uniform
    /// mutation path. Saved multisig routing is attached by its CLI adapter.
    pub async fn submit(
        &mut self,
        client: &Client,
        intent: &dyn DynIntent,
        wait_for_finalization: bool,
        replay: Option<&str>,
        external: Option<&dyn ExternalSignerFactory>,
        history: &mut crate::prompt::PromptHistory,
    ) -> Result<Option<rtao_tx::ExtrinsicResult>, CliError> {
        self.submit_with_options(
            client,
            intent,
            SubmissionOptions {
                period: None,
                execution: None,
                wait_for_finalization,
                replay,
                hooks: None,
                ..Default::default()
            },
            external,
            history,
        )
        .await
    }
    /// Resolve the command route and retain recovery hooks for all approvals.
    pub async fn submit_with_options(
        &mut self,
        client: &Client,
        intent: &dyn DynIntent,
        options: SubmissionOptions<'_>,
        external: Option<&dyn ExternalSignerFactory>,
        history: &mut crate::prompt::PromptHistory,
    ) -> Result<Option<rtao_tx::ExtrinsicResult>, CliError> {
        if let Some(review) = options.review {
            review.validate(intent)?;
        }
        if let Some(owner) = history.protected_owner {
            return Err(CliError::input(format!(
                "prepared for protected account {owner}, but automatic protected routing is unavailable"
            )).with_help("use the protected account's approved proxy or announcement flow"));
        }
        let native = crate::signer_backends::NativeSignerFactory::new(self);
        let external = Some(external.unwrap_or(&native));
        let role = intent
            .signer_role_dyn()
            .map_err(|e| CliError::input(e.to_string()))?;
        self.confirm_wallet(
            &crate::prompt::WalletConfirmation {
                help: if role == SignerRole::Hotkey {
                    "Wallet containing the signing hotkey."
                } else {
                    "Wallet whose coldkey signs this transaction."
                }
                .into(),
                require_coldkey: role == SignerRole::Coldkey,
                ..Default::default()
            },
            history,
        )?;
        if !self.globals.signatories.is_empty()
            && self.books.multisig(&self.globals.wallet_name).is_none()
        {
            return Err(CliError::input(format!(
                "--signatory given, but -w {:?} is not in this environment's multisig book",
                self.globals.wallet_name
            )));
        }
        if self.books.multisig(&self.globals.wallet_name).is_some()
            && ![
                "multisig_approve",
                "multisig_cancel",
                "multisig_execute",
                "multisig_threshold_1",
            ]
            .contains(&intent.spec().name)
        {
            let cache = match &self.config_store {
                Some(store) => crate::call::FsRawCallCache::new(store.paths()),
                None => crate::call::FsRawCallCache::from_process()?,
            };
            return self
                .submit_saved_with_options(
                    client,
                    intent,
                    options,
                    &ExternalRoundFactory::new(external),
                    &cache,
                )
                .await;
        }
        crate::commands::proxy::check_controller_dispatch(self, client, role, intent.spec().name)
            .await?;
        let keys = self.signing_keys(role, external).await?;
        let result = self
            .perform_submission(
                client,
                intent,
                keys.as_ref(),
                SubmissionControl {
                    mev_shield_default: options.mev_shield_default,
                    period: options.period,
                    execution: options.execution,
                    wait_for_finalization: options.wait_for_finalization,
                    replan_owner_rate_limit: options.replan_owner_rate_limit.unwrap_or(true),
                    bind_reviewed_call: options.bind_reviewed_call,
                    deadline: options.deadline,
                    replay: options.replay,
                    hooks: options.hooks,
                    review: options.review,
                    factory: None,
                    external: self
                        .globals
                        .uses_external_signer()
                        .then_some(external)
                        .flatten(),
                },
            )
            .await;
        let release = if self.globals.uses_external_signer()
            && let Some(factory) = external
        {
            factory
                .release(
                    &self.globals,
                    keys.as_ref(),
                    match &result {
                        Ok(outcome) => outcome
                            .as_ref()
                            .is_some_and(|outcome| outcome.receipt.success),
                        Err(error) => error
                            .submitted_receipt
                            .as_deref()
                            .is_some_and(|receipt| receipt.success),
                    },
                )
                .await
        } else {
            Ok(())
        };
        // Release on refusal and preview too, preserving any submission error.
        let mut outcome = result?;
        if let Err(error) = release {
            match &mut outcome {
                Some(outcome) => outcome.release_error = Some(error),
                None => return Err(error),
            }
        }
        self.finish_direct_submission(
            client,
            intent,
            options.hooks,
            RootClaimSource::Factory(external),
            outcome,
        )
        .await
    }
}

impl AppContext {
    /// Resolve an external signing account without device/browser interaction.
    /// Explicit address > selected member > persisted address > Vault companion.
    pub fn external_signer_address(&self) -> Result<Option<AccountId>, CliError> {
        if !self.globals.uses_external_signer() {
            return Ok(None);
        }
        Ok(self.external_signer_account()?.map(|(account, _)| account))
    }

    /// The external signer's account and, for Polkadot Vault, the key scheme
    /// of the public wallet that named it (Python v488 `_vault_crypto_type`;
    /// a raw SS58 or contact is Sr25519). A receiving address cannot name an
    /// external signer, and Vault signs standard Sr25519/Ed25519 keys only.
    pub fn external_signer_account(
        &self,
    ) -> Result<Option<(AccountId, rtao_primitives::CryptoType)>, CliError> {
        use rtao_primitives::CryptoType;
        if !self.globals.uses_external_signer() {
            return Ok(None);
        }
        let vault = self.globals.uses_vault_signer();
        let lookup = FsAccountLookup::new(self.globals.wallet_path.clone())
            .map_err(|e| CliError::failure(e.to_string()))?;
        let refuse_receiving = |address: &str| -> CliError {
            if let Err(error) = rtao_primitives::receiving::parse_recipient(address) {
                return CliError::input(error.to_string());
            }
            CliError::input(if vault {
                VAULT_STANDARD_ONLY
            } else {
                "hashed receiving addresses cannot use an external signer backend"
            })
        };
        let wallet = |name: &str| -> Result<Option<(AccountId, CryptoType)>, CliError> {
            let Ok(reference) =
                rtao_wallet::WalletRef::new(name, "default", lookup.root().to_owned())
            else {
                return Ok(None);
            };
            let Ok(info) = reference.public_info(SignerRole::Coldkey) else {
                return Ok(None);
            };
            if vault && info.authority.is_some() {
                return Err(CliError::input(VAULT_STANDARD_ONLY));
            }
            Ok(Some((info.account, info.crypto_type)))
        };
        let resolve = |value: &str| -> Result<Option<(AccountId, CryptoType)>, CliError> {
            if rtao_primitives::receiving::is_receiving_address(value) {
                return Err(refuse_receiving(value));
            }
            if crate::books::is_bittensor_address(value) {
                return Ok(value
                    .parse()
                    .ok()
                    .map(|account| (account, CryptoType::Sr25519)));
            }
            if let Some(entry) = self.books.address_entry(value)
                && let Some(address) = entry.get("address").and_then(Value::as_str)
            {
                if rtao_primitives::receiving::is_receiving_address(address) {
                    return Err(refuse_receiving(address));
                }
                if let Ok(account) = address.parse() {
                    return Ok(Some((account, CryptoType::Sr25519)));
                }
            }
            wallet(value)
        };
        if let Some(explicit) = self
            .globals
            .signer_address
            .as_deref()
            .filter(|value| !value.is_empty())
        {
            return resolve(explicit);
        }
        if let Some(member) = self.globals.signatories.first()
            && let Some(address) = resolve(member)?
        {
            return Ok(Some(address));
        }
        if let Some(configured) = self
            .config
            .get("signer_address")
            .filter(|value| json_truthy(value))
        {
            let spelling = crate::globals::config_string(configured);
            if let Some(address) = resolve(&spelling)? {
                return Ok(Some(address));
            }
        }
        if vault {
            return wallet(&self.globals.wallet_name);
        }
        Ok(None)
    }
}

type SubnetNameMap = std::collections::BTreeMap<rtao_primitives::NetUid, String>;
struct SubnetNamesTask(tokio::task::JoinHandle<Result<SubnetNameMap, rtao_reads::ReadError>>);
impl Drop for SubnetNamesTask {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct PublicMemberKeys(AccountId);
impl rtao_signer::KeyView for PublicMemberKeys {
    fn coldkey_address(&self) -> Result<AccountId, rtao_signer::SignerError> {
        Ok(self.0)
    }
    fn hotkey_address(&self) -> Result<AccountId, rtao_signer::SignerError> {
        Ok(self.0)
    }
    fn hotkey_public_key(&self) -> Result<[u8; 32], rtao_signer::SignerError> {
        Ok(self.0.0)
    }
}
impl DynKeySource for PublicMemberKeys {
    fn signer_for<'a>(
        &'a self,
        _: SignerRole,
    ) -> rtao_signer::BoxFuture<'a, Result<Arc<dyn rtao_signer::Signer>, rtao_signer::SignerError>>
    {
        Box::pin(async {
            Err(rtao_signer::SignerError::KeyView(
                "public member view cannot sign".into(),
            ))
        })
    }
}
struct ExternalRoundFactory<'a> {
    external: Option<&'a dyn ExternalSignerFactory>,
    active: parking_lot::Mutex<std::collections::BTreeMap<(String, Option<AccountId>), Globals>>,
}
impl<'a> ExternalRoundFactory<'a> {
    fn new(external: Option<&'a dyn ExternalSignerFactory>) -> Self {
        Self {
            external,
            active: parking_lot::Mutex::new(std::collections::BTreeMap::new()),
        }
    }
}
fn member_globals(ctx: &AppContext, selection: &crate::call::SigningSelection) -> Globals {
    let mut globals = ctx.globals.clone();
    globals.wallet_name = selection.wallet.clone();
    globals.wallet_given = true;
    globals.signer_backend = Some(selection.backend.clone());
    globals.signer_address = selection.address.map(|account| account.to_string());
    globals
}
impl crate::call::RawSignerFactory for ExternalRoundFactory<'_> {
    fn set_summary(
        &self,
        selection: &crate::call::SigningSelection,
        keys: &dyn DynKeySource,
        summary: &str,
    ) {
        if crate::globals::normalize_signer_backend(&selection.backend) != "wallet"
            && let Some(factory) = self.external
        {
            factory.set_summary(keys, summary);
        }
    }
    fn source<'a>(
        &'a self,
        ctx: &'a AppContext,
        selection: &'a crate::call::SigningSelection,
    ) -> rtao_signer::BoxFuture<'a, Result<Arc<dyn DynKeySource>, CliError>> {
        Box::pin(async move {
            if crate::globals::normalize_signer_backend(&selection.backend) == "wallet" {
                return crate::call::RawSignerFactory::source(
                    &crate::call::WalletSignerFactory,
                    ctx,
                    selection,
                )
                .await;
            }
            let factory = self.external.ok_or_else(|| {
                CliError::failure(format!(
                    "{} signing requires its enabled CLI backend",
                    selection.backend
                ))
            })?;
            let globals = member_globals(ctx, selection);
            let keys = factory.keys(&globals, SignerRole::Coldkey).await?;
            self.active
                .lock()
                .insert((selection.backend.clone(), selection.address), globals);
            Ok(keys)
        })
    }
    fn release<'a>(
        &'a self,
        selection: &'a crate::call::SigningSelection,
        source: &'a dyn DynKeySource,
        success: bool,
    ) -> rtao_signer::BoxFuture<'a, Result<(), CliError>> {
        Box::pin(async move {
            let globals = self
                .active
                .lock()
                .remove(&(selection.backend.clone(), selection.address));
            if let (Some(factory), Some(globals)) = (self.external, globals) {
                factory.release(&globals, source, success).await?;
            }
            Ok(())
        })
    }
}
impl AppContext {
    /// Dispatch a semantic intent through the configured saved multisig.
    /// Public previews never acquire a signing source. After confirmation,
    /// rounds reuse one inner call and stop when it executes or fails.
    pub async fn submit_saved_with_factory(
        &self,
        client: &Client,
        intent: &dyn DynIntent,
        wait_for_finalization: bool,
        replay: Option<&str>,
        factory: &dyn crate::call::RawSignerFactory,
        cache: &dyn crate::call::RawCallCache,
    ) -> Result<Option<rtao_tx::ExtrinsicResult>, CliError> {
        self.submit_saved_with_options(
            client,
            intent,
            SubmissionOptions {
                period: None,
                execution: None,
                wait_for_finalization,
                replay,
                hooks: None,
                ..Default::default()
            },
            factory,
            cache,
        )
        .await
    }
    /// Dispatch saved approvals with recovery hooks on each actual round.
    pub async fn submit_saved_with_options(
        &self,
        client: &Client,
        intent: &dyn DynIntent,
        options: SubmissionOptions<'_>,
        factory: &dyn crate::call::RawSignerFactory,
        cache: &dyn crate::call::RawCallCache,
    ) -> Result<Option<rtao_tx::ExtrinsicResult>, CliError> {
        use crate::call::MultisigFollowup;
        if let Some(review) = options.review {
            review.validate(intent)?;
        }
        let role = intent
            .signer_role_dyn()
            .map_err(|e| CliError::input(e.to_string()))?;
        crate::commands::proxy::check_controller_dispatch(self, client, role, intent.spec().name)
            .await?;
        let raw = crate::call::resolve_preset(self, &self.globals.wallet_name)?;
        let announcement = intent.spec().name == "execute_proxy_announced";
        let rounds = if announcement {
            if role != SignerRole::Coldkey {
                return Err(CliError::input(
                    "announcement execution requires a coldkey fee payer",
                ));
            }
            vec![crate::call::announcement_payer(self, &raw)?]
        } else {
            crate::call::plan_rounds(self, Some(&raw), SignerRole::Coldkey, None)?
        };
        // Each round's review decides its Shield route (D-159).
        let group = rtao_intents::executor(client.clone())
            .with_auto_shield(false)
            .multisig_with_mode(&raw.signatories, raw.threshold, raw.account_mode)
            .await
            .map_err(CliError::transaction)?;
        if announcement {
            let selection = rounds
                .first()
                .ok_or_else(|| CliError::input("missing announcement payer"))?;
            let member = selection
                .address
                .ok_or_else(|| CliError::input("missing announcement fee payer address"))?;
            let mut payer = self.clone();
            payer.globals = member_globals(self, selection);
            payer.globals.signatories.clear();
            payer.globals.proxy_for = Some("self".into());
            payer.globals.force_proxy_type = None;
            let outcome = payer
                .perform_submission(
                    client,
                    intent,
                    &PublicMemberKeys(member),
                    SubmissionControl {
                        mev_shield_default: options.mev_shield_default,
                        period: options.period,
                        execution: None,
                        wait_for_finalization: options.wait_for_finalization,
                        replan_owner_rate_limit: false,
                        bind_reviewed_call: true,
                        deadline: options.deadline,
                        replay: options.replay,
                        hooks: options.hooks,
                        review: options.review,
                        factory: Some(MemberSource {
                            factory,
                            selection,
                            wallet_name: &self.globals.wallet_name,
                            approval: None,
                        }),
                        external: None,
                    },
                )
                .await?;
            return payer.finish_submission(intent, outcome).await;
        }
        if role == SignerRole::Hotkey {
            self.output.message(&format!("note: {} runs with the multisig account as its hotkey — {} ({}) must be the registered hotkey on-chain",intent.spec().name,self.globals.wallet_name,group.address)).map_err(|error|CliError::failure(error.to_string()))?;
        }
        // Selected members already carry their public identity. Register every
        // wallet-backed round before books can claim a later member's name;
        // previews never need a signing source or a counterpart hotkey lookup.
        for selection in &rounds {
            if crate::globals::normalize_signer_backend(&selection.backend) == "wallet"
                && let Some(member) = selection.address
            {
                let address = member.to_string();
                let _ = self.output.name_address(&address, &selection.wallet);
                let _ = self
                    .output
                    .classify_address(&address, crate::books::AccountKind::Coldkey);
            }
        }
        let mut inner: Option<crate::multisig::ReviewedInnerCall> = None;
        let mut opening: Option<rtao_runtime::models::MultisigTimepoint> = None;
        let mut last: Option<(rtao_tx::ExtrinsicResult, ShieldChoice, bool)> = None;
        let attempt = async {
            for (index, selection) in rounds.iter().enumerate() {
                if let Some((receipt, ..)) = &last {
                    if crate::call::multisig_executed(receipt) || !receipt.success {
                        break;
                    }
                    crate::call::await_pending_visible(
                        client,
                        &group,
                        inner
                            .as_ref()
                            .ok_or_else(|| {
                                CliError::failure("approval has no retained inner call")
                            })?
                            .call(),
                    )
                    .await?;
                }
                let member = selection
                    .address
                    .ok_or_else(|| CliError::input("multisig member has no public account"))?;
                let mut round = self.clone();
                round.globals = member_globals(self, selection);
                round.globals.assume_yes = self.globals.assume_yes || index > 0;
                // Scheme is public companion data. Non-file test/external sources
                // use the same sr25519 fee-probe default as the transaction layer.
                let crypto =
                    if crate::globals::normalize_signer_backend(&selection.backend) == "wallet" {
                        Wallet::new(
                            &selection.wallet,
                            &self.globals.hotkey_name,
                            &self.globals.wallet_path,
                        )
                        .ok()
                        .and_then(|wallet| wallet.public_info(SignerRole::Coldkey).ok())
                        .map(|info| info.crypto_type)
                        .unwrap_or(rtao_primitives::CryptoType::Sr25519)
                    } else {
                        rtao_primitives::CryptoType::Sr25519
                    };
                let adapter = crate::multisig::SemanticMultisig::new(
                    intent,
                    client,
                    group.clone(),
                    member,
                    crypto,
                    inner.clone(),
                )
                .await
                .map_err(|error| CliError::transaction(error.into()))?;
                let adapter = if index > 0 && raw.threshold >= 2 {
                    adapter.with_opening_timepoint(opening.clone().ok_or_else(|| {
                        CliError::failure(
                            "cannot continue approvals without a verified opening timepoint",
                        )
                    })?)
                } else {
                    adapter
                };
                let public = PublicMemberKeys(member);
                if !self.globals.dry_run {
                    self.output
                        .step(
                            &format!("approval {} of {}", index + 1, raw.threshold),
                            &format!("{} via {}", selection.display_wallet(), selection.backend),
                            crate::output::StepState::Running,
                        )
                        .map_err(|error| CliError::failure(error.to_string()))?;
                }
                let receipt = round
                    .perform_submission(
                        client,
                        &adapter,
                        &public,
                        SubmissionControl {
                            mev_shield_default: options.mev_shield_default,
                            period: options.period,
                            execution: None,
                            wait_for_finalization: options.wait_for_finalization,
                            // A failed inner call can consume the pending operation.
                            // Retrying this approval could open a new one (D-041).
                            replan_owner_rate_limit: false,
                            bind_reviewed_call: options.bind_reviewed_call,
                            deadline: options.deadline,
                            replay: options.replay,
                            hooks: options.hooks,
                            review: options.review,
                            factory: Some(MemberSource {
                                factory,
                                selection,
                                wallet_name: &self.globals.wallet_name,
                                approval: Some(&group),
                            }),
                            external: None,
                        },
                    )
                    .await?;
                let Some(outcome) = receipt else {
                    return Ok(None);
                };
                let shield = outcome.shield;
                let required_shield = outcome.required_shield;
                let mut receipt = outcome.receipt;
                // Retain every known on-chain result before any fallible local
                // post-processing, including an external signer's close failure.
                last = Some((receipt.clone(), shield, required_shield));
                if let Some(error) = outcome.hook_error {
                    return Err(known_receipt_error(error, &receipt));
                }
                let actual = adapter
                    .reviewed_call()
                    .map_err(|error| CliError::failure(error.to_string()))?
                    .ok_or_else(|| {
                        CliError::failure(
                            "approval completed without retaining its inner call bytes",
                        )
                    })?;
                if inner.is_none() {
                    inner = Some(actual.clone());
                }
                if receipt.success && raw.threshold >= 2 {
                    let spec = crate::call::decode_multisig_call_spec(
                        client,
                        actual.call(),
                        SignerRole::Coldkey,
                    )
                    .await;
                    if let Ok(followup) = crate::call::multisig_followup_for_spec(
                        &round,
                        client,
                        MultisigFollowup {
                            spec: &spec,
                            group: &raw,
                            multisig: &group,
                            call: actual.call(),
                            result: &receipt,
                        },
                        cache,
                    )
                    .await
                    {
                        receipt.data.insert("multisig_followup".into(), followup);
                    }
                }
                let executed = crate::call::multisig_executed(&receipt);
                let succeeded = receipt.success;
                // The enriched form is an optional update after the raw
                // result has already been persisted, even if closing failed.
                last = Some((receipt.clone(), shield, required_shield));
                if let Some(hooks) = options.hooks {
                    hooks.after_followup(&receipt).await?;
                }
                if succeeded && let Some(error) = outcome.release_error {
                    last = Some((receipt, shield, required_shield));
                    return Err(error);
                }
                last = Some((receipt, shield, required_shield));
                if !succeeded {
                    break;
                }
                if index == 0 && index + 1 < rounds.len() && raw.threshold >= 2 && !executed {
                    opening = Some(crate::call::approval_timepoint(
                        last.as_ref()
                            .map(|(receipt, ..)| receipt)
                            .ok_or_else(|| CliError::failure("missing retained approval result"))?,
                        &group,
                        actual.call(),
                    )?);
                }
                if index + 1 < rounds.len() && !executed {
                    self.output
                        .message(&format!(
                            "approval {} of {} submitted",
                            index + 1,
                            raw.threshold
                        ))
                        .map_err(|error| CliError::failure(error.to_string()))?;
                }
                if executed {
                    break;
                }
            }
            Ok(last.take())
        }
        .await;
        let (result, shield, required_shield) = match attempt {
            Ok(Some(result)) => result,
            Ok(None) => return Ok(None),
            Err(mut error) => {
                let retained = error
                    .submitted_receipt
                    .as_deref()
                    .or_else(|| last.as_ref().map(|(receipt, ..)| receipt));
                if let Some(receipt) = retained {
                    let hash = inner
                        .as_ref()
                        .map(|call| format!("0x{}", hex::encode(call.call().hash())))
                        .or_else(|| {
                            receipt
                                .data
                                .get("multisig_call_hash")
                                .and_then(Value::as_str)
                                .map(str::to_owned)
                        });
                    let state = if crate::call::multisig_executed(receipt) {
                        "the call already executed; do not submit it again"
                    } else if receipt.success {
                        "the earlier approval(s) may remain pending; `rtao multisig pending` shows co-signer commands to finish or cancel"
                    } else {
                        "the last approval failed; inspect its on-chain result before retrying"
                    };
                    let recovery = match hash {
                        Some(hash) => format!("{state} (call hash {hash})"),
                        None => state.to_owned(),
                    };
                    error.help = Some(match error.help.take() {
                        Some(help) => format!("{help}; {recovery}"),
                        None => recovery,
                    });
                }
                return Err(error);
            }
        };
        let rendered = if result.success && intent.spec().name == "register_subnet" {
            self.output.registration_result(&result)
        } else {
            self.output.result_with_shield_context(
                &result,
                &format!("submitted {}", intent.spec().name),
                shield.enabled,
                required_shield,
            )
        };
        if !rendered
            .map_err(|error| known_receipt_error(CliError::failure(error.to_string()), &result))?
        {
            return Err(CliError::failure(""));
        }
        Ok(Some(result))
    }
}
