// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/helpers.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/wallet.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/wallet.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.

async fn overview_targets(
    ctx: &mut AppContext,
    all: bool,
    history: &mut PromptHistory,
) -> Result<Vec<(String, AccountId)>, CliError> {
    if !all {
        // Python captures this label before prompting for the target account.
        let name = ctx.globals.wallet_name.clone();
        let address = ctx
            .resolve_target("coldkey_ss58", None, history)?
            .ok_or_else(|| input("missing coldkey"))?;
        return Ok(vec![(name, address)]);
    }
    let rows = super::list_records(&ctx.globals.wallet_path).await?;
    let targets = rows
        .iter()
        .filter_map(|row| Some((row["coldkey"].as_str()?, row["ss58"].as_str()?)))
        .filter(|(_, address)| !address.is_empty())
        .map(|(name, address)| Ok((name.to_owned(), address.parse().map_err(failure)?)))
        .collect::<Result<Vec<_>, CliError>>()?;
    if targets.is_empty() {
        return Err(failure(format!(
            "no wallets found in {}",
            ctx.globals.wallet_path.display()
        )));
    }
    Ok(targets)
}

async fn batch_uids(
    view: &Snapshot,
    pairs: &[(NetUid, AccountId)],
) -> Result<BTreeMap<(NetUid, AccountId), u16>, CliError> {
    if pairs.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut plan = rtao_client::ReadPlan::new();
    for (netuid, hotkey) in pairs {
        plan.push(
            rtao_runtime::storage::subtensor_module::UIDS.surface(),
            vec![
                CoreValue::Int(i128::from(netuid.0)),
                CoreValue::Bytes(hotkey.0.to_vec()),
            ],
        );
    }
    let values = view.fetch(plan).await.map_err(CliError::from)?;
    let mut result = BTreeMap::new();
    for (pair, value) in pairs.iter().copied().zip(values) {
        if matches!(value.as_core(), CoreValue::Null) {
            continue;
        }
        let uid = value
            .as_u128()
            .and_then(|value| u16::try_from(value).ok())
            .ok_or_else(|| failure("registered UID is not native u16"))?;
        result.insert(pair, uid);
    }
    Ok(result)
}

pub(super) async fn overview(
    ctx: &mut AppContext,
    client: &Client,
    matches: &ArgMatches,
    history: &mut PromptHistory,
) -> Result<(), CliError> {
    use rtao_reads::reads::{m6_locks, m6_staking};
    let targets = overview_targets(ctx, enabled(matches, "all"), history).await?;
    let filter = matches.get_one::<u16>("netuid").copied().map(NetUid);
    let view = snapshot(client, matches).await?;
    let accounts = targets
        .iter()
        .map(|(_, address)| *address)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let (valuations, balances) = tokio::try_join!(
        owner::stake_value_for_coldkeys(&view, accounts.clone()),
        owner::balances(&view, accounts)
    )
    .map_err(CliError::from)?;
    let mut rows = Vec::new();
    let names = local_names(ctx).await?;
    let mut human_groups = Vec::new();
    let mut hidden_subnets = 0usize;
    let mut hidden_positions = 0usize;
    let mut hidden_value_tao = 0f64;
    let mut total_values = Vec::new();
    let mut accrued_values = Vec::new();
    let mut root_values = Vec::new();
    let unnamed = valuations
        .values()
        .flat_map(|v| v.positions.iter())
        .map(|p| p.hotkey)
        .filter(|h| !names.contains_key(h))
        .collect();
    let mut identities = owner::hotkey_identities(&view, unnamed)
        .await
        .map_err(CliError::from)?;
    let pairs = valuations
        .values()
        .flat_map(|v| v.positions.iter())
        .filter(|p| p.is_registered && filter.is_none_or(|n| p.netuid == n))
        .map(|p| (p.netuid, p.hotkey))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let uids = batch_uids(&view, &pairs).await?;
    for (name, coldkey) in targets {
        // Duplicate wallet aliases each keep their row, as Python does.
        let valuation = valuations
            .get(&coldkey)
            .ok_or_else(|| failure("stake valuation omitted a requested account"))?;
        let netuids = valuation
            .positions
            .iter()
            .map(|p| p.netuid)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let (locks, availability, accrued) = tokio::try_join!(
            m6_locks::locks_for_coldkey(&view, coldkey),
            m6_staking::stake_availability_for_coldkey(&view, coldkey, netuids),
            owner::root_basket_owed(&view, coldkey)
        )
        .map_err(CliError::from)?;
        let locks = locks
            .into_iter()
            .map(|row| (row.netuid, row))
            .collect::<BTreeMap<_, _>>();
        let availability = availability
            .into_iter()
            .map(|row| (row.netuid, row))
            .collect::<BTreeMap<_, _>>();
        if !ctx.globals.json {
            let unnamed_targets = locks
                .values()
                .map(|lock| lock.hotkey)
                .filter(|hotkey| !names.contains_key(hotkey) && !identities.contains_key(hotkey))
                .collect();
            identities.extend(
                owner::hotkey_identities(&view, unnamed_targets)
                    .await
                    .map_err(CliError::from)?,
            );
        }
        let staked = tao(sum(
            valuation
                .positions
                .iter()
                .filter(|p| p.netuid == NetUid::ROOT)
                .map(|p| p.stake.rao),
            "root principal",
        )?);
        let yields = yield_record(&accrued, &staked);
        accrued_values.push(accrued.rao);
        root_values.push(staked.rao);
        let locked_values = availability
            .values()
            .filter(|row| row.locked.rao > 0)
            .map(|row| spot(&row.locked, valuation).map(|b| b.rao))
            .collect::<Result<Vec<_>, _>>()?;
        let locked = tao(sum(locked_values.iter().copied(), "locked value")?);
        let mut stakes = Vec::new();
        let selected = valuation
            .positions
            .iter()
            .filter(|p| filter.is_none_or(|n| p.netuid == n))
            .collect::<Vec<_>>();
        let mut subnet_values = BTreeMap::<NetUid, u64>::new();
        for position in &selected {
            let value = spot(&position.stake, valuation)?;
            total_values.push(value.rao);
            let total = subnet_values.entry(position.netuid).or_default();
            *total = total
                .checked_add(value.rao)
                .ok_or_else(|| input("subnet value exceeds native u64 rao"))?;
        }
        for position in &selected {
            let value = spot(&position.stake, valuation)?;
            let uid = position
                .is_registered
                .then(|| uids.get(&(position.netuid, position.hotkey)).copied())
                .flatten();
            let mut record = json!({
                "netuid":position.netuid,"hotkey":position.hotkey,"stake":display(&position.stake),
                "stake_amount":position.stake.amount(),"stake_unit":stake_unit(position.netuid),
                "value":display(&value),"value_tao":value.amount(),"registered":position.is_registered,"subnet_state":position.subnet_state,"uid":uid,
            });
            if let Some(avail) = availability.get(&position.netuid) {
                record["locked"] = display(&avail.locked);
                record["locked_amount"] = json!(avail.locked.amount());
                record["available"] = display(&avail.available);
                record["available_amount"] = json!(avail.available.amount());
                if avail.locked.rao > 0
                    && let Some(lock) = locks.get(&position.netuid)
                {
                    record["lock_hotkey"] = json!(lock.hotkey);
                    record["is_perpetual"] = json!(lock.is_perpetual);
                }
            }
            extend_yield(&mut record, &yields)?;
            stakes.push(record);
        }
        if !ctx.globals.json {
            let mut groups = BTreeMap::<NetUid, Vec<_>>::new();
            for position in selected {
                groups.entry(position.netuid).or_default().push(position);
            }
            for (netuid, mut positions) in groups {
                let Some(first) = positions.first() else {
                    continue;
                };
                // The subtotal includes dust positions, matching the grouped
                // source view; only its per-hotkey breakdown is filtered.
                let mut stake = first.stake.clone();
                stake.rao = sum(positions.iter().map(|p| p.stake.rao), "subnet stake")?;
                let value = spot(&stake, valuation)?;
                if !enabled(matches, "dust") && value.rao < DUST_RAO {
                    hidden_subnets += 1;
                    hidden_value_tao += value.amount();
                    continue;
                }
                let availability = availability.get(&netuid).filter(|a| a.locked.rao > 0);
                let lock = availability.and_then(|_| locks.get(&netuid));
                let lock_target = lock.map(|lock| {
                    let name = label(&lock.hotkey, &names, &identities);
                    if name == "—" {
                        lock.hotkey.to_string()
                    } else {
                        name
                    }
                });
                let mut fields = vec![
                    ("stake".into(), display(&stake)),
                    ("value (τ)".into(), display(&value)),
                ];
                let payout = crate::commands::stake::automatic_payout_note(first.subnet_state);
                let mut availability_notes = Vec::new();
                if let Some(note) = payout {
                    fields.push(("note".into(), json!(note)));
                    availability_notes.push("unavailable for manual unstaking".to_owned());
                }
                if let Some(target) = &lock_target {
                    fields.push(("lock".into(), json!(format!("lock → {target}"))));
                }
                if let Some(availability) = availability {
                    availability_notes.push(format!("{} locked · {} free", pyfmt::fmt_comma_9f(availability.locked.amount()), pyfmt::fmt_comma_9f(availability.available.amount())));
                }
                if !availability_notes.is_empty() {
                    fields.push(("availability".into(), json!(availability_notes.join(" · "))));
                }
                positions.sort_by_key(|position| std::cmp::Reverse(position.stake.rao));
                let mut positions_rows = Vec::new();
                for position in positions {
                    let value = spot(&position.stake, valuation)?;
                    if !enabled(matches, "dust") && value.rao < DUST_RAO {
                        hidden_positions += 1;
                        hidden_value_tao += value.amount();
                        continue;
                    }
                    let uid = position
                        .is_registered
                        .then(|| uids.get(&(netuid, position.hotkey)).copied())
                        .flatten();
                    let note = lock
                        .filter(|lock| lock.hotkey != position.hotkey)
                        .and(lock_target.as_ref())
                        .map(|target| format!("lock on {target}"))
                        .unwrap_or_default();
                    positions_rows.push(vec![
                        json!(uid),
                        json!(pyfmt::fmt_comma_9f(position.stake.amount())),
                        display(&value),
                        json!(label(&position.hotkey, &names, &identities)),
                        json!(position.hotkey),
                        json!(note),
                        json!(position.stake.unit()),
                    ]);
                }
                let title = format!(
                    "{}netuid {} {}",
                    if enabled(matches, "all") {
                        format!("{name} · ")
                    } else {
                        String::new()
                    },
                    ctx.output.subnet_text(netuid, false),
                    stake.unit()
                );
                let mut table = TableSpec::new(
                    "",
                    ["uid", "stake", "value (τ)", "validator", "hotkey", "note", "unit"]
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                    positions_rows,
                );
                table.right_align.extend([0, 1, 2]);
                human_groups.push((title, fields, table));
            }
        }
        let free = balances.get(&coldkey).cloned().unwrap_or_else(|| tao(0));
        let mut row = json!({
            "wallet":name,"coldkey":coldkey,"free":display(&free),"free_tao":free.amount(),
            "stake_value":display(&valuation.stake_value),"stake_value_tao":valuation.stake_value.amount(),
            "stake_value_basis":BASIS,"locked_value":display(&locked),"locked_value_tao":locked.amount(),
            "locked_subnets":locked_values.len(),"positions":stakes.len(),"stakes":stakes,
        });
        extend_yield(&mut row, &yields)?;
        if !ctx.globals.json && !enabled(matches, "all") {
            let mut fields = vec![
                ("wallet".into(), json!(format!("{name} ({coldkey})"))),
                ("free".into(), display(&free)),
                (
                    "stake_value".into(),
                    json!(format!(
                        "{}  (spot, excl. slippage/fees)",
                        valuation.stake_value.to_python_string()
                    )),
                ),
            ];
            if !locked_values.is_empty() {
                fields.push((
                    "locked_value".into(),
                    json!(format!(
                        "{}  (conviction-locked; part of stake_value)",
                        locked.to_python_string()
                    )),
                ));
            }
            if accrued.rao > 0 || staked.rao > 0 {
                fields.push(("accrued_basket_yield".into(), display(&accrued)));
            }
            ctx.output.detail(None, &fields, None).map_err(failure)?;
        }
        rows.push(row);
    }
    if ctx.globals.json {
        return ctx.output.value(&rows).map_err(failure);
    }
    ctx.output.value(&STAKE_TITLE).map_err(failure)?;
    if human_groups.is_empty() {
        ctx.output.detail(None, &[], None).map_err(failure)?;
    }
    for (title, fields, table) in human_groups {
        ctx.output
            .detail(Some(&title), &fields, None)
            .map_err(failure)?;
        if !table.rows.is_empty() {
            ctx.output.columns_with_isolated_unit(&table).map_err(failure)?;
        }
    }
    ctx.output
        .value(&format!(
            "total {}  (spot, excl. slippage/fees)",
            tao(sum(total_values, "overview total")?).to_python_string()
        ))
        .map_err(failure)?;
    let accrued = tao(sum(accrued_values, "combined basket yield")?);
    let staked = tao(sum(root_values, "combined root principal")?);
    if accrued.rao > 0 || staked.rao > 0 {
        let ratio = ratio::integer_division(i128::from(accrued.rao), staked.rao)
            .map(|r| format!("  ({:.2}% of root stake)", r * 100.0))
            .unwrap_or_default();
        ctx.output
            .value(&format!(
                "accrued basket yield  {}{ratio}\nauto-claim is off → rtao root claim",
                accrued.to_python_string()
            ))
            .map_err(failure)?;
    }
    if hidden_subnets > 0 || hidden_positions > 0 {
        let mut parts = Vec::new();
        if hidden_subnets > 0 {
            parts.push(format!(
                "{hidden_subnets} dust subnet{}",
                if hidden_subnets == 1 { "" } else { "s" }
            ));
        }
        if hidden_positions > 0 {
            parts.push(format!(
                "{hidden_positions} dust position{}",
                if hidden_positions == 1 { "" } else { "s" }
            ));
        }
        ctx.output
            .message(&format!(
                "{} hidden (each < τ0.001, ≈ τ{hidden_value_tao:.6} total) — pass --dust to show",
                parts.join(" and ")
            ))
            .map_err(failure)?;
    }
    Ok(())
}

pub(super) async fn registrations(
    ctx: &mut AppContext,
    client: &Client,
    matches: &ArgMatches,
    history: &mut PromptHistory,
) -> Result<(), CliError> {
    let all = enabled(matches, "all");
    let filter = matches.get_one::<u16>("netuid").copied().map(NetUid);
    let targets = registration_targets(ctx, all, history).await?;
    let view = snapshot(client, matches).await?;
    let wallets = registration_records(&view, targets, filter).await?;
    let mut table_rows = Vec::new();
    let mut count = 0;
    let mut registration_count = 0;
    for wallet in &wallets {
        for hotkey in &wallet.hotkeys {
            count += 1;
            registration_count += hotkey.registrations.len();
            if let Some(label) = &hotkey.name {
                ctx.output
                    .name_address(&hotkey.hotkey.to_string(), label)
                    .map_err(failure)?;
            }
            let row = |netuid, uid| {
                vec![
                    json!(wallet.wallet),
                    json!(hotkey.name.as_deref().unwrap_or("—")),
                    netuid,
                    uid,
                    json!(hotkey.hotkey),
                ]
            };
            if hotkey.registrations.is_empty() {
                table_rows.push(row(json!("—"), json!("—")));
            } else {
                table_rows.extend(
                    hotkey.registrations.iter().map(|item| row(json!(item.netuid), json!(item.uid))),
                );
            }
        }
    }
    let title = filter
        .map(|n| format!("wallet registrations — netuid {n}"))
        .unwrap_or_else(|| "wallet registrations".into());
    if !all {
        for row in &mut table_rows {
            row.remove(0);
        }
    }
    let columns = if all {
        vec!["wallet", "hotkey", "netuid", "uid", "hotkey_ss58"]
    } else {
        vec!["hotkey", "netuid", "uid", "hotkey_ss58"]
    };
    let mut table = TableSpec::new(
        title,
        columns.into_iter().map(str::to_owned).collect(),
        table_rows,
    );
    table.records = Some(json!(wallets));
    table.right_align.extend(if all { [2, 3] } else { [1, 2] });
    table.footer = Some(format!(
        "{count} hotkey{}  ·  {registration_count} registration{}",
        if count == 1 { "" } else { "s" },
        if registration_count == 1 { "" } else { "s" }
    ));
    ctx.output.columns(&table).map_err(failure)
}

#[derive(Clone, Copy, serde::Serialize)]
struct RegisteredUid {
    netuid: NetUid,
    uid: u16,
}

#[derive(serde::Serialize)]
struct RegisteredHotkey<T = RegisteredUid> {
    name: Option<String>,
    hotkey: AccountId,
    local: bool,
    registrations: Vec<T>,
}

#[derive(serde::Serialize)]
struct WalletRegistrations<T = RegisteredUid> {
    wallet: String,
    coldkey: AccountId,
    hotkeys: Vec<RegisteredHotkey<T>>,
}

struct RegistrationTarget {
    wallet: String,
    coldkey: AccountId,
    local: Vec<(String, AccountId)>,
}

async fn registration_targets(
    ctx: &mut AppContext,
    all: bool,
    history: &mut PromptHistory,
) -> Result<Vec<RegistrationTarget>, CliError> {
    let listed = super::list_records(&ctx.globals.wallet_path).await?;
    let mut targets = Vec::new();
    for row in listed {
        let Some(name) = row["coldkey"].as_str() else {
            continue;
        };
        if !all && name != ctx.globals.wallet_name {
            continue;
        }
        let Some(address) = row["ss58"].as_str().filter(|a| !a.is_empty()) else {
            continue;
        };
        let coldkey = address.parse::<AccountId>().map_err(failure)?;
        let mut local = Vec::new();
        for hotkey in row["hotkeys"].as_array().into_iter().flatten() {
            if let (Some(name), Some(address)) = (
                hotkey["name"].as_str(),
                hotkey["ss58"].as_str().filter(|a| !a.is_empty()),
            ) {
                local.push((
                    name.to_owned(),
                    address.parse::<AccountId>().map_err(failure)?,
                ));
            }
        }
        targets.push(RegistrationTarget { wallet: name.to_owned(), coldkey, local });
    }
    if targets.is_empty() {
        if all {
            return Err(failure(format!(
                "no wallets found in {}",
                ctx.globals.wallet_path.display()
            )));
        }
        let address = ctx
            .resolve_target("coldkey_ss58", None, history)?
            .ok_or_else(|| input("missing coldkey"))?;
        targets.push(RegistrationTarget {
            wallet: ctx.globals.wallet_name.clone(), coldkey: address, local: Vec::new(),
        });
    }
    Ok(targets)
}

async fn registration_records(
    view: &Snapshot,
    targets: Vec<RegistrationTarget>,
    filter: Option<NetUid>,
) -> Result<Vec<WalletRegistrations>, CliError> {
    use rtao_reads::reads::m6_accounts;
    let mut wallets = Vec::new();
    let mut rows = Vec::new();
    for RegistrationTarget { wallet, coldkey, local } in targets {
        let owned = m6_accounts::owned_hotkeys(view, coldkey)
            .await
            .map_err(CliError::from)?;
        let mut hotkeys = Vec::<(Option<String>, AccountId, bool)>::new();
        for (name, address) in local {
            if let Some(entry) = hotkeys.iter_mut().find(|entry| entry.1 == address) {
                entry.0 = Some(name);
            } else {
                hotkeys.push((Some(name), address, true));
            }
        }
        for address in owned {
            if !hotkeys.iter().any(|entry| entry.1 == address) {
                hotkeys.push((None, address, false));
            }
        }
        hotkeys.sort_by(|a, b| {
            b.2.cmp(&a.2).then_with(|| {
                natural_cmp(
                    a.0.as_deref().unwrap_or(&a.1.to_string()),
                    b.0.as_deref().unwrap_or(&b.1.to_string()),
                )
            })
        });
        wallets.push((wallet, coldkey, hotkeys));
    }
    let mut netuids_by_hotkey = BTreeMap::new();
    let mut pairs = Vec::new();
    for (_, _, hotkeys) in &wallets {
        for (_, hotkey, _) in hotkeys {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                netuids_by_hotkey.entry(*hotkey)
            {
                let netuids = match filter {
                    Some(netuid) => vec![netuid],
                    None => m6_accounts::netuids_for_hotkey(view, *hotkey)
                        .await
                        .map_err(CliError::from)?,
                };
                pairs.extend(netuids.iter().map(|netuid| (*netuid, *hotkey)));
                entry.insert(netuids);
            }
        }
    }
    let uids = batch_uids(view, &pairs).await?;
    for (name, coldkey, hotkeys) in wallets {
        let mut records = Vec::new();
        for (label, hotkey, local) in hotkeys {
            let netuids = netuids_by_hotkey
                .get(&hotkey)
                .ok_or_else(|| failure("registration subnet cache missing hotkey"))?;
            let registrations = netuids
                .iter()
                .filter_map(|netuid| {
                    uids.get(&(*netuid, hotkey)).map(|uid| RegisteredUid {
                        netuid: *netuid, uid: *uid,
                    })
                })
                .collect::<Vec<_>>();
            records.push(RegisteredHotkey { name: label, hotkey, local, registrations });
        }
        rows.push(WalletRegistrations { wallet: name, coldkey, hotkeys: records });
    }
    Ok(rows)
}
