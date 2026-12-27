// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/{commands/proxy.py,protected.py} @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
//! Post-migration controller funding from a separate local wallet.

use super::{context_paths, failure, funding, protected, show_detail};
use crate::{
    books::{AccountLookup, FsAccountLookup, account_of},
    context::{
        AppContext, CommandReview, ExternalSignerFactory, PlanCheck, SubmissionHooks,
        SubmissionOptions,
    },
    error::CliError,
    prompt::PromptHistory,
};
use rtao_client::{BlockRef, Client};
use rtao_primitives::{AccountId, Balance, Tao};
use rtao_reads::reads::{
    m6_accounts::coldkey_swap_announcement,
    owner::{proxies, proxy_announcements},
};
use rtao_runtime::models::ProxyType;
use rtao_signer::BoxFuture;
use rtao_tx::{ExtrinsicResult, Plan};
use serde_json::json;

#[derive(Debug, PartialEq)]
struct TopUp {
    controller: AccountId,
    pure: AccountId,
    payer: AccountId,
    rao: u64,
}

async fn prepare(ctx: &AppContext, client: &Client, from_wallet: &str) -> Result<TopUp, CliError> {
    let genesis = format!("0x{}", hex::encode(client.genesis().0));
    let row =
        protected::saved_binding(&context_paths(ctx)?, &ctx.globals.wallet_name, &genesis).await?;
    let status = &row["coldkey_swap"]["status"];
    if status != "swapped" && !(status.is_null() && row["setup"]["status"] == "ready") {
        return Err(CliError::input(
            "complete the coldkey migration before funding the controller",
        ));
    }
    let controller = protected::binding_account(&row, "controller_ss58")?;
    let pure = protected::binding_account(&row, "protected_ss58")?;
    let swap = &row["coldkey_swap"];
    if !swap["new_coldkey_ss58"].is_null()
        && protected::binding_account(swap, "new_coldkey_ss58")? != pure
    {
        return Err(CliError::input(
            "saved migration destination differs from the protected account",
        ));
    }
    let wallets = FsAccountLookup::new(ctx.globals.wallet_path.clone()).map_err(failure)?;
    let coldkey =
        |name: &str| account_of(&wallets.coldkey(name).map_err(failure)?).map_err(failure);
    let selected = match protected::multisig_controller(ctx)? {
        Some((account, _)) => account,
        None => coldkey(&ctx.globals.wallet_name)?,
    };
    if selected != controller || controller == pure {
        return Err(CliError::input(
            "saved controller does not match the selected protected wallet",
        ));
    }
    let payer = coldkey(from_wallet)?;
    if payer == controller || payer == pure {
        return Err(CliError::input(
            "choose a separate funding account with --from-wallet",
        ));
    }
    let state = client.at(BlockRef::Finalized).await?;
    let (grants, swap, queue) = futures::try_join!(
        proxies(&state, pure),
        coldkey_swap_announcement(&state, controller),
        proxy_announcements(&state, controller),
    )?;
    if protected::grant_delay(&grants, controller, ProxyType::Any).is_none() {
        return Err(CliError::input(
            "controller has no live Any grant on the protected account",
        ));
    }
    if swap.is_some() {
        return Err(CliError::input(
            "resolve the controller's coldkey swap before funding it",
        ));
    }
    let rao = funding::top_up(&state, controller, pure, &queue)
        .await
        .map_err(failure)?;
    Ok(TopUp {
        controller,
        pure,
        payer,
        rao,
    })
}

struct FundingGuard<'a> {
    ctx: &'a AppContext,
    client: &'a Client,
    from_wallet: &'a str,
    reviewed: TopUp,
    forwarded: Option<&'a dyn SubmissionHooks>,
}

impl SubmissionHooks for FundingGuard<'_> {
    fn review_plan<'a>(
        &'a self,
        plan: &'a Plan,
    ) -> BoxFuture<'a, Result<Option<PlanCheck>, CliError>> {
        Box::pin(async move {
            if plan.op != "transfer" || plan.signer_address != self.reviewed.payer {
                return Err(CliError::input(
                    "controller funding requires a direct transfer from the selected payer",
                ));
            }
            match self.forwarded {
                Some(h) => h.review_plan(plan).await,
                None => Ok(None),
            }
        })
    }
    fn before_submit(&self) -> BoxFuture<'_, Result<(), CliError>> {
        Box::pin(async {
            Err(CliError::failure(
                "controller funding requires a reviewed plan",
            ))
        })
    }
    fn before_submit_with_plan<'a>(
        &'a self,
        plan: &'a Plan,
    ) -> BoxFuture<'a, Result<(), CliError>> {
        Box::pin(async move {
            if self.reviewed != prepare(self.ctx, self.client, self.from_wallet).await? {
                return Err(CliError::input(
                    "controller funding changed during review. Run proxy fund again",
                ));
            }
            match self.forwarded {
                Some(h) => h.before_submit_with_plan(plan).await,
                None => Ok(()),
            }
        })
    }
    fn on_result<'a>(&'a self, result: &'a ExtrinsicResult) -> BoxFuture<'a, Result<(), CliError>> {
        Box::pin(async move {
            match self.forwarded {
                Some(h) => h.on_result(result).await,
                None => Ok(()),
            }
        })
    }
}

pub(super) async fn execute(
    ctx: &AppContext,
    client: &Client,
    from_wallet: &str,
    options: SubmissionOptions<'_>,
    external: Option<&dyn ExternalSignerFactory>,
    history: &mut PromptHistory,
) -> Result<Option<ExtrinsicResult>, CliError> {
    let mut payer = protected::payer_context(ctx, Some(from_wallet), "--from-wallet")?;
    let reviewed = prepare(ctx, client, from_wallet).await?;
    if reviewed.rao == 0 {
        show_detail(
            ctx,
            "Controller already has the recommended funding",
            json!({"controller":reviewed.controller,"top_up_rao":0}),
        )?;
        return Ok(None);
    }
    let transfer = rtao_intents::Transfer {
        dest_ss58: reviewed.controller.into(),
        amount_tao: Balance::<Tao>::from_rao(reviewed.rao).into(),
        keep_alive: true,
        hashed_descriptor: None,
    };
    let review = CommandReview::new(
        &transfer,
        format!(
            "Fund protected-account controller {} with {}.{:09} TAO from {}",
            reviewed.controller,
            reviewed.rao / 1_000_000_000,
            reviewed.rao % 1_000_000_000,
            reviewed.payer
        ),
        vec![],
    );
    let guard = FundingGuard {
        ctx,
        client,
        from_wallet,
        reviewed,
        forwarded: options.hooks,
    };
    payer
        .submit_with_options(
            client,
            &transfer,
            SubmissionOptions {
                hooks: Some(&guard),
                review: Some(&review),
                bind_reviewed_call: true,
                wait_for_finalization: true,
                ..options
            },
            external,
            history,
        )
        .await
}
