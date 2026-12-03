//! Bounded raw-envelope migration before typed deserialization.
use super::{JOURNAL_SCHEMA, JournalError, JournalImage};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json, value::RawValue};
use std::collections::BTreeMap;

// Validate object names while still reading bytes. Value's map deserializer
// otherwise collapses repeated decoded names before a preservation check sees
// them. A validation pass leaves actual numeric/Value decoding to serde_json.
struct UniqueNames;
impl<'de> serde::Deserialize<'de> for UniqueNames {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = UniqueNames;
            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("JSON with unique object names")
            }
            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<UniqueNames, E> {
                Ok(UniqueNames)
            }
            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<UniqueNames, E> {
                Ok(UniqueNames)
            }
            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<UniqueNames, E> {
                Ok(UniqueNames)
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<UniqueNames, E> {
                Ok(UniqueNames)
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<UniqueNames, E> {
                Ok(UniqueNames)
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<UniqueNames, E> {
                Ok(UniqueNames)
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<UniqueNames, A::Error> {
                while seq.next_element::<UniqueNames>()?.is_some() {}
                Ok(UniqueNames)
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<UniqueNames, A::Error> {
                let mut names = std::collections::BTreeSet::new();
                while let Some(name) = map.next_key::<String>()? {
                    if !names.insert(name) {
                        return Err(serde::de::Error::custom("duplicate object name"));
                    }
                    map.next_value::<UniqueNames>()?;
                }
                Ok(UniqueNames)
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

// Inspect literal object-key syntax, not a generic Visitor's map keys. With
// arbitrary_precision, real numeric tokens also visit a synthetic Number map;
// rejecting that visitor representation would reject supported numeric data.
fn ordinary_object_syntax(bytes: &[u8]) -> Result<(), JournalError> {
    let mut cursor = 0;
    while cursor < bytes.len() {
        if bytes[cursor] != b'"' {
            cursor += 1;
            continue;
        }
        let start = cursor;
        cursor += 1;
        while let Some(byte) = bytes.get(cursor) {
            match byte {
                b'\\' => cursor += 2,
                b'"' => {
                    cursor += 1;
                    break;
                }
                _ => cursor += 1,
            }
        }
        let end = cursor;
        while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
            cursor += 1;
        }
        if bytes.get(cursor) == Some(&b':') {
            let name: String = serde_json::from_slice(&bytes[start..end]).map_err(|_| invalid())?;
            if matches!(
                name.as_str(),
                "$serde_json::private::Number" | "$serde_json::private::RawValue"
            ) {
                return Err(JournalError::Storage(
                    "unsupported reserved journal object name; original bytes retained".into(),
                ));
            }
        }
    }
    Ok(())
}

fn invalid_json() -> JournalError {
    JournalError::Storage("invalid JSON or duplicate journal field; original bytes retained".into())
}

pub(super) fn validate_names(bytes: &[u8]) -> Result<(), JournalError> {
    // The UniqueNames parse enforces EOF and serde_json's recursion limit
    // before the literal-name scan.
    serde_json::from_slice::<UniqueNames>(bytes).map_err(|_| invalid_json())?;
    ordinary_object_syntax(bytes)
}

#[cfg(test)]
fn parse_unique(bytes: &[u8]) -> Result<Value, JournalError> {
    validate_names(bytes)?;
    serde_json::from_slice(bytes).map_err(|_| invalid_json())
}

fn invalid() -> JournalError {
    JournalError::Storage("unsupported or lossy journal image; original bytes retained".into())
}
fn insert_new(value: &mut Value, name: &str, field: Value) -> Result<(), JournalError> {
    let object = value.as_object_mut().ok_or_else(invalid)?;
    // Legacy extensions may collide with newly reserved graph fields. Never
    // overwrite such evidence or infer that a legacy record was a shield pair.
    if object.contains_key(name) {
        return Err(invalid());
    }
    object.insert(name.into(), field);
    Ok(())
}
pub(super) fn preserves(before: &Value, after: &Value) -> bool {
    match (before, after) {
        (Value::Object(old), Value::Object(new)) => old
            .iter()
            .all(|(k, v)| new.get(k).is_some_and(|w| preserves(v, w))),
        (Value::Array(old), Value::Array(new)) => {
            old.len() == new.len() && old.iter().zip(new).all(|(a, b)| preserves(a, b))
        }
        _ => before == after,
    }
}

fn schema(raw: &Value) -> Result<u32, JournalError> {
    raw.get("schema_version")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(invalid)
}

fn decode_preserving<T: DeserializeOwned + Serialize>(raw: &Value) -> Result<T, JournalError> {
    // Use JSON's deserializer so flattened values retain arbitrary-precision
    // numbers, including integers too large for serde's Content adapter.
    let bytes = serde_json::to_vec(raw).map_err(|_| invalid())?;
    let value: T = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    drop(bytes);
    if !preserves(raw, &serde_json::to_value(&value).map_err(|_| invalid())?) {
        return Err(invalid());
    }
    Ok(value)
}

fn split_envelope(bytes: &[u8]) -> Result<(Value, Option<&RawValue>), JournalError> {
    validate_names(bytes)?;
    let mut fields: BTreeMap<String, &RawValue> =
        serde_json::from_slice(bytes).map_err(|_| invalid())?;
    let records = fields.remove("operations");
    let envelope = fields
        .into_iter()
        .map(|(name, value)| {
            serde_json::from_str(value.get())
                .map(|parsed| (name, parsed))
                .map_err(|_| invalid())
        })
        .collect::<Result<serde_json::Map<_, _>, _>>()?;
    Ok((Value::Object(envelope), records))
}

struct BorrowedImage<'a> {
    envelope: JournalImage,
    operations: BTreeMap<String, &'a RawValue>,
}

fn decode_envelope(
    mut envelope: Value,
    records: Option<&RawValue>,
    version: u32,
) -> Result<BorrowedImage<'_>, JournalError> {
    super::format::check_schema(version, envelope.get(super::JOURNAL_READABLE_BY))?;
    let operations =
        serde_json::from_str(records.ok_or_else(invalid)?.get()).map_err(|_| invalid())?;
    envelope["operations"] = Value::Object(serde_json::Map::new());
    Ok(BorrowedImage {
        envelope: decode_preserving(&envelope)?,
        operations,
    })
}

pub(super) fn decode_bytes(
    bytes: Vec<u8>,
    allow_migration: bool,
) -> Result<(JournalImage, bool), JournalError> {
    let (envelope, records) = split_envelope(&bytes)?;
    let version = schema(&envelope)?;
    if matches!(version, 1 | 2) {
        if !allow_migration {
            return Err(JournalError::Schema(version));
        }
        // Only the one-time legacy migration needs the complete mutable tree.
        drop(envelope);
        let raw = serde_json::from_slice(&bytes).map_err(|_| invalid_json())?;
        drop(bytes);
        return decode(raw, true);
    }
    let BorrowedImage {
        envelope: mut image,
        operations,
    } = decode_envelope(envelope, records, version)?;
    // Keep each raw record only while checking its typed roundtrip. Previous
    // operations in the image no longer need an accompanying Value tree.
    for (key, record) in operations {
        let raw = serde_json::from_str(record.get()).map_err(|_| invalid())?;
        image.operations.insert(key, decode_preserving(&raw)?);
    }
    drop(bytes);
    image.validate()?;
    Ok((image, false))
}

pub(super) fn validate_native_transition(
    bytes: &[u8],
    expected: u64,
    after: &JournalImage,
) -> Result<(), JournalError> {
    let (envelope, records) = split_envelope(bytes)?;
    let version = schema(&envelope)?;
    if matches!(version, 1 | 2) {
        return Err(JournalError::Schema(version));
    }
    let BorrowedImage {
        envelope: before,
        operations,
    } = decode_envelope(envelope, records, version)?;
    let had_operation = |id: &str| operations.contains_key(id);
    super::compaction::validate(&before, had_operation)?;

    // Preserve read-before-CAS error ordering while holding just one decoded
    // prior operation at a time. An invalid prior record still wins over any
    // conflict or transition error in the proposed generation.
    let mut transition = (|| {
        if before.revision != expected
            || after.revision
                != expected
                    .checked_add(1)
                    .ok_or_else(|| JournalError::Storage("generation exhausted".into()))?
        {
            return Err(JournalError::Conflict);
        }
        after.validate()?;
        super::compaction::validate_envelope_transition(&before, after, had_operation)
    })();
    for (id, record) in &operations {
        let raw = serde_json::from_str(record.get()).map_err(|_| invalid())?;
        let old = decode_preserving(&raw)?;
        super::graph::validate_record(id, &old, before.revision)?;
        transition =
            transition.and_then(|()| super::graph::validate_record_transition(id, &old, after));
    }
    transition
}

/// Returns a validated image and whether it requires atomic publication.
/// Schemas 1 and 2 migrate to [`JOURNAL_SCHEMA`]; schema 3, 4 and newer images
/// declaring compatibility (D-120) are read as they are and keep their schema.
/// Unknown nested fields must survive typed roundtripping; unsupported semantics
/// are refused before the original file can be replaced.
fn decode(mut raw: Value, allow_migration: bool) -> Result<(JournalImage, bool), JournalError> {
    let version = schema(&raw)?;
    let migrated = matches!(version, 1 | 2);
    if !migrated {
        // Refuse an incompatible newer image by its declaration, before typed
        // decoding could report its unknown shapes as a lossy image.
        super::format::check_schema(version, raw.get(super::JOURNAL_READABLE_BY))?;
    } else {
        if !allow_migration {
            return Err(JournalError::Schema(version));
        }
        let revision = raw
            .get("revision")
            .and_then(Value::as_u64)
            .and_then(|r| r.checked_add(1))
            .ok_or_else(invalid)?;
        let records = raw
            .get_mut("operations")
            .and_then(Value::as_object_mut)
            .ok_or_else(invalid)?;
        for record in records.values_mut() {
            let attempts = record
                .get_mut("attempts")
                .and_then(Value::as_array_mut)
                .ok_or_else(invalid)?;
            let mode = if attempts.is_empty() {
                "Unselected"
            } else {
                "Ordinary"
            };
            for (ordinal, attempt) in attempts.iter_mut().enumerate() {
                insert_new(
                    attempt,
                    "id",
                    json!(u64::try_from(ordinal).map_err(|_| invalid())?),
                )?;
                insert_new(attempt, "role", json!("Ordinary"))?;
                insert_new(attempt, "material_generation", Value::Null)?;
                insert_new(attempt, "evidence_conflicts", json!([]))?;
            }
            insert_new(record, "mode", json!(mode))?;
            insert_new(record, "shield_pairs", json!([]))?;
        }
        raw["schema_version"] = json!(JOURNAL_SCHEMA);
        raw["revision"] = json!(revision);
    }
    // Re-enter the JSON deserializer rather than Value::deserialize_any. The
    // latter promotes some real JSON integers to u128/i128, which serde's
    // flattened Content adapter cannot represent. JSON's synthetic-number path
    // retains large integers/decimals/exponents without narrowing that domain.
    let encoded = serde_json::to_vec(&raw).map_err(|_| invalid())?;
    let mut image: JournalImage = serde_json::from_slice(&encoded).map_err(|_| invalid())?;
    drop(encoded);
    // Check every operation independently so both complete JSON trees never
    // have to coexist with the typed journal. The remaining envelope is
    // checked under the same field-preservation rule below.
    let raw_operations = raw
        .get_mut("operations")
        .and_then(Value::as_object_mut)
        .ok_or_else(invalid)?;
    let operations = std::mem::take(&mut image.operations);
    for (key, before) in std::mem::take(raw_operations) {
        let record = operations.get(&key).ok_or_else(invalid)?;
        let after = serde_json::to_value(record).map_err(|_| invalid())?;
        if !preserves(&before, &after) {
            return Err(invalid());
        }
    }
    let roundtrip = serde_json::to_value(&image).map_err(|_| invalid())?;
    image.operations = operations;
    if !preserves(&raw, &roundtrip) {
        return Err(invalid());
    }
    image.validate()?;
    Ok((image, migrated))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn bounded_read_preserves_compatible_envelopes_and_operations() {
        let mut image: Value =
            serde_json::from_str(include_str!("tests/fixtures/schema3-before-d120.json")).unwrap();
        image["schema_version"] = json!(JOURNAL_SCHEMA + 1);
        image[super::super::JOURNAL_READABLE_BY] = json!(JOURNAL_SCHEMA);
        let extension = serde_json::from_str::<Value>(
            r#"{"values":[340282366920938463463374607431768211456,-1.234567891234567891e-100]}"#,
        )
        .unwrap();
        image["future-envelope"] = extension.clone();
        image["operations"]["logical-op"]["attempts"][0]["future-attempt"] = extension;

        let bytes = serde_json::to_vec(&image).unwrap();
        let (reference, _) = decode(parse_unique(&bytes).unwrap(), false).unwrap();
        let (bounded, migrated) = decode_bytes(bytes, false).unwrap();
        assert!(!migrated);
        assert_eq!(
            serde_json::to_vec(&bounded).unwrap(),
            serde_json::to_vec(&reference).unwrap()
        );
    }
}
