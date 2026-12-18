// Derived from RaoFoundation/subtensor sdk/python/bittensor/proxy_announcements.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.
//! Read-only inspection of the shared delayed proxy announcement journal.

use super::{failure, show_detail};
use crate::{context::AppContext, error::CliError, output::TableSpec};
use rtao_client::config::read_bounded_json_file;
use rtao_primitives::{H256, json as exact_json};
use serde_json::{Value, json};
use std::{io, path::Path};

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
    let rows = rtao_core::offload(move || load(&path))
        .await
        .map_err(failure)?
        .map_err(failure)?;
    Ok(rows
        .into_iter()
        .filter(|row| belongs_to(row, wallet, genesis))
        .collect())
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
