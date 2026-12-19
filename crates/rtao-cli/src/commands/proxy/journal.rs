// Derived from RaoFoundation/subtensor sdk/python/bittensor/proxy_announcements.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.
//! Inspect saved announcements and reconcile finalized native execution receipts.

use super::{failure, show_detail};
use crate::{
    books::{account_of, write_public_json},
    context::AppContext,
    error::CliError,
    output::TableSpec,
};
use rtao_client::{Inclusion, config::read_bounded_json_file};
use rtao_primitives::{AccountId, H256, json as exact_json};
use rtao_tx::ExtrinsicResult;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io,
    path::{Path, PathBuf},
};

pub(super) async fn show(
    ctx: &AppContext,
    path: &Path,
    genesis: H256,
    index: Option<u64>,
) -> Result<(), CliError> {
    let genesis = format!("0x{}", hex::encode(genesis.0));
    let wallet = &ctx.globals.wallet_name;
    let mut scoped = scoped_rows(path, wallet, &genesis)
        .await?
        .into_iter()
        .filter_map(|row| row_index(&row).map(|index| (index, row)))
        .collect::<Vec<_>>();
    if let Some(index) = index {
        let mut matches = scoped.drain(..).filter(|(number, _)| *number == index);
        let (_, mut row) = matches.next().ok_or_else(|| {
            CliError::failure(format!(
                "no saved announcement #{index} for this wallet and chain"
            ))
        })?;
        if matches.next().is_some() {
            return Err(CliError::failure(format!(
                "multiple saved announcements share index #{index} for this wallet and chain"
            )));
        }
        row["hash_match"] = json!(hash_matches(&row)?);
        return show_detail(ctx, &format!("saved announcement #{index}"), row);
    }

    scoped.sort_by_key(|(index, _)| *index);
    let records = scoped
        .into_iter()
        .map(|(index, row)| {
            json!({
                "index": index,
                "status": row["status"],
                "executable_at_block": row["executable_at_block"],
                "call_hash": row["call_hash"],
            })
        })
        .collect::<Vec<_>>();
    if ctx.output.options.json_mode {
        return ctx.output.value(&records).map_err(failure);
    }
    let rows = records
        .iter()
        .map(|row| {
            vec![
                row["index"].clone(),
                row["status"].clone(),
                row["executable_at_block"].clone(),
                row["call_hash"].clone(),
            ]
        })
        .collect();
    ctx.output
        .columns(&TableSpec {
            title: format!("saved proxy announcements for {wallet}"),
            columns: [
                "index",
                "saved status",
                "earliest execution block",
                "call hash",
            ]
            .map(str::to_owned)
            .into(),
            rows,
            records: None,
            right_align: Default::default(),
            legend: Vec::new(),
            footer: None,
        })
        .map_err(failure)
}

pub(super) async fn scoped_rows(
    path: &Path,
    wallet: &str,
    genesis: &str,
) -> Result<Vec<Value>, CliError> {
    let path = path.to_owned();
    let wallet = wallet.to_owned();
    let genesis = genesis.to_owned();
    rtao_core::offload(move || {
        let mut rows = load(&path).map_err(failure)?;
        rows.retain(|row| belongs_to(row, &wallet, &genesis));
        for row in &mut rows {
            if let Some(announcement) = AnnouncementId::from_row(row)
                && let Some(receipt) = read_execution(&path, &announcement)?
            {
                row["status"] = json!(receipt.outcome);
                row["execution_receipt"] = json!(receipt);
            }
        }
        Ok(rows)
    })
    .await
    .map_err(failure)?
}

pub(super) fn belongs_to(row: &Value, wallet: &str, genesis: &str) -> bool {
    row["controller_wallet"].as_str() == Some(wallet)
        && row["genesis_hash"]
            .as_str()
            .is_some_and(|stored| stored.eq_ignore_ascii_case(genesis))
}

fn load(path: &Path) -> io::Result<Vec<Value>> {
    let bytes = match read_bounded_json_file(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut document: Value = exact_json::from_slice(&bytes).map_err(io::Error::other)?;
    if document["version"].as_u64() != Some(1) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected proxy announcement journal version 1",
        ));
    }
    match document["announcements"].take() {
        Value::Array(rows) => Ok(rows),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "proxy announcement journal must contain an announcements array",
        )),
    }
}

pub(super) fn row_index(row: &Value) -> Option<u64> {
    row["index"]
        .as_u64()
        .or_else(|| row["index"].as_str()?.trim().parse().ok())
        .filter(|index| *index > 0)
}

pub(super) fn hash_matches(row: &Value) -> Result<Option<bool>, CliError> {
    let Some(data) = row.get("call_data") else {
        return Ok(None);
    };
    let bytes = data
        .as_str()
        .and_then(|data| data.strip_prefix("0x"))
        .filter(|data| !data.is_empty())
        .and_then(|data| hex::decode(data).ok());
    let Some(bytes) = bytes else {
        return Ok(Some(false));
    };
    let computed = rtao_core::codec::storage::hash_param("Blake2_256", &bytes).map_err(failure)?;
    let computed = format!("0x{}", hex::encode(computed));
    Ok(Some(row["call_hash"].as_str().is_some_and(|stored| {
        computed.eq_ignore_ascii_case(stored)
    })))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct AnnouncementId {
    wallet: String,
    genesis: String,
    pub(super) index: u64,
    pub(super) real: AccountId,
    pub(super) delegate: AccountId,
    pub(super) hash: String,
    pub(super) announced_at: u64,
    pub(super) ordinal: u64,
}

impl AnnouncementId {
    pub(super) fn from_row(row: &Value) -> Option<Self> {
        let hash = |field: &str| {
            let value = row[field].as_str()?.to_ascii_lowercase();
            let digits = value.strip_prefix("0x")?;
            (digits.len() == 64 && digits.bytes().all(|byte| byte.is_ascii_hexdigit()))
                .then_some(value)
        };
        Some(Self {
            wallet: row["controller_wallet"].as_str()?.to_owned(),
            genesis: hash("genesis_hash")?,
            index: row_index(row)?,
            real: account_of(row["real_ss58"].as_str()?).ok()?,
            delegate: account_of(row["delegate_ss58"].as_str()?).ok()?,
            hash: hash("call_hash")?,
            announced_at: row["announced_at_block"].as_u64()?,
            ordinal: match &row["announcement_ordinal"] {
                Value::Null => 0,
                value => value.as_u64()?,
            },
        })
    }

    fn receipt_path(&self, journal: &Path) -> Result<PathBuf, CliError> {
        let key = serde_json::to_vec(self).map_err(failure)?;
        let hash = rtao_core::codec::storage::hash_param("Blake2_256", &key).map_err(failure)?;
        let mut directory = journal.as_os_str().to_owned();
        directory.push(".receipts");
        Ok(PathBuf::from(directory).join(format!("{}.json", hex::encode(hash))))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ExecutionOutcome {
    Executed,
    ExecutionFailed,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ExecutionReceipt {
    announcement: AnnouncementId,
    outcome: ExecutionOutcome,
    block_hash: String,
    extrinsic_hash: String,
    extrinsic_id: Option<String>,
}

fn read_execution(
    journal: &Path,
    announcement: &AnnouncementId,
) -> Result<Option<ExecutionReceipt>, CliError> {
    let path = announcement.receipt_path(journal)?;
    let bytes = match read_bounded_json_file(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(failure(error)),
    };
    let receipt: ExecutionReceipt = exact_json::from_slice(&bytes).map_err(failure)?;
    if receipt.announcement != *announcement {
        return Err(CliError::failure(
            "saved execution receipt does not match the announcement",
        ));
    }
    Ok(Some(receipt))
}

/// Keep finalized native results alongside the shared journal. Atomic
/// per-announcement writes leave concurrent Python journal changes intact.
pub(super) async fn record_execution(
    journal: &Path,
    announcement: &AnnouncementId,
    result: &ExtrinsicResult,
) -> Result<(), CliError> {
    if result.inclusion != Inclusion::Finalized
        || !result
            .events
            .iter()
            .any(|event| event.matches("Proxy", "ProxyExecuted"))
    {
        return Ok(());
    }
    let (Some(block), Some(extrinsic)) = (result.block_hash, result.extrinsic_hash) else {
        return Err(CliError::failure(
            "finalized proxy execution receipt is missing its chain identity",
        ));
    };
    let receipt = ExecutionReceipt {
        announcement: announcement.clone(),
        outcome: if result.success {
            ExecutionOutcome::Executed
        } else {
            ExecutionOutcome::ExecutionFailed
        },
        block_hash: format!("0x{}", hex::encode(block.0)),
        extrinsic_hash: format!("0x{}", hex::encode(extrinsic.0)),
        extrinsic_id: result.extrinsic_id.clone(),
    };
    let journal = journal.to_owned();
    rtao_core::offload(move || {
        if let Some(saved) = read_execution(&journal, &receipt.announcement)? {
            return if saved == receipt {
                Ok(())
            } else {
                Err(CliError::failure(
                    "an earlier finalized execution receipt already exists",
                ))
            };
        }
        let path = receipt.announcement.receipt_path(&journal)?;
        let data = serde_json::to_value(receipt).map_err(failure)?;
        write_public_json(&path, &data, false).map_err(failure)
    })
    .await
    .map_err(failure)?
}
