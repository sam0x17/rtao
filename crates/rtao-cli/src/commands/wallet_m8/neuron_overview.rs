// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/wallet.py @ e51a5410a594c9e9db91ea3cac66c093e0c832ce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/helpers.py @ e51a5410a594c9e9db91ea3cac66c093e0c832ce (Apache-2.0); modified by rtao.

use rtao_reads::reads::m6_accounts::{self, Neuron};

// py: sdk/python/bittensor/cli/commands/wallet.py:1910-1982
// py: sdk/python/bittensor/cli/helpers.py:795-828
pub(super) async fn neuron_overview(
    ctx: &mut AppContext,
    client: &Client,
    matches: &ArgMatches,
    history: &mut PromptHistory,
) -> Result<(), CliError> {
    let all = enabled(matches, "all") || !ctx.globals.wallet_given;
    let filter = matches.get_one::<u16>("netuid").copied().map(NetUid);
    let targets = registration_targets(ctx, all, history).await?;
    let view = snapshot(client, matches).await?;
    let wallets = registration_records(&view, targets, filter).await?;
    let netuids: BTreeSet<_> = wallets
        .iter()
        .flat_map(|wallet| &wallet.hotkeys)
        .flat_map(|hotkey| &hotkey.registrations)
        .map(|slot| slot.netuid)
        .collect();
    let mut neurons = BTreeMap::new();
    for &netuid in &netuids {
        for neuron in m6_accounts::neurons(&view, netuid, true).await? {
            neurons.insert((netuid, neuron.uid.0), neuron);
        }
    }
    let block = view.block().number;
    let wallets = wallets
        .into_iter()
        .map(|wallet| WalletRegistrations {
            wallet: wallet.wallet,
            coldkey: wallet.coldkey,
            hotkeys: wallet
                .hotkeys
                .into_iter()
                .map(|hotkey| RegisteredHotkey {
                    name: hotkey.name,
                    hotkey: hotkey.hotkey,
                    local: hotkey.local,
                    registrations: hotkey
                        .registrations
                        .into_iter()
                        .map(|slot| {
                            let neuron = neurons
                                .get(&(slot.netuid, slot.uid))
                                .filter(|neuron| neuron.hotkey == hotkey.hotkey);
                            NeuronRegistration {
                                slot,
                                metrics: neuron
                                    .map(|neuron| NeuronMetrics::new(neuron, block))
                                    .unwrap_or_default(),
                            }
                        })
                        .collect(),
                })
                .collect::<Vec<_>>(),
        })
        .collect::<Vec<_>>();
    if ctx.output.options().json_mode {
        return ctx.output.value(&wallets).map_err(failure);
    }

    let mut slots = wallets
        .iter()
        .flat_map(|wallet| {
            wallet.hotkeys.iter().flat_map(move |hotkey| {
                hotkey
                    .registrations
                    .iter()
                    .map(move |slot| (&wallet.wallet, hotkey, slot))
            })
        })
        .collect::<Vec<_>>();
    slots.sort_by_key(|(_, _, slot)| (slot.slot.netuid, slot.slot.uid));

    let mut previous = None;
    let mut rows = Vec::new();
    for (wallet, hotkey, registration) in slots {
        let RegisteredUid { netuid, uid } = registration.slot;
        let address = hotkey.hotkey.to_string();
        ctx.output
            .classify_address(&address, crate::books::AccountKind::Hotkey)
            .map_err(failure)?;
        if let Some(name) = &hotkey.name {
            ctx.output.name_address(&address, name).map_err(failure)?;
        }
        let label = if previous == Some(netuid) {
            String::new()
        } else {
            ctx.output.subnet_text(netuid, false)
        };
        previous = Some(netuid);
        let mut row = vec![json!(label), json!(uid)];
        if all {
            row.push(json!(wallet));
        }
        row.push(json!(hotkey.name.clone().unwrap_or_else(|| ctx.output.account_text(&address, None))));
        row.extend(registration.metrics.cells().map(|cell| json!(cell)));
        row.push(json!(ctx.output.unit(netuid)));
        rows.push(row);
    }

    let mut columns = vec![
        "subnet", "uid", "hotkey", "active", "stake (α)", "incentive",
        "emission (α)", "dividends", "vpermit", "updated", "",
    ];
    if all {
        columns.insert(2, "wallet");
    }
    let title = filter.map_or_else(|| "overview".into(), |n| format!("overview — netuid {n}"));
    let mut table = TableSpec::new(title, columns.into_iter().map(str::to_owned).collect(), rows);
    table.right_align.insert(1);
    table.right_align.extend([4, 5, 6, 7, 9].map(|index| index + usize::from(all)));
    if !table.rows.is_empty() {
        let neurons = table.rows.len();
        let subnets = netuids.len();
        table.footer = Some(format!(
            "{neurons} neuron{}  ·  {subnets} subnet{}  ·  block {}\nα is each subnet's own alpha (symbol at the row end) · emission is per tempo",
            if neurons == 1 { "" } else { "s" },
            if subnets == 1 { "" } else { "s" },
            pyfmt::fmt_grouped(u128::from(block)),
        ));
    }
    ctx.output.table_with_isolated_unit(&table).map_err(failure)
}

#[derive(serde::Serialize)]
struct NeuronRegistration {
    #[serde(flatten)]
    slot: RegisteredUid,
    #[serde(flatten)]
    metrics: NeuronMetrics,
}

#[derive(Default, serde::Serialize)]
struct NeuronMetrics {
    active: Option<bool>,
    validator_permit: Option<bool>,
    stake: Option<PythonBalance>,
    stake_alpha: Option<f64>,
    emission: Option<PythonBalance>,
    emission_alpha: Option<f64>,
    incentive: Option<f64>,
    dividends: Option<f64>,
    last_update: Option<u64>,
    blocks_since_update: Option<i128>,
}

impl NeuronMetrics {
    fn new(neuron: &Neuron, block: u64) -> Self {
        let fraction = |field: &str| {
            neuron.raw[field].as_u64().unwrap_or_default() as f64 / f64::from(u16::MAX)
        };
        let mut emission = neuron.total_stake.clone();
        emission.rao = neuron.raw["emission"].as_u64().unwrap_or_default();
        Self {
            active: Some(neuron.active),
            validator_permit: Some(neuron.validator_permit),
            stake: Some(PythonBalance(neuron.total_stake.clone())),
            stake_alpha: Some(neuron.total_stake.amount()),
            emission_alpha: Some(emission.amount()),
            emission: Some(PythonBalance(emission)),
            incentive: Some(fraction("incentive")),
            dividends: Some(fraction("dividends")),
            last_update: Some(neuron.last_update),
            blocks_since_update: (neuron.last_update != 0)
                .then(|| i128::from(block) - i128::from(neuron.last_update)),
        }
    }

    fn cells(&self) -> [String; 7] {
        let Some(stake) = self.stake_alpha else {
            return std::array::from_fn(|_| "—".into());
        };
        let flag = |value| if value == Some(true) { "yes" } else { "—" }.to_owned();
        [
            flag(self.active),
            grouped_amount(stake),
            format!("{:.4}", self.incentive.unwrap_or_default()),
            grouped_amount(self.emission_alpha.unwrap_or_default()),
            format!("{:.4}", self.dividends.unwrap_or_default()),
            flag(self.validator_permit),
            self.blocks_since_update.map_or_else(|| "never".into(), update_age),
        ]
    }
}

fn grouped_amount(amount: f64) -> String {
    let decimal = format!("{amount:.4}");
    let integer_end = decimal.len() - 5;
    let integer = &decimal[..integer_end];
    let mut grouped = String::new();
    for (index, digit) in integer.chars().enumerate() {
        if index > 0 && (integer_end - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped.push_str(&decimal[integer_end..]);
    grouped
}

fn update_age(blocks: i128) -> String {
    let seconds = blocks as f64 * rtao_catalog::py::BLOCKTIME;
    if seconds < 3_600.0 {
        format!("{:.0}m ago", (seconds / 60.0).round_ties_even().max(1.0))
    } else if seconds < 86_400.0 {
        format!("{:.1}h ago", seconds / 3_600.0)
    } else {
        format!("{:.1}d ago", seconds / 86_400.0)
    }
}
