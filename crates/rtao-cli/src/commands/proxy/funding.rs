// Derived from RaoFoundation/subtensor sdk/python/bittensor/protected_funding.py and sdk/bittensor-core/src/policy/protected.rs @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
//! Read-only controller funding estimates for a finalized protected account.

use rtao_client::{ProbeSigner, Snapshot, ViewExt};
use rtao_core::DynValue;
use rtao_primitives::{
    AccountId, AuthorityType, CryptoType, H256, IntoCoreValue, NetUid, TaoBalance,
    receiving::{descriptor_account, descriptor_bytes},
};
use rtao_reads::reads::owner::ProxyAnnouncements;
use rtao_runtime::{
    calls::{balances, proxy, subtensor_module, utility},
    constants,
    models::ProxyType,
    storage,
};
use serde_json::{Value, json};

/// Gross transfers in the current queue, never a credit against the funding
/// target. Missing bytes and transfers of an entire balance are independent.
#[derive(Default)]
pub(super) struct PendingRefills {
    rao: u128,
    unbounded: bool,
    unknown: bool,
}

impl PendingRefills {
    pub(super) fn observe(&mut self, call: Option<&Value>, controller: AccountId) {
        let Some(call) = call else {
            self.unknown = true;
            return;
        };
        let mut stack = vec![call];
        while let Some(call) = stack.pop() {
            let arg = |name: &str| {
                call["call_args"]
                    .as_array()?
                    .iter()
                    .find(|arg| arg["name"] == name)?
                    .get("value")
            };
            match (call["call_module"].as_str(), call["call_function"].as_str()) {
                (Some("Utility"), Some("batch" | "batch_all" | "force_batch")) => {
                    if let Some(calls) = arg("calls").and_then(Value::as_array) {
                        stack.extend(calls);
                    } else {
                        self.unknown = true;
                    }
                }
                (
                    Some("Balances"),
                    Some(op @ ("transfer_allow_death" | "transfer_keep_alive" | "transfer_all")),
                ) => {
                    let Some(dest) = arg("dest")
                        .and_then(Value::as_str)
                        .and_then(|dest| dest.parse::<AccountId>().ok())
                    else {
                        self.unknown = true;
                        continue;
                    };
                    if dest != controller {
                        continue;
                    }
                    if op == "transfer_all" {
                        self.unbounded = true;
                    } else if let Some(amount) = arg("value").and_then(Value::as_u64) {
                        // Each value is u64 and the queue and encoded batches are bounded.
                        self.rao += u128::from(amount);
                    } else {
                        self.unknown = true;
                    }
                }
                // These wrappers may change the origin or defer execution.
                // Treating their inner transfers as a direct refill is unsafe.
                (Some("Proxy" | "Utility" | "Multisig" | "Scheduler"), _)
                | (None, _)
                | (_, None) => self.unknown = true,
                _ => {}
            }
        }
    }

    pub(super) fn report(&self, json_mode: bool) -> Value {
        if json_mode {
            return json!({"rao":self.rao,"unbounded":self.unbounded,"unknown":self.unknown});
        }
        let mut text = format!("{} rao in fixed transfers", self.rao);
        if self.unbounded {
            text.push_str(", plus a transfer of the remaining balance");
        }
        if self.unknown {
            text.push_str(". Some announcements could not be verified");
        }
        json!(text)
    }
}

struct Budget {
    free: u64,
    frozen: u64,
    reserved: u64,
    count: u32,
    deposit: u64,
    base: u64,
    factor: u64,
    existential: u64,
    announce: u64,
    transfer: u64,
    staking: u64,
}

impl Budget {
    fn reserve(&self, extra: u32) -> u128 {
        // The count is u32 and chain amounts are u64. Widen before multiplying
        // so even an estimate larger than the entire supply stays exact.

        (u128::from(self.base)
            + u128::from(self.factor) * (u128::from(self.count) + u128::from(extra)))
        .saturating_sub(u128::from(self.deposit))
    }
    fn recommended(&self, transfers: u32, stakes: u32) -> u128 {
        let transfer = u128::from(self.announce) + u128::from(self.transfer);
        let staking = u128::from(self.announce) + u128::from(self.staking);
        u128::from(self.existential)
            + (self.reserve(transfers) + u128::from(transfers) * transfer)
                .max(self.reserve(stakes) + u128::from(stakes) * staking)
    }
    fn available(&self) -> u128 {
        u128::from(self.free.saturating_sub(self.frozen))
    }
    fn top_up(&self) -> u128 {
        self.recommended(20, 10).saturating_sub(self.available())
    }
    fn report(&self, controller: AccountId, signature: &str, json_mode: bool) -> Value {
        let transfer = u128::from(self.announce) + u128::from(self.transfer);
        let staking = u128::from(self.announce) + u128::from(self.staking);
        let ed = u128::from(self.existential);
        let target = self.recommended(20, 10);
        let warning = self.recommended(5, 2);
        let available = self.available();
        let low = available < warning;
        let can_announce = available >= self.reserve(1) + transfer + ed;
        if !json_mode {
            let tao = |rao: u128| format!("{}.{:09} TAO", rao / 1_000_000_000, rao % 1_000_000_000);
            let warning = if low { "Low controller funds. " } else { "" };
            return json!(format!(
                "{warning}Available {}, reserved {}, recommended {}. Next announcement deposit {}. Can announce {}. Fees are estimates.",
                tao(available),
                tao(self.reserved.into()),
                tao(target),
                tao(self.reserve(1)),
                if can_announce { "yes" } else { "no" }
            ));
        }
        json!({
            "controller":controller, "fee_payer":controller, "estimate":true,
            "signature_estimate":signature,
            "fee_scope":"controller; multisig signatories also need their own fees",
            "free_rao":self.free, "reserved_rao":self.reserved, "frozen_rao":self.frozen,
            "available_rao":available, "announcement_deposit_rao":self.deposit,
            "next_announcement_deposit_rao":self.reserve(1), "existential_deposit_rao":ed,
            "transfer_fee_rao":transfer, "staking_fee_rao":staking,
            "target_rao":target, "warning_rao":warning, "low":low,
            "top_up_rao":self.top_up(),
            "can_announce":can_announce,
        })
    }
}

async fn registered(
    state: &Snapshot,
    controller: AccountId,
) -> Result<Option<(AuthorityType, Vec<u8>)>, &'static str> {
    use storage::hashed_accounts::{ACCOUNTS, ML_DSA_ACCOUNTS};
    for (post_quantum, registry) in [(true, &ML_DSA_ACCOUNTS), (false, &ACCOUNTS)] {
        let Some(record) = state
            .storage(registry, (controller,))
            .await
            .map_err(|_| "controller registration unavailable")?
        else {
            continue;
        };
        let invalid = "invalid controller registration";
        let descriptor = descriptor_bytes(&record.to_json()["descriptor"]).map_err(|_| invalid)?;
        let kind = AuthorityType::from_descriptor(&descriptor).ok_or(invalid)?;
        if kind.is_post_quantum() != post_quantum
            || descriptor_account(&descriptor).map_err(|_| invalid)? != controller
        {
            return Err(invalid);
        }
        return Ok(Some((kind, descriptor)));
    }
    Ok(None)
}

pub(super) async fn estimate(
    state: &Snapshot,
    controller: AccountId,
    pure: AccountId,
    queue: &ProxyAnnouncements,
    json_mode: bool,
) -> Result<Value, &'static str> {
    let (budget, signature) = quote(state, controller, pure, queue).await?;
    Ok(budget.report(controller, &signature, json_mode))
}

pub(super) async fn top_up(
    state: &Snapshot,
    controller: AccountId,
    pure: AccountId,
    queue: &ProxyAnnouncements,
) -> Result<u64, &'static str> {
    let (budget, _) = quote(state, controller, pure, queue).await?;
    u64::try_from(budget.top_up()).map_err(|_| "controller top-up exceeds the chain balance range")
}

async fn quote(
    state: &Snapshot,
    controller: AccountId,
    pure: AccountId,
    queue: &ProxyAnnouncements,
) -> Result<(Budget, String), &'static str> {
    let runtime = state
        .state_runtime()
        .await
        .map_err(|_| "state runtime unavailable")?;
    if runtime.stamp() != state.block().runtime.stamp() {
        return Err("runtime upgrade at finalized block");
    }
    let descriptor = registered(state, controller).await?;
    let (signer, signature) = match &descriptor {
        Some((kind, descriptor)) => (
            ProbeSigner::Authority {
                kind: *kind,
                descriptor,
            },
            format!("registered controller signature type {}", kind.code()),
        ),
        None => (
            ProbeSigner::Classical(CryptoType::Sr25519),
            "standard sr25519 envelope; multisig members pay their own fees".to_owned(),
        ),
    };
    let account = state
        .storage(&storage::system::ACCOUNT, (controller,))
        .await
        .map_err(|_| "controller balance unavailable")?
        .to_json();
    let amount = |key: &str| {
        account["data"][key]
            .as_u64()
            .ok_or("invalid controller balance")
    };
    let (base, factor, existential) = futures::try_join!(
        state.constant(&constants::proxy::ANNOUNCEMENT_DEPOSIT_BASE),
        state.constant(&constants::proxy::ANNOUNCEMENT_DEPOSIT_FACTOR),
        state.constant(&constants::balances::EXISTENTIAL_DEPOSIT),
    )
    .map_err(|_| "deposit constants unavailable")?;

    // Both execution samples include the possible refill in an atomic batch.
    let address = |id: AccountId| DynValue::new(id.into_core_value());
    let sample = TaoBalance(1_000_000_000);
    let transfer = balances::transfer_keep_alive(address(controller), sample)
        .compose(&runtime)
        .map_err(|_| "sample transfer unavailable")?;
    let staking = subtensor_module::add_stake(controller, NetUid::ROOT, sample)
        .compose(&runtime)
        .map_err(|_| "sample stake unavailable")?;
    let execute = |inner| {
        let batch = utility::batch_all(vec![transfer.clone(), inner])
            .compose(&runtime)
            .map_err(|_| "sample batch unavailable")?;
        proxy::proxy_announced(
            address(controller),
            address(pure),
            Some(ProxyType::Any),
            batch,
        )
        .compose(&runtime)
        .map_err(|_| "sample execution unavailable")
    };
    let announce = proxy::announce(address(pure), H256([0; 32]))
        .compose(&runtime)
        .map_err(|_| "sample announcement unavailable")?;
    let (announce, transfer, staking) = futures::try_join!(
        state.estimate_weight_as(announce, controller, signer),
        state.estimate_weight_as(execute(transfer.clone())?, controller, signer),
        state.estimate_weight_as(execute(staking)?, controller, signer),
    )
    .map_err(|_| "controller fee estimate unavailable")?;
    let budget = Budget {
        free: amount("free")?,
        reserved: amount("reserved")?,
        frozen: amount("frozen")?,
        count: u32::try_from(queue.announcements.len())
            .map_err(|_| "invalid announcement count")?,
        deposit: queue.deposit.rao,
        base: base.0,
        factor: factor.0,
        existential: existential.0,
        announce: announce.partial_fee,
        transfer: transfer.partial_fee,
        staking: staking.partial_fee,
    };
    Ok((budget, signature))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_refills_keep_fixed_whole_balance_and_unknown_separate() {
        let controller = AccountId([1; 32]);
        let transfer = json!({"call_module":"Balances","call_function":"transfer_keep_alive",
            "call_args":[{"name":"dest","value":controller},{"name":"value","value":u64::MAX}]});
        let all = json!({"call_module":"Balances","call_function":"transfer_all",
            "call_args":[{"name":"dest","value":controller}]});
        let batch = json!({"call_module":"Utility","call_function":"batch",
            "call_args":[{"name":"calls","value":[transfer,all,transfer]}]});
        let mut total = PendingRefills::default();
        total.observe(Some(&batch), controller);
        let amount = 2 * u128::from(u64::MAX);
        assert_eq!(
            total.report(true),
            json!({"rao":amount,"unbounded":true,"unknown":false})
        );
        for opaque in [
            None,
            Some(
                json!({"call_module":"Proxy","call_function":"proxy","call_args":[{"name":"call","value":transfer}]}),
            ),
            Some(
                json!({"call_module":"Balances","call_function":"transfer_keep_alive","call_args":[]}),
            ),
        ] {
            let mut partial = PendingRefills::default();
            partial.observe(opaque.as_ref(), controller);
            assert_eq!(
                partial.report(true),
                json!({"rao":0,"unbounded":false,"unknown":true})
            );
        }
        total.observe(None, controller);
        let human = total.report(false);
        let text = human.as_str().unwrap_or_default();
        assert!(text.contains(&amount.to_string()));
        assert!(text.contains("remaining balance"));
        assert!(text.contains("could not be verified"));
    }

    fn budget() -> Budget {
        Budget {
            free: 0,
            frozen: 0,
            reserved: 93_000_000,
            count: 0,
            deposit: 0,
            base: 36_000_000,
            factor: 68_000_000,
            existential: 500,
            announce: 1000,
            transfer: 2000,
            staking: 5000,
        }
    }

    #[test]
    fn controller_reserve_and_spendable_balance_match_the_funding_policy() {
        let mut plan = budget();
        let report = |b: &Budget| b.report(AccountId([1; 32]), "sample", true);
        let human = plan.report(AccountId([1; 32]), "sample", false);
        let text = human.as_str().unwrap_or_default();
        assert!(text.starts_with("Low controller funds."));
        assert!(text.contains("recommended 1.396060500 TAO"));
        assert!(text.contains("Can announce no."));
        let first = report(&plan);
        assert_eq!(first["target_rao"], 1_396_060_500);
        assert_eq!(first["warning_rao"], 376_015_500);
        assert_eq!(first["next_announcement_deposit_rao"], 104_000_000);
        assert_eq!(first["low"], true);
        assert_eq!(first["can_announce"], false);
        plan.free = 500_000_000;
        plan.frozen = 450_000_000;
        plan.reserved = 1_000_000_000_000;
        let frozen = report(&plan);
        assert_eq!(frozen["available_rao"], 50_000_000);
        assert_eq!(frozen["top_up_rao"], 1_346_060_500);
        plan.count = 1;
        plan.deposit = 104_000_000;
        let credited = report(&plan);
        assert_eq!(credited["next_announcement_deposit_rao"], 68_000_000);
        assert_eq!(credited["target_rao"], 1_360_060_500);
        plan.frozen = 0;
        for (free, can_announce, low) in [
            (68_003_499, false, true),
            (68_003_500, true, true),
            (340_015_500, true, false),
        ] {
            plan.free = free;
            let quote = report(&plan);
            assert_eq!(quote["low"], low);
            assert_eq!(quote["can_announce"], can_announce);
        }
        plan.free = u64::MAX;
        assert_eq!(report(&plan)["top_up_rao"], 0);
    }

    #[test]
    fn staking_can_dominate_the_budget_without_wrapping() {
        let mut plan = budget();
        plan.deposit = u64::MAX;
        plan.staking = u64::MAX;
        plan.frozen = 1;
        let quote = plan.report(AccountId([1; 32]), "sample", true);
        let fee = u128::from(u64::MAX) + 1000;
        assert_eq!(quote["next_announcement_deposit_rao"], 0);
        assert_eq!(quote["available_rao"], 0);
        assert_eq!(quote["target_rao"], json!(10 * fee + 500));
        assert_eq!(quote["warning_rao"], json!(2 * fee + 500));
        plan.count = u32::MAX;
        plan.factor = u64::MAX;
        assert!(
            plan.report(AccountId([1; 32]), "sample", true)["target_rao"]
                .as_number()
                .and_then(serde_json::Number::as_u128)
                .is_some_and(|n| n > u128::from(u64::MAX))
        );
    }
}
