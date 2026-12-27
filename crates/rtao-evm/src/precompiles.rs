// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_evm.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/evm/precompiles.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/evm/precompiles.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_evm.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_evm.py @ e51a5410a594c9e9db91ea3cac66c093e0c832ce (Apache-2.0); modified by rtao.
//! The pinned Bittensor precompile catalog and dynamic Solidity ABI helpers.
//!
//! ABI JSON is embedded directly from the reviewed upstream vendor directory.
//! Generic contract arguments retain Solidity's full integer widths; the
//! catalog's [`Precompile::encode_call`] additionally checks native rao amounts.

use std::{borrow::Cow, collections::BTreeMap};

use alloy_dyn_abi::{DynSolType, DynSolValue, FunctionExt, JsonAbiExt, Specifier};
use alloy_json_abi::{AbiItem, Function, JsonAbi, Param};
use alloy_primitives::{B256, U256};
use serde::{
    Deserialize, Deserializer,
    de::{DeserializeSeed, SeqAccess, Visitor},
};
use serde_json::Value;

use crate::{Error, Result, addresses};

/// Maximum calldata, result or artifact size accepted by these helpers.
pub const MAX_ABI_BYTES: usize = 16 * 1024 * 1024;
const MAX_ABI_ITEMS: usize = MAX_ABI_BYTES / 32;
const MAX_ABI_DEPTH: usize = 64;

/// One native runtime operation exposed at a fixed EVM address.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Precompile {
    /// CLI-facing kebab-case name.
    pub name: &'static str,
    /// Runtime `INDEX`, encoded as the low bytes of its 20-byte address.
    pub index: u16,
    /// Name of the pinned ABI JSON file.
    pub abi_file: &'static str,
    /// Description from the pinned Python catalog.
    pub description: &'static str,
    /// Whether the whole precompile is deprecated.
    pub deprecated: bool,
    abi_json: &'static str,
}

impl Precompile {
    /// The canonical lowercase, 0x-prefixed 20-byte address.
    pub fn address(&self) -> String {
        format!("0x{:040x}", self.index)
    }

    /// Exact pinned JSON ABI text, retaining its original array order.
    pub fn abi_json(&self) -> &'static str {
        self.abi_json
    }

    /// Parse the embedded JSON ABI without filesystem or network access.
    pub fn abi(&self) -> Result<JsonAbi> {
        serde_json::from_str(self.abi_json).map_err(Error::Json)
    }

    /// All function entries in their original embedded ABI array order.
    pub fn functions(&self) -> Result<Vec<Function>> {
        let entries: Vec<AbiItem<'static>> =
            serde_json::from_str(self.abi_json).map_err(Error::Json)?;
        Ok(entries
            .into_iter()
            .filter_map(|entry| match entry {
                AbiItem::Function(function) => Some(function.into_owned()),
                _ => None,
            })
            .collect())
    }

    /// Resolve a name, or an exact canonical signature for an overloaded name.
    ///
    /// A bare name selects the first overload, matching Python's catalog.
    pub fn function(&self, name: &str) -> Result<Function> {
        find_function(self.functions()?.iter(), name, self.name).cloned()
    }

    /// Encode a native call, refusing rao-denominated inputs above `u64::MAX`.
    ///
    /// This check does not narrow unrelated ABI `uint256` values such as
    /// hashes, timestamps or general contract integers.
    pub fn encode_call(&self, name: &str, args: &[Value]) -> Result<String> {
        self.encode_call_bytes(name, args).map(hex_call)
    }

    pub(crate) fn encode_call_bytes(&self, name: &str, args: &[Value]) -> Result<Vec<u8>> {
        let function = self.function(name)?;
        let values = coerce_inputs(&function.inputs, args)?;
        check_native_amounts(&function.inputs, &values)?;
        encode_values(&function, &values)
    }
}

macro_rules! precompile {
    ($name:literal, $index:literal, $file:literal, $description:literal, $deprecated:literal) => {
        Precompile {
            name: $name,
            index: $index,
            abi_file: $file,
            description: $description,
            deprecated: $deprecated,
            abi_json: include_str!(concat!("../abi/", $file)),
        }
    };
}

include!("precompile_catalog.rs");

/// Find a precompile by its exact catalog name.
pub fn get_precompile(name: &str) -> Result<&'static Precompile> {
    PRECOMPILES
        .iter()
        .find(|item| item.name == name)
        .ok_or_else(|| {
            let mut names = PRECOMPILES.iter().map(|item| item.name).collect::<Vec<_>>();
            names.sort_unstable();
            invalid(format!(
                "unknown precompile {name:?}. Available: {}",
                names.join(", ")
            ))
        })
}

/// The pinned warning for an individually deprecated function, if present.
pub fn function_deprecation(precompile_name: &str, function_name: &str) -> Option<&'static str> {
    PRECOMPILE_FUNCTION_DEPRECATIONS
        .iter()
        .find_map(|&(precompile, function, note)| {
            (precompile == precompile_name && function == function_name).then_some(note)
        })
}

/// The substrate role played by the caller's ss58 mirror, when documented.
pub fn caller_role(precompile_name: &str, function_name: &str) -> Option<&'static str> {
    PRECOMPILE_CALLER_ROLES
        .iter()
        .find_map(|&(precompile, function, role)| {
            (precompile == precompile_name && function == function_name).then_some(role)
        })
}

/// Parse a CLI-shaped JSON value into one typed ABI argument.
///
/// Arrays accept JSON arrays, JSON array strings, or comma-separated strings.
/// Other JSON inputs use bounded Python-style text before comma splitting.
/// Tuples accept JSON arrays. Byte parameters accept prefixed hex, and
/// `bytes32` also accepts SS58 keys. Fixed-size bytes require the exact width.
/// Integer input is exact decimal or `0x` hexadecimal, without float rounding.
pub fn coerce_argument(abi_type: &str, raw: &Value) -> Result<DynSolValue> {
    check_type_text(abi_type)?;
    let ty = DynSolType::parse(abi_type).map_err(abi_error)?;
    check_type(&ty, 0)?;
    coerce_value(&ty, raw, &mut Budget::new(), 0)
}

/// ABI-encode a generic contract function, including its four-byte selector.
///
/// Solidity integer widths are preserved. Use [`Precompile::encode_call`] for
/// native precompile calls so native rao amounts also receive a `u64` check.
pub fn encode_call(function: &Function, args: &[Value]) -> Result<String> {
    encode_values(function, &coerce_inputs(&function.inputs, args)?).map(hex_call)
}

fn hex_call(bytes: Vec<u8>) -> String {
    format!("0x{}", hex::encode(bytes))
}

fn encode_values(function: &Function, values: &[DynSolValue]) -> Result<Vec<u8>> {
    check_byte_length(add(4, encoded_arguments_size(values)?)?)?;
    let bytes = function.abi_encode_input(values).map_err(abi_error)?;
    check_byte_length(bytes.len())?;
    Ok(bytes)
}

/// Decode an `eth_call` 0x-hex result into JSON-compatible values.
///
/// Full-width integers remain JSON integer tokens; bytes become 0x-hex and
/// tuples become arrays. An empty result follows Python's empty-list behavior.
pub fn decode_result(function: &Function, data: &str) -> Result<Vec<Value>> {
    if data.len() > MAX_ABI_BYTES * 2 + 2 {
        return Err(invalid("ABI result exceeds 16 MiB limit"));
    }
    let bytes = python_fromhex(data.strip_prefix("0x").unwrap_or(data))?;
    decode_result_bytes(function, &bytes)
}

/// Decode an `eth_call` result supplied as raw ABI bytes.
pub fn decode_result_bytes(function: &Function, data: &[u8]) -> Result<Vec<Value>> {
    check_byte_length(data.len())?;
    if function.outputs.is_empty() || data.is_empty() {
        return Ok(Vec::new());
    }
    let types = resolve_params(&function.outputs)?;
    // Preflight the decoded size before asking Alloy to allocate nested values.
    // Repeated offsets otherwise let a small reply expand into enormous output.
    scan_sequence(&types, data, 0, &mut Budget::new(), 0)?;
    let decoded = function.abi_decode_output(data).map_err(abi_error)?;
    decoded.iter().map(jsonable).collect()
}

/// Echo paired arguments with ss58 keys and Python-compatible native amount previews.
pub fn describe_arguments(function: &Function, args: &[Value]) -> Result<BTreeMap<String, String>> {
    // Python uses zip here; encode_call separately enforces full arity.
    let paired = function.inputs.len().min(args.len());
    let values = coerce_inputs(&function.inputs[..paired], &args[..paired])?;
    let mut described = BTreeMap::new();
    for ((param, value), raw) in function.inputs.iter().zip(&values).zip(args) {
        let text = match value {
            DynSolValue::FixedBytes(word, 32) => {
                let ss58 =
                    addresses::pubkey_to_ss58_with_prefix(word.as_slice(), crate::SS58_FORMAT)?;
                format!("0x{} (ss58 {ss58})", hex::encode(word))
            }
            DynSolValue::Uint(amount, _) if gamma_argument(&function.name, &param.name) => {
                let units = U256::from(1_000_000_000u64);
                let whole = grouped(*amount / units);
                let fraction = (*amount % units).to::<u32>();
                format!("{} (= {whole}.{fraction:09} gamma)", grouped(*amount))
            }
            DynSolValue::Uint(amount, _) if RAO_PARAM_NAMES.contains(&param.name.as_str()) => {
                let amount = native_amount(*amount, &param.name)?;
                format!(
                    "{} rao (= {} TAO/alpha)",
                    grouped(amount),
                    rtao_primitives::pyfmt::fmt_comma_9f(rtao_primitives::pyfmt::rao_to_f64(
                        amount
                    ))
                )
            }
            _ => argument_text(raw)?,
        };
        described.insert(param.name.clone(), text);
    }
    Ok(described)
}

// Parameter names follow `_GAMMA_PARAMS` in the pinned Python adapter.
fn gamma_argument(function: &str, parameter: &str) -> bool {
    matches!(
        (function, parameter),
        (
            "mintGamma" | "mintGammaWithStake",
            "minAmountOut" | "dailySpendCap"
        ) | (
            "setGammaDepositDailySpendCap" | "depositGamma",
            "dailySpendCap"
        ) | (
            "moveGamma" | "spendGamma" | "depositGamma" | "withdrawGamma" | "transferGamma",
            "amount"
        )
    )
}

pub(crate) fn find_function<'a>(
    functions: impl Iterator<Item = &'a Function>,
    name: &str,
    source: &str,
) -> Result<&'a Function> {
    let functions = functions.collect::<Vec<_>>();
    let found = functions.iter().copied().find(|function| {
        if name.contains('(') {
            function.signature() == name
        } else {
            function.name == name
        }
    });
    found.ok_or_else(|| {
        let mut available = functions
            .into_iter()
            .map(|function| function.name.as_str())
            .collect::<Vec<_>>();
        available.sort_unstable();
        let available = available.join(", ");
        invalid(format!(
            "{source} has no function {name:?}. Available: {}",
            if available.is_empty() {
                "(none)"
            } else {
                &available
            }
        ))
    })
}

pub(crate) fn coerce_inputs(params: &[Param], args: &[Value]) -> Result<Vec<DynSolValue>> {
    if params.len() != args.len() {
        return Err(invalid(format!(
            "expected {} ABI argument(s), got {}",
            params.len(),
            args.len()
        )));
    }
    let types = resolve_params(params)?;
    let mut budget = Budget::new();
    types
        .iter()
        .zip(args)
        .map(|(ty, value)| coerce_value(ty, value, &mut budget, 0))
        .collect()
}

fn resolve_params(params: &[Param]) -> Result<Vec<DynSolType>> {
    if params.len() > MAX_ABI_ITEMS {
        return Err(invalid("ABI parameter list exceeds item limit"));
    }
    params
        .iter()
        .map(|param| {
            check_param(param, 0)?;
            let ty = param.resolve().map_err(abi_error)?;
            check_type(&ty, 0)?;
            Ok(ty)
        })
        .collect()
}

fn check_param(param: &Param, depth: usize) -> Result<()> {
    if depth > MAX_ABI_DEPTH || param.components.len() > MAX_ABI_ITEMS {
        return Err(invalid("ABI parameter exceeds nesting or item limit"));
    }
    check_type_text(&param.ty)?;
    for component in &param.components {
        check_param(component, depth + 1)?;
    }
    Ok(())
}

fn check_type_text(text: &str) -> Result<()> {
    if text.len() > MAX_ABI_BYTES
        || text
            .bytes()
            .filter(|byte| matches!(byte, b'[' | b'('))
            .count()
            > MAX_ABI_DEPTH
    {
        return Err(invalid("ABI type exceeds nesting or size limit"));
    }
    Ok(())
}

fn check_type(ty: &DynSolType, depth: usize) -> Result<usize> {
    if depth > MAX_ABI_DEPTH {
        return Err(invalid("ABI type exceeds nesting limit"));
    }
    let words =
        match ty {
            DynSolType::Array(inner) => check_type(inner, depth + 1)?,
            DynSolType::FixedArray(inner, count) => check_type(inner, depth + 1)?
                .checked_mul(*count)
                .ok_or_else(|| invalid("ABI fixed array is too large"))?,
            DynSolType::Tuple(types) => {
                let mut total = 0usize;
                for inner in types {
                    total = total
                        .checked_add(check_type(inner, depth + 1)?)
                        .ok_or_else(|| invalid("ABI tuple is too large"))?;
                }
                total.max(1)
            }
            DynSolType::Int(bits) | DynSolType::Uint(bits)
                if !(8..=256).contains(bits) || !bits.is_multiple_of(8) =>
            {
                return Err(invalid("invalid Solidity integer width"));
            }
            DynSolType::FixedBytes(size) if !(1..=32).contains(size) => {
                return Err(invalid("invalid Solidity fixed-bytes width"));
            }
            _ => 1,
        };
    if words > MAX_ABI_ITEMS {
        return Err(invalid("ABI type exceeds item limit"));
    }
    Ok(words)
}

fn coerce_value(
    ty: &DynSolType,
    raw: &Value,
    budget: &mut Budget,
    depth: usize,
) -> Result<DynSolValue> {
    budget.item(depth)?;
    match ty {
        DynSolType::Array(inner) | DynSolType::FixedArray(inner, _) => {
            let parts = argument_parts(raw)?;
            if let DynSolType::FixedArray(_, count) = ty
                && parts.len() != *count
            {
                return Err(invalid(format!(
                    "expected {count} array entries, got {}",
                    parts.len()
                )));
            }
            if parts.len() > budget.items {
                return Err(invalid("ABI argument exceeds item limit"));
            }
            let values = parts
                .iter()
                .map(|part| coerce_value(inner, part, budget, depth + 1))
                .collect::<Result<Vec<_>>>()?;
            Ok(if matches!(ty, DynSolType::Array(_)) {
                DynSolValue::Array(values)
            } else {
                DynSolValue::FixedArray(values)
            })
        }
        DynSolType::Tuple(types) => {
            if !matches!(raw, Value::Array(_) | Value::String(_)) {
                return Err(invalid("expected an ABI array or tuple"));
            }
            let parts = argument_parts(raw)?;
            if parts.len() != types.len() {
                return Err(invalid(format!(
                    "expected {} tuple entries, got {}",
                    types.len(),
                    parts.len()
                )));
            }
            Ok(DynSolValue::Tuple(
                types
                    .iter()
                    .zip(parts.iter())
                    .map(|(ty, part)| coerce_value(ty, part, budget, depth + 1))
                    .collect::<Result<Vec<_>>>()?,
            ))
        }
        DynSolType::String => {
            let text = argument_text(raw)?;
            budget.bytes(text.len())?;
            Ok(DynSolValue::String(python_strip(&text).to_owned()))
        }
        DynSolType::Bool => {
            budget.bytes(32)?;
            let text = argument_text(raw)?;
            let value = match python_strip(&text).to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "y" => true,
                "0" | "false" | "no" | "n" => false,
                _ => return Err(invalid("bool expects a boolean (true/false)")),
            };
            Ok(DynSolValue::Bool(value))
        }
        DynSolType::Bytes | DynSolType::FixedBytes(_) => {
            let bytes = argument_bytes(raw, ty, budget)?;
            if let DynSolType::FixedBytes(size) = ty {
                if bytes.len() != *size {
                    return Err(invalid(format!(
                        "bytes{size} expects exactly {size} bytes, got {}",
                        bytes.len()
                    )));
                }
                let mut word = [0u8; 32];
                word[..bytes.len()].copy_from_slice(&bytes);
                Ok(DynSolValue::FixedBytes(B256::from(word), *size))
            } else {
                Ok(DynSolValue::Bytes(bytes))
            }
        }
        _ => {
            let text = argument_text(raw)?;
            budget.bytes(text.len().max(32))?;
            let text = python_strip(&text);
            let normalized;
            let text = if matches!(ty, DynSolType::Int(_) | DynSolType::Uint(_)) {
                normalized = python_integer_text(text)?;
                normalized.as_str()
            } else {
                text
            };
            let value = ty.coerce_str(text).map_err(abi_error)?;
            check_integer_width(&value)?;
            Ok(value)
        }
    }
}

pub(crate) fn python_strip(value: &str) -> &str {
    value.trim_matches(|character: char| {
        character.is_whitespace() || matches!(character, '\u{1c}'..='\u{1f}')
    })
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn python_integer_text(text: &str) -> Result<String> {
    // The Python adapter recognizes 0x and 0X with an optional minus sign.
    let (unsigned, negative) = text
        .strip_prefix('-')
        .map_or((text, false), |body| (body, true));
    let (body, hexadecimal) = if let Some(body) = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
    {
        (body, true)
    } else {
        (text.strip_prefix('+').unwrap_or(unsigned), false)
    };
    let limit = if hexadecimal { 64 } else { 78 };
    let mut digits = String::with_capacity(limit);
    let mut unicode_digits = BTreeMap::new();
    let mut previous_digit = false;
    let mut any_digit = false;
    let mut decimal_digits = 0;
    for (index, character) in body.chars().enumerate() {
        if character == '_' {
            // int(text,16) permits one separator immediately after 0x too.
            if !previous_digit && !(hexadecimal && index == 0) {
                return Err(invalid("invalid separator in ABI integer"));
            }
            previous_digit = false;
            continue;
        }
        let digit = if character.is_ascii() {
            hex_nibble(character as u8).filter(|digit| hexadecimal || *digit < 10)
        } else if let Some(digit) = unicode_digits.get(&character) {
            Some(*digit)
        } else {
            // Reuse the shared parser's pinned Python Unicode Nd identity.
            // Cache each accepted character, rather than constructing a BigInt
            // for every occurrence in a long leading-zero spelling.
            let mut buffer = [0; 4];
            let digit = rtao_primitives::pyfmt::parse_integer(character.encode_utf8(&mut buffer))
                .and_then(|integer| integer.to_string().parse::<u8>().ok())
                .filter(|digit| *digit < 10);
            if let Some(digit) = digit {
                unicode_digits.insert(character, digit);
            }
            digit
        }
        .ok_or_else(|| invalid("ABI integers require exact decimal or 0x hexadecimal input"))?;
        if !hexadecimal {
            decimal_digits += 1;
            if decimal_digits > 4_300 {
                return Err(invalid("ABI decimal integer exceeds Python's digit limit"));
            }
        }
        previous_digit = true;
        any_digit = true;
        if digit != 0 || !digits.is_empty() {
            // Bound significant digits before handing text to an integer
            // parser. All Solidity widths fit within 64 hex /78 decimal digits;
            // leading zeroes remain a linear scan under the input byte budget.
            if digits.len() == limit {
                return Err(invalid("ABI integer exceeds 256 bits"));
            }
            digits.push(char::from(b"0123456789abcdef"[usize::from(digit)]));
        }
    }
    if !any_digit || !previous_digit {
        return Err(invalid("incomplete ABI integer"));
    }
    if digits.is_empty() {
        digits.push('0');
    }
    let sign = if negative && digits != "0" { "-" } else { "" };
    let prefix = if hexadecimal { "0x" } else { "" };
    Ok(format!("{sign}{prefix}{digits}"))
}

fn python_fromhex(text: &str) -> Result<Vec<u8>> {
    // bytes.fromhex accepts six ASCII whitespace bytes between whole byte
    // pairs. Removing all whitespace would incorrectly accept split nibbles.
    let groups = || {
        text.as_bytes()
            .split(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c))
    };
    let mut count = 0usize;
    for group in groups() {
        if !group.len().is_multiple_of(2) || !group.iter().all(|byte| hex_nibble(*byte).is_some()) {
            return Err(invalid("invalid ABI hexadecimal byte pair"));
        }
        count = add(count, group.len() / 2)?;
        check_byte_length(count)?;
    }
    // Validate grammar and decoded size before allocating the decoded buffer.
    let mut bytes = vec![0; count];
    let mut offset = 0usize;
    for group in groups() {
        let end = add(offset, group.len() / 2)?;
        hex::decode_to_slice(group, &mut bytes[offset..end]).map_err(abi_error)?;
        offset = end;
    }
    Ok(bytes)
}

fn argument_bytes(raw: &Value, ty: &DynSolType, budget: &mut Budget) -> Result<Vec<u8>> {
    let text = argument_text(raw)?;
    budget.bytes(text.len().max(32))?;
    let text = python_strip(&text);
    if let Some(hex_text) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        return python_fromhex(hex_text);
    }
    if matches!(ty, DynSolType::FixedBytes(32)) {
        let key = addresses::ss58_to_pubkey(text)?;
        return python_fromhex(key.strip_prefix("0x").unwrap_or(&key));
    }
    Err(invalid("ABI bytes require 0x-prefixed hex"))
}

fn argument_text(raw: &Value) -> Result<String> {
    fn append(out: &mut String, text: &str, budget: &mut Budget) -> Result<()> {
        budget.bytes(text.len())?;
        out.push_str(text);
        Ok(())
    }
    fn render(
        raw: &Value,
        nested: bool,
        out: &mut String,
        budget: &mut Budget,
        depth: usize,
    ) -> Result<()> {
        budget.item(depth)?;
        match raw {
            Value::Null => append(out, "None", budget),
            Value::Bool(value) => append(out, if *value { "True" } else { "False" }, budget),
            Value::String(text) if nested => {
                check_byte_length(text.len())?;
                append(out, &rtao_primitives::pyfmt::string_repr(text), budget)
            }
            Value::String(text) => append(out, text, budget),
            Value::Number(number) => {
                let text = number.to_string();
                let rendered = if text.contains(['.', 'e', 'E']) {
                    rtao_primitives::pyfmt::float_repr(text.parse::<f64>().map_err(abi_error)?)
                } else {
                    text
                };
                append(out, &rendered, budget)
            }
            Value::Array(values) => {
                append(out, "[", budget)?;
                for (index, value) in values.iter().enumerate() {
                    if index != 0 {
                        append(out, ", ", budget)?;
                    }
                    render(value, true, out, budget, depth + 1)?;
                }
                append(out, "]", budget)
            }
            Value::Object(values) => {
                append(out, "{", budget)?;
                for (index, (key, value)) in values.iter().enumerate() {
                    if index != 0 {
                        append(out, ", ", budget)?;
                    }
                    check_byte_length(key.len())?;
                    append(out, &rtao_primitives::pyfmt::string_repr(key), budget)?;
                    append(out, ": ", budget)?;
                    render(value, true, out, budget, depth + 1)?;
                }
                append(out, "}", budget)
            }
        }
    }
    let mut out = String::new();
    render(raw, false, &mut out, &mut Budget::new(), 0)?;
    Ok(out)
}

fn argument_parts(raw: &Value) -> Result<Cow<'_, [Value]>> {
    argument_parts_with_limit(raw, MAX_ABI_ITEMS)
}

fn argument_parts_with_limit(raw: &Value, max_items: usize) -> Result<Cow<'_, [Value]>> {
    let text = match raw {
        Value::Array(parts) => {
            if parts.len() > max_items {
                return Err(invalid("ABI array exceeds item limit"));
            }
            return Ok(Cow::Borrowed(parts));
        }
        Value::String(text) => Cow::Borrowed(text.as_str()),
        _ => Cow::Owned(argument_text(raw)?),
    };
    check_byte_length(text.len())?;
    let text = python_strip(&text);
    let parts = if text.starts_with('[') {
        let mut deserializer = serde_json::Deserializer::from_str(text);
        let parts = ArgumentArraySeed { max_items }
            .deserialize(&mut deserializer)
            .map_err(Error::Json)?;
        deserializer.end().map_err(Error::Json)?;
        parts
    } else {
        // Check before collection: even a bounded string can contain millions
        // of empty comma-separated elements.
        if text.bytes().filter(|byte| *byte == b',').count() >= max_items {
            return Err(invalid("ABI array exceeds item limit"));
        }
        text.split(',')
            .map(|part| Value::String(python_strip(part).to_owned()))
            .collect::<Vec<_>>()
    };
    Ok(Cow::Owned(parts))
}

struct ArgumentArraySeed {
    max_items: usize,
}

impl<'de> DeserializeSeed<'de> for ArgumentArraySeed {
    type Value = Vec<Value>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<Vec<Value>, D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for ArgumentArraySeed {
    type Value = Vec<Value>;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("an ABI argument array within its item limit")
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut sequence: A,
    ) -> std::result::Result<Vec<Value>, A::Error> {
        let mut remaining = self.max_items;
        let mut values = Vec::new();
        while let Some(value) = sequence.next_element_seed(ArgumentElementSeed(&mut remaining))? {
            values.push(value);
        }
        Ok(values)
    }
}

struct ArgumentElementSeed<'a>(&'a mut usize);

impl<'de> DeserializeSeed<'de> for ArgumentElementSeed<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<Value, D::Error> {
        *self.0 = self.0.checked_sub(1).ok_or_else(|| {
            <D::Error as serde::de::Error>::custom("ABI array exceeds item limit")
        })?;
        Value::deserialize(deserializer)
    }
}

fn check_native_amounts(params: &[Param], values: &[DynSolValue]) -> Result<()> {
    for (param, value) in params.iter().zip(values) {
        if RAO_PARAM_NAMES.contains(&param.name.as_str())
            && let DynSolValue::Uint(amount, _) = value
        {
            native_amount(*amount, &param.name)?;
        }
    }
    Ok(())
}

fn native_amount(amount: U256, name: &str) -> Result<u64> {
    u64::try_from(amount)
        .map_err(|_| invalid(format!("native rao argument {name:?} exceeds u64::MAX")))
}

fn grouped(amount: impl std::fmt::Display) -> String {
    let digits = amount.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

pub(crate) fn encoded_arguments_size(values: &[DynSolValue]) -> Result<usize> {
    let mut total = 0usize;
    for value in values {
        let size = match value {
            DynSolValue::Bytes(bytes) => add(64, add(bytes.len(), 31)? / 32 * 32)?,
            DynSolValue::String(text) => add(64, add(text.len(), 31)? / 32 * 32)?,
            DynSolValue::Array(values) => add(64, encoded_arguments_size(values)?)?,
            DynSolValue::FixedArray(values) | DynSolValue::Tuple(values) => {
                let inner = encoded_arguments_size(values)?;
                if values.iter().any(value_is_dynamic) {
                    add(32, inner)?
                } else {
                    inner
                }
            }
            _ => 32,
        };
        total = add(total, size)?;
        check_byte_length(total)?;
    }
    Ok(total)
}

fn value_is_dynamic(value: &DynSolValue) -> bool {
    match value {
        DynSolValue::Bytes(_) | DynSolValue::String(_) | DynSolValue::Array(_) => true,
        DynSolValue::FixedArray(values) | DynSolValue::Tuple(values) => {
            values.iter().any(value_is_dynamic)
        }
        _ => false,
    }
}

fn jsonable(value: &DynSolValue) -> Result<Value> {
    check_integer_width(value)?;
    match value {
        DynSolValue::Bool(value) => Ok(Value::Bool(*value)),
        DynSolValue::Int(value, _) => serde_json::from_str(&value.to_string()).map_err(Error::Json),
        DynSolValue::Uint(value, _) => {
            serde_json::from_str(&value.to_string()).map_err(Error::Json)
        }
        DynSolValue::FixedBytes(word, size) => {
            Ok(Value::String(format!("0x{}", hex::encode(&word[..*size]))))
        }
        DynSolValue::Bytes(bytes) => Ok(Value::String(format!("0x{}", hex::encode(bytes)))),
        DynSolValue::Address(address) => Ok(Value::String(format!(
            "0x{}",
            hex::encode(address.as_slice())
        ))),
        DynSolValue::Function(function) => Ok(Value::String(format!(
            "0x{}",
            hex::encode(function.as_slice())
        ))),
        DynSolValue::String(text) => Ok(Value::String(text.clone())),
        DynSolValue::Array(values)
        | DynSolValue::FixedArray(values)
        | DynSolValue::Tuple(values) => values
            .iter()
            .map(jsonable)
            .collect::<Result<Vec<_>>>()
            .map(Value::Array),
    }
}

fn check_integer_width(value: &DynSolValue) -> Result<()> {
    match value {
        DynSolValue::Int(value, bits) => {
            // Apply the signed lower bound explicitly, including decoded
            // sub-256-bit values whose high bits are not canonical.
            let limit = U256::from(1u8) << (bits - 1);
            let magnitude = value.unsigned_abs();
            if (value.is_negative() && magnitude > limit)
                || (!value.is_negative() && magnitude >= limit)
            {
                return Err(invalid(format!("integer is outside int{bits}")));
            }
        }
        DynSolValue::Uint(value, bits) if value.bit_len() > *bits => {
            return Err(invalid(format!("integer is outside uint{bits}")));
        }
        _ => {}
    }
    Ok(())
}

struct Budget {
    items: usize,
    remaining_bytes: usize,
}

impl Budget {
    fn new() -> Self {
        Self {
            items: MAX_ABI_ITEMS,
            remaining_bytes: MAX_ABI_BYTES,
        }
    }
    fn item(&mut self, depth: usize) -> Result<()> {
        if depth > MAX_ABI_DEPTH {
            return Err(invalid("ABI value exceeds nesting limit"));
        }
        self.items = self
            .items
            .checked_sub(1)
            .ok_or_else(|| invalid("ABI value exceeds item limit"))?;
        Ok(())
    }
    fn bytes(&mut self, count: usize) -> Result<()> {
        self.remaining_bytes = self
            .remaining_bytes
            .checked_sub(count)
            .ok_or_else(|| invalid("decoded ABI value exceeds 16 MiB limit"))?;
        Ok(())
    }
}

fn check_byte_length(length: usize) -> Result<()> {
    if length > MAX_ABI_BYTES {
        return Err(invalid("ABI input exceeds 16 MiB limit"));
    }
    Ok(())
}

fn abi_error(error: impl std::fmt::Display) -> Error {
    invalid(format!("invalid ABI: {error}"))
}
fn invalid(message: impl Into<String>) -> Error {
    Error::Validation(message.into())
}

fn is_dynamic(ty: &DynSolType) -> bool {
    match ty {
        DynSolType::Bytes | DynSolType::String | DynSolType::Array(_) => true,
        DynSolType::FixedArray(inner, _) => is_dynamic(inner),
        DynSolType::Tuple(types) => types.iter().any(is_dynamic),
        _ => false,
    }
}

fn head_size(ty: &DynSolType) -> Result<usize> {
    if is_dynamic(ty) {
        return Ok(32);
    }
    match ty {
        DynSolType::FixedArray(inner, count) => head_size(inner)?.checked_mul(*count),
        DynSolType::Tuple(types) => types
            .iter()
            .try_fold(0usize, |sum, ty| sum.checked_add(head_size(ty).ok()?)),
        _ => Some(32),
    }
    .ok_or_else(|| invalid("ABI head size overflow"))
}

fn at(data: &[u8], start: usize, length: usize) -> Result<&[u8]> {
    data.get(
        start
            ..start
                .checked_add(length)
                .ok_or_else(|| invalid("ABI offset overflow"))?,
    )
    .ok_or_else(|| invalid("truncated ABI data"))
}

fn usize_word(data: &[u8], start: usize) -> Result<usize> {
    let word = at(data, start, 32)?;
    if word[..24].iter().any(|byte| *byte != 0) {
        return Err(invalid("ABI length or offset exceeds host limit"));
    }
    let mut tail = [0u8; 8];
    tail.copy_from_slice(&word[24..]);
    usize::try_from(u64::from_be_bytes(tail)).map_err(abi_error)
}

fn add(left: usize, right: usize) -> Result<usize> {
    left.checked_add(right)
        .ok_or_else(|| invalid("ABI offset overflow"))
}

fn scan_sequence(
    types: &[DynSolType],
    data: &[u8],
    base: usize,
    budget: &mut Budget,
    depth: usize,
) -> Result<()> {
    let mut size = 0usize;
    for ty in types {
        size = add(size, head_size(ty)?)?;
    }
    at(data, base, size)?;
    let mut head = base;
    for ty in types {
        scan_head(ty, data, base, head, size, budget, depth)?;
        head = add(head, head_size(ty)?)?;
    }
    Ok(())
}

fn scan_repeated(
    ty: &DynSolType,
    count: usize,
    data: &[u8],
    base: usize,
    budget: &mut Budget,
    depth: usize,
) -> Result<()> {
    if count > budget.items {
        return Err(invalid("ABI array exceeds item limit"));
    }
    let step = head_size(ty)?;
    let size = step
        .checked_mul(count)
        .ok_or_else(|| invalid("ABI array size overflow"))?;
    at(data, base, size)?;
    let mut head = base;
    for _ in 0..count {
        scan_head(ty, data, base, head, size, budget, depth)?;
        head = add(head, step)?;
    }
    Ok(())
}

fn scan_head(
    ty: &DynSolType,
    data: &[u8],
    base: usize,
    head: usize,
    size: usize,
    budget: &mut Budget,
    depth: usize,
) -> Result<()> {
    let value = if is_dynamic(ty) {
        let offset = usize_word(data, head)?;
        if offset < size || !offset.is_multiple_of(32) {
            return Err(invalid("invalid ABI tail offset"));
        }
        add(base, offset)?
    } else {
        head
    };
    scan_value(ty, data, value, budget, depth)
}

fn scan_value(
    ty: &DynSolType,
    data: &[u8],
    start: usize,
    budget: &mut Budget,
    depth: usize,
) -> Result<()> {
    budget.item(depth)?;
    match ty {
        DynSolType::Bytes | DynSolType::String => {
            let length = usize_word(data, start)?;
            let padded_length = add(length, 31)? / 32 * 32;
            let payload = at(data, add(start, 32)?, padded_length)?;
            if payload[length..].iter().any(|byte| *byte != 0) {
                return Err(invalid("nonzero ABI bytes/string padding"));
            }
            if matches!(ty, DynSolType::String) {
                std::str::from_utf8(&payload[..length]).map_err(abi_error)?;
            }
            budget.bytes(add(32, length)?)
        }
        DynSolType::Array(inner) => {
            let count = usize_word(data, start)?;
            scan_repeated(inner, count, data, add(start, 32)?, budget, depth + 1)
        }
        DynSolType::FixedArray(inner, count) => {
            scan_repeated(inner, *count, data, start, budget, depth + 1)
        }
        DynSolType::Tuple(types) => scan_sequence(types, data, start, budget, depth + 1),
        _ => {
            let word = at(data, start, 32)?;
            let valid = match ty {
                DynSolType::Uint(bits) => word[..32 - bits / 8].iter().all(|byte| *byte == 0),
                DynSolType::Int(bits) => {
                    let first = 32 - bits / 8;
                    let padding = if word[first] & 0x80 == 0 { 0 } else { 0xff };
                    word[..first].iter().all(|byte| *byte == padding)
                }
                DynSolType::Bool => word[..31].iter().all(|byte| *byte == 0) && word[31] <= 1,
                DynSolType::FixedBytes(size) => word[*size..].iter().all(|byte| *byte == 0),
                DynSolType::Address => word[..12].iter().all(|byte| *byte == 0),
                DynSolType::Function => word[24..].iter().all(|byte| *byte == 0),
                _ => false,
            };
            if !valid {
                return Err(invalid("noncanonical ABI scalar word"));
            }
            budget.bytes(32)
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    // Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_evm.py @ 5749dbfbe4a78ccd3938d46ffae45e059488feb7 (Apache-2.0); modified by rtao.
    #[test]
    // pyt: tests/unit/test_evm.py::TestPrecompileEncoding::test_liquid_alpha_consensus_mode_calls_encode
    fn subnet_liquid_alpha_consensus_mode_abi_matches_public_types() {
        let subnet = get_precompile("subnet").unwrap();
        let get = subnet.function("getLiquidAlphaConsensusMode").unwrap();
        assert_eq!(
            subnet
                .encode_call("getLiquidAlphaConsensusMode", &[json!(1)])
                .unwrap()
                .len(),
            2 + 8 + 64
        );
        assert_eq!(get.inputs[0].ty, "uint16");
        assert_eq!(get.outputs[0].ty, "uint8");
        assert_eq!(get.state_mutability, alloy_json_abi::StateMutability::View);
        let set = subnet.function("setLiquidAlphaConsensusMode").unwrap();
        assert_eq!(
            set.state_mutability,
            alloy_json_abi::StateMutability::Payable
        );
        assert!(set.outputs.is_empty());
        let mut result = [0; 32];
        result[31] = 2;
        assert_eq!(decode_result_bytes(&get, &result).unwrap(), vec![json!(2)]);
        result[30] = 1;
        assert!(decode_result_bytes(&get, &result).is_err());
        let call = subnet
            .encode_call("setLiquidAlphaConsensusMode", &[json!(7), json!(2)])
            .unwrap();
        assert_eq!(call.len(), 2 + 8 + 64 * 2);
        assert!(
            subnet
                .encode_call("setLiquidAlphaConsensusMode", &[json!(7), json!(256)])
                .is_err()
        );
    }

    #[test]
    fn production_catalog_and_all_hints_match_authenticated_python_declarations() {
        const SOURCE: &str = "sdk/python/bittensor/evm/precompiles.py";
        let tree = include_str!("../../../vendor/upstream/tree.txt");
        let pinned_blob = tree
            .lines()
            .filter_map(|line| line.split_once(" blob ")?.1.split_once('\t'))
            .find_map(|(blob, path)| (path == SOURCE).then_some(blob))
            .expect("precompile source is missing from the pinned upstream tree");
        let tables: Value = serde_json::from_str(include_str!(
            "../../../vendor/upstream/extracted/named_tables.json"
        ))
        .unwrap();
        let table = &tables["tables"][SOURCE];
        assert_eq!(table["provenance"]["blob"], pinned_blob);
        let values = &table["values"];
        let records = values["PRECOMPILES"]["value"]["dict"].as_array().unwrap();
        assert_eq!(records.len(), PRECOMPILES.len());
        for (record, native) in records.iter().zip(PRECOMPILES) {
            assert_eq!(record[0], native.name);
            assert_eq!(record[1]["constructor"], "Precompile");
            assert_eq!(
                record[1]["fields"],
                json!({
                    "name": native.name, "index": native.index, "abi_file": native.abi_file,
                    "description": native.description, "deprecated": native.deprecated
                })
            );
            assert_eq!(
                native.address(),
                format!("0x{:040x}", record[1]["fields"]["index"].as_u64().unwrap())
            );
        }
        assert_eq!(
            json!(STANDARD_PRECOMPILES),
            values["STANDARD_PRECOMPILES"]["value"]["dict"]
        );
        let expected_rao = values["_RAO_PARAM_NAMES"]["value"]["frozenset"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap())
            .collect::<std::collections::BTreeSet<_>>();
        let actual_rao = RAO_PARAM_NAMES
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(RAO_PARAM_NAMES.len(), actual_rao.len());
        assert_eq!(actual_rao, expected_rao);
        for (name, native) in [
            ("DEPRECATED_FUNCTIONS", PRECOMPILE_FUNCTION_DEPRECATIONS),
            ("CALLER_ROLES", PRECOMPILE_CALLER_ROLES),
        ] {
            let expected = values[name]["value"]["dict"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|pair| {
                    pair[1]["dict"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(move |entry| {
                            (
                                pair[0].as_str().unwrap(),
                                entry[0].as_str().unwrap(),
                                entry[1].as_str().unwrap(),
                            )
                        })
                })
                .collect::<Vec<_>>();
            assert_eq!(native, expected.as_slice());
            for (precompile, function, note) in native {
                let actual = if name == "CALLER_ROLES" {
                    caller_role(precompile, function)
                } else {
                    function_deprecation(precompile, function)
                };
                assert_eq!(actual, Some(*note));
            }
        }
        for precompile in PRECOMPILES {
            for function in precompile.functions().unwrap() {
                let source_hint = |name: &str| {
                    values[name]["value"]["dict"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|pair| pair[0] == precompile.name)
                        .and_then(|pair| {
                            pair[1]["dict"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .find(|entry| entry[0] == function.name)
                                .and_then(|entry| entry[1].as_str())
                        })
                };
                let expected_role = source_hint("CALLER_ROLES");
                let expected_note = source_hint("DEPRECATED_FUNCTIONS");
                assert_eq!(caller_role(precompile.name, &function.name), expected_role);
                assert_eq!(
                    function_deprecation(precompile.name, &function.name),
                    expected_note
                );
            }
        }
        assert_eq!(caller_role("unknown", "unknown"), None);
        assert_eq!(function_deprecation("unknown", "unknown"), None);
    }

    #[test]
    // pyt: tests/unit/test_evm.py::TestVendoredAbiSync::test_every_registered_abi_file_is_vendored
    fn catalog_embeds_every_registered_abi_and_runtime_index() {
        let expected = [
            ("balance-transfer", 2048),
            ("staking", 2049),
            ("metagraph", 2050),
            ("subnet", 2051),
            ("neuron", 2052),
            ("staking-v2", 2053),
            ("uid-lookup", 2054),
            ("alpha", 2056),
            ("crowdloan", 2057),
            ("leasing", 2058),
            ("proxy", 2059),
            ("address-mapping", 2060),
            ("voting-power", 2061),
            ("balance", 2062),
            ("scheduler", 2063),
            ("drand", 2064),
            ("timestamp", 2065),
            ("runtime-configuration", 2066),
            ("precompile-registry", 2067),
            ("gamma", 2068),
            ("ed25519-verify", 1026),
            ("sr25519-verify", 1027),
        ];
        assert_eq!(PRECOMPILES.len(), expected.len());
        for (precompile, (name, index)) in PRECOMPILES.iter().zip(expected) {
            assert_eq!((precompile.name, precompile.index), (name, index));
            assert_eq!(precompile.address().len(), 42);
            assert!(!precompile.functions().expect("embedded ABI").is_empty());
            assert_eq!(get_precompile(name).unwrap(), precompile);
        }
        assert_eq!(
            get_precompile("balance-transfer").unwrap().address(),
            "0x0000000000000000000000000000000000000800"
        );
        assert!(get_precompile("staking").unwrap().deprecated);
        assert_eq!(STANDARD_PRECOMPILES.len(), 11);
        assert!(STANDARD_PRECOMPILES.contains(&("bn128-add", 9)));
        assert!(get_precompile("unknown").is_err());
    }

    #[test]
    fn catalog_function_enumeration_matches_each_raw_abi_array_order() {
        let mut has_non_alphabetical_abi = false;
        for precompile in PRECOMPILES {
            let raw: Value = serde_json::from_str(precompile.abi_json()).unwrap();
            let expected = raw
                .as_array()
                .unwrap()
                .iter()
                .filter(|entry| entry["type"] == "function")
                .map(|entry| entry["name"].as_str().unwrap())
                .collect::<Vec<_>>();
            let functions = precompile.functions().unwrap();
            let actual = functions
                .iter()
                .map(|function| function.name.as_str())
                .collect::<Vec<_>>();
            assert_eq!(actual, expected, "{} ABI order", precompile.name);
            let mut sorted = expected.clone();
            sorted.sort_unstable();
            has_non_alphabetical_abi |= expected != sorted;
        }
        assert!(has_non_alphabetical_abi);
    }

    #[test]
    fn function_enumeration_keeps_interleaved_overloads_duplicates_and_first_lookup() {
        let precompile = Precompile {
            name: "ordered-fixture",
            index: 1,
            abi_file: "fixture.json",
            description: "Function-order fixture",
            deprecated: false,
            abi_json: r#"[
                {"type":"function","name":"zebra","inputs":[{"name":"n","type":"uint256"}],"outputs":[],"stateMutability":"nonpayable"},
                {"type":"event","name":"Changed","inputs":[],"anonymous":false},
                {"type":"function","name":"alpha","inputs":[],"outputs":[],"stateMutability":"view"},
                {"type":"function","name":"zebra","inputs":[{"name":"who","type":"address"}],"outputs":[],"stateMutability":"view"},
                {"type":"function","name":"zebra","inputs":[{"name":"n","type":"uint256"}],"outputs":[],"stateMutability":"nonpayable"}
            ]"#,
        };
        assert_eq!(
            precompile
                .functions()
                .unwrap()
                .iter()
                .map(|function| function.signature())
                .collect::<Vec<_>>(),
            [
                "zebra(uint256)",
                "alpha()",
                "zebra(address)",
                "zebra(uint256)"
            ]
        );
        assert_eq!(
            precompile.function("zebra").unwrap().signature(),
            "zebra(uint256)"
        );
        assert_eq!(
            precompile.function("zebra(address)").unwrap().signature(),
            "zebra(address)"
        );
        assert!(
            precompile
                .function("missing")
                .unwrap_err()
                .to_string()
                .contains("Available: alpha, zebra, zebra, zebra")
        );
    }

    #[test]
    fn catalog_roles_and_deprecations_match_pinned_dispatch_semantics() {
        assert_eq!(
            function_deprecation("metagraph", "getTrust"),
            Some("always returns 0 on chain; trust is no longer computed")
        );
        assert_eq!(
            caller_role("neuron", "setWeights"),
            Some("hotkey (must be the registered hotkey)")
        );
        assert_eq!(
            caller_role("staking-v2", "transferStakeFrom"),
            Some("approved spender")
        );
        assert_eq!(caller_role("balance", "freeBalance"), None);
        for name in [
            "approve",
            "increaseAllowance",
            "decreaseAllowance",
            "transferStakeFrom",
        ] {
            // pyt: tests/unit/test_evm.py::TestPrecompileEncoding::test_staking_v2_state_changers_are_nonpayable
            let function = get_precompile("staking-v2")
                .unwrap()
                .function(name)
                .unwrap();
            let value = serde_json::to_value(function).unwrap();
            assert_eq!(value["stateMutability"], "nonpayable");
        }
    }

    #[test]
    fn ethereum_transfer_vector_has_known_selector_and_exact_words() {
        // Standard ERC20 fixture: transfer(address,uint256) has selector a9059cbb.
        let function = Function::parse("transfer(address,uint256)").unwrap();
        let encoded = encode_call(
            &function,
            &[
                json!("0x1111111111111111111111111111111111111111"),
                json!(1000),
            ],
        )
        .unwrap();
        assert_eq!(
            encoded,
            concat!(
                "0xa9059cbb",
                "0000000000000000000000001111111111111111111111111111111111111111",
                "00000000000000000000000000000000000000000000000000000000000003e8"
            )
        );
        assert!(encode_call(&function, &[]).is_err());
        assert!(encode_call(&function, &[json!("bad-address"), json!(1)]).is_err());
    }

    #[test]
    fn ss58_bytes32_and_bounded_array_calls_encode_exact_arguments() {
        // pyt: tests/unit/test_evm.py::TestPrecompileEncoding::test_coerce_argument_accepts_ss58_for_bytes32
        // Pinned golden.json extrinsics[0] address/public_key_hex. The earlier
        // authored address had a different tail and an invalid checksum.
        let alice = "5GrwvaEF5zXb26Fz9rcQpDWS57CtERHpNehXCPcNoHGKutQY";
        let public = "0xd43593c715fdd31c61141abd04a99fd6822c8558854ccde39a5684e7a56da27d";
        let staking = get_precompile("staking-v2").unwrap();
        let from_ss58 = staking
            .encode_call(
                "addStake",
                &[json!(alice), json!(1_000_000_000u64), json!(1)],
            )
            .unwrap();
        let from_hex = staking
            .encode_call(
                "addStake",
                &[json!(public), json!(1_000_000_000u64), json!(1)],
            )
            .unwrap();
        assert_eq!(from_ss58, from_hex);
        assert!(from_hex[10..].starts_with(&public[2..]));
        assert!(
            coerce_argument(
                "bytes32",
                &json!("5GrwvaEF5zXb26Fz9rcQpDWS64D1AU2pEdPhBY6VZC6pQYgB")
            )
            .is_err()
        );
        // pyt: tests/unit/test_evm.py::TestPrecompileEncoding::test_balance_transfer_encode
        assert!(
            get_precompile("balance-transfer")
                .unwrap()
                .encode_call("transfer", &[json!(public)])
                .is_ok()
        );
        // pyt: tests/unit/test_evm.py::TestPrecompileEncoding::test_total_coldkey_stake_on_subnet_encode
        assert!(
            staking
                .encode_call("getTotalColdkeyStakeOnSubnet", &[json!(public), json!(1)])
                .is_ok()
        );
        // pyt: tests/unit/test_evm.py::TestPrecompileEncoding::test_new_bounded_array_calls_encode
        let claim = staking
            .encode_call("claimRoot", &[json!("[1, 2]")])
            .unwrap();
        let claim_csv = staking.encode_call("claimRoot", &[json!("1,2")]).unwrap();
        assert_eq!(claim, claim_csv);
        assert!(
            get_precompile("neuron")
                .unwrap()
                .encode_call(
                    "batchCommitWeights",
                    &[
                        json!("[1,2]"),
                        json!([
                            format!("0x{}", "11".repeat(32)),
                            format!("0x{}", "22".repeat(32))
                        ])
                    ]
                )
                .is_ok()
        );
    }

    #[test]
    fn native_amounts_are_u64_but_generic_contract_integers_keep_256_bits() {
        let precompile = get_precompile("staking-v2").unwrap();
        let public = format!("0x{}", "11".repeat(32));
        assert!(
            precompile
                .encode_call("addStake", &[json!(public), json!(u64::MAX), json!(1)])
                .is_ok()
        );
        assert!(
            precompile
                .encode_call(
                    "addStake",
                    &[json!(public), json!("18446744073709551616"), json!(1)]
                )
                .is_err()
        );
        let function = Function::parse("f(uint256)").unwrap();
        let max = "115792089237316195423570985008687907853269984665640564039457584007913129639935";
        assert!(
            encode_call(&function, &[json!(max)])
                .unwrap()
                .ends_with(&"ff".repeat(32))
        );
        assert!(encode_call(&function, &[json!(format!("{max}0"))]).is_err());
        let small = Function::parse("f(uint8,int8)").unwrap();
        assert!(encode_call(&small, &[json!(255), json!(-128)]).is_ok());
        assert!(encode_call(&small, &[json!(256), json!(0)]).is_err());
        assert!(encode_call(&small, &[json!(0), json!(-129)]).is_err());
        for value in ["1.5", "1e3", "1 ether"] {
            assert!(encode_call(&function, &[json!(value)]).is_err());
        }
        assert_eq!(
            encode_call(&function, &[json!("+1")]).unwrap(),
            encode_call(&function, &[json!(1)]).unwrap()
        );
    }

    #[test]
    // pyt: tests/unit/test_evm.py::TestPrecompileEncoding::test_integer_coercion_checks_bounds_and_nine_decimals_handles_negatives
    fn integer_text_keeps_python_separators_unicode_digits_and_abi_widths() {
        assert!(coerce_argument("uint64", &json!("0")).is_ok());
        assert!(coerce_argument("uint64", &json!("-1")).is_err());
        assert!(coerce_argument("int8", &json!("127")).is_ok());
        assert!(coerce_argument("int8", &json!("128")).is_err());
        let small = Function::parse("f(uint8,int8)").unwrap();
        let expected = encode_call(&small, &[json!(255), json!(-128)]).unwrap();
        for (unsigned, signed) in [
            ("2_5_5", "-1_2_8"),
            ("٢_٥٥", "-１２_８"),
            ("\u{1c} +２٥_５ \u{1f}", "\u{a0}-١٢٨\u{a0}"),
            ("0x_f_f", "-00128"),
            ("0X_FF", "-0x80"),
            ("0xff", "-0X_80"),
        ] {
            assert_eq!(
                encode_call(&small, &[json!(unsigned), json!(signed)]).unwrap(),
                expected
            );
        }
        assert_eq!(
            &expected[10..],
            format!("{:064x}{}80", 255, "ff".repeat(31))
        );
        for (text, value) in [("0x_١_f", 31u64), ("0x_१२", 18), ("-0_0", 0), ("-0X0", 0)] {
            assert_eq!(
                coerce_argument("uint8", &json!(text)).unwrap(),
                DynSolValue::Uint(U256::from(value), 8)
            );
        }
        let function = Function::parse("f(uint256)").unwrap();
        let max = U256::MAX.to_string();
        let separated = max
            .chars()
            .map(|digit| digit.to_string())
            .collect::<Vec<_>>()
            .join("_");
        assert!(
            encode_call(&function, &[json!(separated)])
                .unwrap()
                .ends_with(&"ff".repeat(32))
        );
        assert_eq!(
            encode_call(&function, &[json!(format!("{}1", "0_".repeat(1000)))]).unwrap(),
            encode_call(&function, &[json!(1)]).unwrap()
        );
        for count in [4_300, 4_301] {
            for decimal in [
                "0".repeat(count),
                format!(" +{} ", "٠_".repeat(count - 1) + "٠"),
            ] {
                assert_eq!(
                    coerce_argument("uint256", &json!(decimal)).is_ok(),
                    count == 4_300,
                    "decimal digit count {count}"
                );
            }
        }
        // Power-of-two bases are exempt from CPython's decimal limit.
        assert_eq!(
            coerce_argument("uint8", &json!(format!("0x{}1", "0_".repeat(4_301)))).unwrap(),
            DynSolValue::Uint(U256::from(1), 8)
        );
        assert!(encode_call(&function, &[json!("9".repeat(79))]).is_err());
        assert!(encode_call(&function, &[json!(format!("0x1{}", "0".repeat(64)))]).is_err());
        assert!(encode_call(&small, &[json!("٢٥٦"), json!(0)]).is_err());
        assert!(encode_call(&small, &[json!(0), json!("-１２９")]).is_err());
        assert!(coerce_argument("uint8", &json!("0X100")).is_err());
        assert!(coerce_argument("int8", &json!("0X80")).is_err());
        assert!(coerce_argument("int8", &json!("-0X81")).is_err());
        for text in [
            "_1", "1_", "1__0", "+_1", "0x_", "0x__1", "0x1_", "0x1__f", "0x+1", "0x-1", "+0x1",
            "-0x1", "+0X1", "-0X", "-+1", "0xＦ", "¹", "1.0", "1e3", "1 ether", "1 0", "1\u{1c}0",
        ] {
            assert!(
                coerce_argument("uint256", &json!(text)).is_err(),
                "accepted {text:?}"
            );
        }
        let precompile = get_precompile("staking-v2").unwrap();
        let key = format!("0x{}", "11".repeat(32));
        assert!(
            precompile
                .encode_call(
                    "addStake",
                    &[json!(key), json!("18_446_744_073_709_551_615"), json!(1)]
                )
                .is_ok()
        );
        assert!(
            precompile
                .encode_call(
                    "addStake",
                    &[json!(key), json!("18_446_744_073_709_551_616"), json!(1)]
                )
                .is_err()
        );
    }

    #[test]
    fn abi_hex_arguments_and_previews_accept_only_python_whole_byte_whitespace() {
        let function = Function::parse("f(bytes)").unwrap();
        let expected = encode_call(&function, &[json!("0xabcd")]).unwrap();
        let key_function: Function = serde_json::from_value(json!({
            "type":"function","name":"preview","stateMutability":"view",
            "inputs":[{"name":"hotkey","type":"bytes32"}],"outputs":[]
        }))
        .unwrap();
        let compact_key = format!("0x{}", "11".repeat(32));
        let expected_preview = describe_arguments(&key_function, &[json!(compact_key)]).unwrap();
        for prefix in ["0x", "0X"] {
            for whitespace in [" ", "\t", "\n", "\r", "\u{b}", "\u{c}"] {
                let raw = format!("{prefix}{whitespace}ab{whitespace}cd{whitespace}");
                assert_eq!(encode_call(&function, &[json!(raw)]).unwrap(), expected);
                let spaced_key = format!("{prefix}{}", ["11"; 32].join(whitespace));
                assert_eq!(
                    describe_arguments(&key_function, &[json!(spaced_key)]).unwrap(),
                    expected_preview
                );
                assert_eq!(
                    encode_call(&key_function, &[json!(spaced_key)]).unwrap(),
                    encode_call(&key_function, &[json!(compact_key)]).unwrap()
                );
            }
        }
        for raw in ["0xa b", "0xabc", "0x12\u{a0}34", "0Xabc", "0x１２"] {
            assert!(coerce_argument("bytes", &json!(raw)).is_err(), "{raw:?}");
        }
        let mut budget = Budget {
            items: 2,
            remaining_bytes: 4,
        };
        assert!(argument_bytes(&json!("0xab cd"), &DynSolType::Bytes, &mut budget).is_err());
    }

    #[test]
    fn abi_result_hex_preserves_fromhex_whitespace_and_rejects_split_nibbles() {
        let function: Function = serde_json::from_value(json!({
            "type":"function","name":"read","stateMutability":"view",
            "inputs":[],"outputs":[{"name":"n","type":"uint256"}]
        }))
        .unwrap();
        let mut pairs = vec!["00"; 31];
        pairs.push("07");
        for whitespace in [" ", "\t", "\n", "\r", "\u{b}", "\u{c}"] {
            let raw = format!("0x{whitespace}{}{whitespace}", pairs.join(whitespace));
            assert_eq!(decode_result(&function, &raw).unwrap(), vec![json!(7)]);
        }
        assert!(
            decode_result(&function, " \t\n\r\u{b}\u{c}")
                .unwrap()
                .is_empty()
        );
        for raw in [
            format!("0x0 0{}", "00".repeat(31)),
            format!("0x00\u{a0}{}", "00".repeat(31)),
            format!("\u{a0}{}", "00".repeat(32)),
            format!(" 0x{}", "00".repeat(32)),
            format!("0X{}", "00".repeat(32)),
        ] {
            assert!(decode_result(&function, &raw).is_err(), "accepted {raw:?}");
        }
    }

    #[test]
    fn dynamic_results_keep_bytes_tuples_and_full_width_integers() {
        let function: Function = serde_json::from_value(json!({"type":"function","name":"read","inputs":[],"outputs":[{"name":"n","type":"uint256"},{"name":"b","type":"bytes"}],"stateMutability":"view"})).unwrap();
        // Hand-derived ABI: max uint256; bytes tail at 64; two-byte payload 0xabcd.
        let max = "ff".repeat(32);
        let data = format!("0x{max}{:064x}{:064x}abcd{:0<60}", 64, 2, "");
        let result = decode_result(&function, &data).unwrap();
        assert_eq!(result[0].to_string(), U256::MAX.to_string());
        assert_eq!(result[1], json!("0xabcd"));
        assert_eq!(decode_result(&function, "0x").unwrap(), Vec::<Value>::new());
        assert!(decode_result(&function, "0x01").is_err());
        let signed: Function = serde_json::from_value(json!({"type":"function","name":"read","inputs":[],"outputs":[{"name":"n","type":"int256"}],"stateMutability":"view"})).unwrap();
        assert_eq!(
            decode_result(&signed, &format!("0x{}", "ff".repeat(32))).unwrap(),
            vec![json!(-1)]
        );
        let tuple: Function = serde_json::from_value(json!({"type":"function","name":"read","inputs":[],"outputs":[{"name":"v","type":"tuple[]","components":[{"name":"n","type":"uint256"},{"name":"ok","type":"bool"}]}],"stateMutability":"view"})).unwrap();
        let data = format!("0x{:064x}{:064x}{:064x}{:064x}", 32, 1, 7, 1);
        assert_eq!(
            decode_result(&tuple, &data).unwrap(),
            vec![json!([[7, true]])]
        );
    }

    #[test]
    fn decode_refuses_huge_arrays_and_offset_amplification_before_allocation() {
        let function: Function = serde_json::from_value(json!({"type":"function","name":"read","inputs":[],"outputs":[{"name":"v","type":"bytes[]"}],"stateMutability":"view"})).unwrap();
        let enormous = format!("0x{:064x}{}", 32, "ff".repeat(32));
        assert!(decode_result(&function, &enormous).is_err());
        let invalid_head = format!("0x{:064x}{:064x}{:064x}", 32, 1, 0);
        assert!(decode_result(&function, &invalid_head).is_err());
        let giant_type = Function::parse("f(uint256[999999999999999999])").unwrap();
        assert!(encode_call(&giant_type, &[json!([])]).is_err());
        let mut budget = Budget {
            items: 10,
            remaining_bytes: 60,
        };
        // Both array offsets point to the same four-byte body. Two decoded
        // copies require 72 budget bytes even though only one tail is stored.
        let data = hex::decode(format!(
            "{:064x}{:064x}{:064x}{:064x}{:064x}abcd0000{:0<56}",
            32, 2, 64, 64, 4, ""
        ))
        .unwrap();
        assert!(
            scan_sequence(
                &[DynSolType::Array(Box::new(DynSolType::Bytes))],
                &data,
                0,
                &mut budget,
                0
            )
            .is_err()
        );
        for raw in [json!("1,2"), json!("[1,2]"), json!([1, 2])] {
            assert_eq!(argument_parts_with_limit(&raw, 2).unwrap().len(), 2);
        }
        for raw in [json!("1,2,3"), json!("[1,2,3]"), json!([1, 2, 3])] {
            assert!(
                argument_parts_with_limit(&raw, 2)
                    .unwrap_err()
                    .to_string()
                    .contains("ABI array exceeds item limit")
            );
        }
        // The third JSON element is malformed. The limit must refuse before
        // trying to deserialize it, rather than constructing an extra value.
        let malformed_third = json!("[1,2,{\"bad\":]");
        assert!(
            argument_parts_with_limit(&malformed_third, 2)
                .unwrap_err()
                .to_string()
                .contains("ABI array exceeds item limit")
        );
        assert!(argument_parts_with_limit(&json!("[1,2] trailing"), 2).is_err());
    }

    #[test]
    fn decode_refuses_noncanonical_scalar_words_padding_and_invalid_utf8() {
        let function = |ty: &str| -> Function {
            serde_json::from_value(json!({"type":"function","name":"read","inputs":[],"outputs":[{"name":"v","type":ty}],"stateMutability":"view"})).unwrap()
        };
        for (ty, word) in [
            ("uint8", format!("{:064x}", 256)),
            ("int8", format!("{:064x}", 255)),
            ("bool", format!("{:064x}", 2)),
            ("address", format!("01{}", "00".repeat(31))),
            ("bytes1", format!("aa{:0<60}ff", "")),
            ("function", format!("{}01", "00".repeat(31))),
        ] {
            assert!(
                decode_result(&function(ty), &format!("0x{word}")).is_err(),
                "{ty}"
            );
        }
        let invalid_utf8 = format!("0x{:064x}{:064x}ff{:0<62}", 32, 1, "");
        assert!(decode_result(&function("string"), &invalid_utf8).is_err());
        let bad_padding = format!("0x{:064x}{:064x}aaff{:0<60}", 32, 1, "");
        assert!(decode_result(&function("bytes"), &bad_padding).is_err());
        let nested = format!("0x{:064x}{:064x}{:064x}", 32, 1, 256);
        assert!(decode_result(&function("uint8[]"), &nested).is_err());
    }

    #[test]
    fn valid_shared_offsets_gaps_and_trailing_data_match_python_decoding() {
        let function = |ty: &str| -> Function {
            serde_json::from_value(json!({"type":"function","name":"read","inputs":[],"outputs":[{"name":"v","type":ty}],"stateMutability":"view"})).unwrap()
        };
        let shared = format!(
            "0x{:064x}{:064x}{:064x}{:064x}{:064x}abcd0000{:0<56}",
            32, 2, 64, 64, 4, ""
        );
        assert_eq!(
            decode_result(&function("bytes[]"), &shared).unwrap(),
            vec![json!(["0xabcd0000", "0xabcd0000"])]
        );
        let gap = format!("0x{:064x}{:064x}{:064x}abcd{:0<60}", 64, 0, 2, "");
        assert_eq!(
            decode_result(&function("bytes"), &gap).unwrap(),
            vec![json!("0xabcd")]
        );
        assert_eq!(
            decode_result(&function("uint256"), &format!("0x{:064x}ff", 7)).unwrap(),
            vec![json!(7)]
        );
    }

    #[test]
    fn previews_follow_python_zip_repr_and_preserve_raw_strings() {
        let function: Function = serde_json::from_value(serde_json::json!({
            "type":"function", "name":"preview", "stateMutability":"view",
            "inputs":[
                {"name":"enabled","type":"bool"},
                {"name":"values","type":"uint8[]"},
                {"name":"note","type":"string"}
            ], "outputs":[]
        }))
        .unwrap();
        assert!(describe_arguments(&function, &[]).unwrap().is_empty());
        assert_eq!(
            describe_arguments(&function, &[json!(true)]).unwrap(),
            BTreeMap::from([("enabled".to_owned(), "True".to_owned())])
        );
        let arguments = [
            json!(false),
            json!([1, 2]),
            json!("  unchanged  "),
            json!({"ignored":true}),
        ];
        let described = describe_arguments(&function, &arguments).unwrap();
        assert_eq!(described["enabled"], "False");
        assert_eq!(described["values"], "[1, 2]");
        assert_eq!(described["note"], "  unchanged  ");
        assert_eq!(described.len(), 3);
        assert!(encode_call(&function, &arguments).is_err());
        assert!(encode_call(&function, &[json!(true)]).is_err());
    }

    #[test]
    fn coerced_strings_use_python_text_and_whitespace_with_bounded_containers() {
        for (raw, expected) in [
            (json!(true), "True"),
            (Value::Null, "None"),
            (json!([true, null, "x"]), "[True, None, 'x']"),
            (
                json!({"flag":true,"items":[null,"x"]}),
                "{'flag': True, 'items': [None, 'x']}",
            ),
            (json!("\u{1c}  spaced  \u{1f}"), "spaced"),
            (json!(1e20), "1e+20"),
        ] {
            assert_eq!(
                coerce_argument("string", &raw).unwrap(),
                DynSolValue::String(expected.into())
            );
        }
        assert_eq!(
            coerce_argument("bool", &json!("\u{1c}YES\u{1f}")).unwrap(),
            DynSolValue::Bool(true)
        );
        for (raw, expected) in [
            (json!(7), "7"),
            (json!(true), "True"),
            (Value::Null, "None"),
            (json!({"flag":true}), "{'flag': True}"),
            (json!(1e20), "1e+20"),
        ] {
            assert_eq!(
                coerce_argument("string[]", &raw).unwrap(),
                DynSolValue::Array(vec![DynSolValue::String(expected.into())])
            );
        }
        for (raw, expected) in [
            (json!(true), true),
            (json!(false), false),
            (json!("N"), false),
            (json!("y"), true),
        ] {
            assert_eq!(
                coerce_argument("bool[]", &raw).unwrap(),
                DynSolValue::Array(vec![DynSolValue::Bool(expected)])
            );
        }
        for raw in [
            Value::Null,
            json!("maybe"),
            json!([false, "typo"]),
            json!(2),
        ] {
            assert!(coerce_argument("bool[]", &raw).is_err());
        }
        let function = Function::parse("f(uint8[])").unwrap();
        let encoded = encode_call(&function, &[json!(7)]).unwrap();
        // Dynamic-array offset 32, length 1, value 7, each a full ABI word.
        assert_eq!(&encoded[10..], format!("{:064x}{:064x}{:064x}", 32, 1, 7));
        assert!(coerce_argument("uint8[]", &json!(256)).is_err());
        assert!(coerce_argument("uint8[]", &json!(1.5)).is_err());
        let tuple = DynSolValue::Tuple(vec![DynSolValue::Uint(U256::from(7u8), 8)]);
        for raw in [json!([7]), json!("7")] {
            assert_eq!(coerce_argument("(uint8)", &raw).unwrap(), tuple);
        }
        for raw in [json!(7), json!(true), Value::Null, json!({"flag":true})] {
            assert!(coerce_argument("(uint8)", &raw).is_err());
        }
        let mut deep = json!("x");
        for _ in 0..=MAX_ABI_DEPTH {
            deep = json!([deep]);
        }
        assert!(coerce_argument("string", &deep).is_err());
        assert!(coerce_argument("string[]", &json!({"deep":deep})).is_err());
    }

    #[test]
    // pyt: tests/unit/test_evm.py::TestPrecompileEncoding::test_gamma_precompile_is_registered_at_its_index
    // pyt: tests/unit/test_evm.py::TestPrecompileEncoding::test_gamma_params_name_gamma_abi_inputs
    fn gamma_registration_and_amount_hints_use_the_bundled_abi() {
        let gamma = get_precompile("gamma").unwrap();
        assert_eq!(
            gamma.address(),
            "0x0000000000000000000000000000000000000814"
        );
        assert!(gamma.functions().unwrap().iter().all(|function| {
            function.state_mutability != alloy_json_abi::StateMutability::Payable
        }));
        for (name, expected) in [
            ("mintGamma", &["minAmountOut", "dailySpendCap"][..]),
            ("mintGammaWithStake", &["minAmountOut", "dailySpendCap"]),
            ("moveGamma", &["amount"]),
            ("setGammaDepositDailySpendCap", &["dailySpendCap"]),
            ("spendGamma", &["amount"]),
            ("depositGamma", &["amount", "dailySpendCap"]),
            ("withdrawGamma", &["amount"]),
            ("transferGamma", &["amount"]),
        ] {
            let function = gamma.function(name).unwrap();
            let rendered_in_gamma: Vec<_> = function
                .inputs
                .iter()
                .filter(|param| gamma_argument(name, &param.name))
                .map(|param| param.name.as_str())
                .collect();
            assert_eq!(rendered_in_gamma, expected, "{name}");
        }
    }

    #[test]
    fn gamma_service_encodes_utf8_and_returns_arbitrary_bytes() {
        let gamma = get_precompile("gamma").unwrap();
        let hotkey = "ab".repeat(32);
        let url = "https://example.org/τ";
        let call = gamma
            .encode_call(
                "setService",
                &[json!(7), json!(format!("0x{hotkey}")), json!(url)],
            )
            .unwrap();
        let selector = alloy_primitives::keccak256("setService(uint16,bytes32,string)");
        // The dynamic tail starts after three words. Its length counts UTF-8 bytes.
        assert_eq!(
            call,
            format!(
                "0x{}{:064x}{hotkey}{:064x}{:064x}{:0<64}",
                hex::encode(&selector[..4]),
                7,
                96,
                url.len(),
                hex::encode(url)
            )
        );

        let get = gamma.function("getService(uint16,bytes32)").unwrap();
        let mut reply = [0u8; 128];
        reply[31] = 1;
        reply[63] = 64;
        reply[95] = 2;
        reply[96..98].copy_from_slice(&[0xff, 0x00]);
        assert_eq!(
            decode_result_bytes(&get, &reply).unwrap(),
            vec![json!(true), json!("0xff00")]
        );
        reply[95] = 33;
        assert!(decode_result_bytes(&get, &reply).is_err());
    }

    #[test]
    // pyt: tests/unit/test_evm.py::TestPrecompileEncoding::test_bool_arguments_refuse_unknown_spellings
    fn gamma_cap_encodes_only_recognized_boolean_text() {
        let function = get_precompile("gamma")
            .unwrap()
            .function("setGammaDepositDailySpendCap")
            .unwrap();
        let key = format!("0x{}", "11".repeat(32));
        for (text, flag) in [("false", false), ("true", true)] {
            assert_eq!(
                encode_call(&function, &[json!(key), json!(1), json!(text), json!(0)]).unwrap(),
                encode_call(&function, &[json!(key), json!(1), json!(flag), json!(0)]).unwrap()
            );
        }
        assert!(encode_call(&function, &[json!(key), json!(1), json!("ture"), json!(0)]).is_err());
    }

    #[test]
    // pyt: tests/unit/test_evm.py::TestPrecompileEncoding::test_gamma_previews_show_gamma_amounts_in_gamma_and_tao_in_tao
    fn gamma_amount_preview_preserves_exact_units_and_function_scope() {
        let mint = get_precompile("gamma")
            .unwrap()
            .function("mintGamma")
            .unwrap();
        let key = format!("0x{}", "11".repeat(32));
        let preview = describe_arguments(
            &mint,
            &[
                json!(key),
                json!(1),
                json!(1),
                json!(u64::MAX),
                json!(true),
                json!(2),
            ],
        )
        .unwrap();
        assert_eq!(preview["amount"], "1 rao (= 0.000000001 TAO/alpha)");
        assert_eq!(
            preview["minAmountOut"],
            "18,446,744,073,709,551,615 (= 18,446,744,073.709551615 gamma)"
        );
        assert_eq!(preview["dailySpendCap"], "2 (= 0.000000002 gamma)");

        let native_withdraw = get_precompile("gamma")
            .unwrap()
            .function("withdrawGamma")
            .unwrap();
        let preview =
            describe_arguments(&native_withdraw, &[json!(key), json!(1), json!(u64::MAX)]).unwrap();
        assert_eq!(
            preview["amount"],
            "18,446,744,073,709,551,615 (= 18,446,744,073.709551615 gamma)"
        );

        let withdraw = Function::parse("withdrawGamma(uint256 amount)").unwrap();
        let preview = describe_arguments(&withdraw, &[json!("18446744073709551616")]).unwrap();
        assert_eq!(
            preview["amount"],
            "18,446,744,073,709,551,616 (= 18,446,744,073.709551616 gamma)"
        );
    }

    #[test]
    // pyt: tests/unit/test_evm.py::TestPrecompileEncoding::test_coerce_argument_rejects_bare_and_wrong_length_bytes
    fn byte_arguments_require_exact_prefixed_bytes() {
        let bare = "11".repeat(20);
        for raw in [
            bare.clone(),
            format!("0x{bare}"),
            format!("0x{}", "11".repeat(31)),
            format!("0x{}", "11".repeat(33)),
            "0xzz".into(),
        ] {
            assert!(coerce_argument("bytes32", &json!(raw)).is_err());
        }
        for (ty, raw) in [("bytes20", "0x1234"), ("bytes", &bare)] {
            assert!(
                coerce_argument(ty, &json!(raw))
                    .unwrap_err()
                    .to_string()
                    .contains(ty)
            );
        }
        assert_eq!(
            coerce_argument("bytes32", &json!(format!("0x{}", "ab".repeat(32)))).unwrap(),
            DynSolValue::FixedBytes(B256::from([0xab; 32]), 32)
        );
        let mut padded = [0; 32];
        padded[..20].fill(0x11);
        assert_eq!(
            coerce_argument("bytes20", &json!(format!("0x{bare}"))).unwrap(),
            DynSolValue::FixedBytes(B256::from(padded), 20)
        );
        assert_eq!(
            coerce_argument("bytes", &json!("0xdeadbeef")).unwrap(),
            DynSolValue::Bytes(vec![0xde, 0xad, 0xbe, 0xef])
        );
    }

    #[test]
    fn abi_bytes_require_a_prefix_except_for_ss58_bytes32_and_check_fixed_widths() {
        let function: Function = serde_json::from_value(json!({
            "type":"function", "name":"preview", "stateMutability":"view",
            "inputs":[{"name":"hotkey","type":"bytes32"}], "outputs":[]
        }))
        .unwrap();
        for raw in [
            "0x",
            "0x01",
            " 0x01 ",
            "0102030405060708091011121314151617181920",
        ] {
            assert!(describe_arguments(&function, &[json!(raw)]).is_err());
            assert!(encode_call(&function, &[json!(raw)]).is_err());
        }
        assert!(coerce_argument("bytes32", &json!(format!("0x{}", "01".repeat(33)))).is_err());
        assert!(coerce_argument("bytes20", &json!("01".repeat(20))).is_err());
        assert!(coerce_argument("bytes", &json!("01".repeat(20))).is_err());
        assert!(coerce_argument("bytes2[]", &json!(["0xff"])).is_err());
        assert!(coerce_argument("bytes2[]", &json!(["0Xff00"])).is_ok());
        assert!(coerce_argument("bytes", &json!("0X")).is_ok());
        let ss58 = addresses::pubkey_to_ss58(&[1; 32]).unwrap();
        assert!(coerce_argument("bytes", &json!(ss58)).is_err());
        assert!(coerce_argument("bytes20", &json!(ss58)).is_err());
        let full = format!("0x{}", "01".repeat(32));
        let described = describe_arguments(&function, &[json!(full)]).unwrap();
        assert_eq!(
            describe_arguments(&function, &[json!(ss58)]).unwrap(),
            described
        );
        assert_eq!(
            encode_call(&function, &[json!(ss58)]).unwrap(),
            encode_call(&function, &[json!(full)]).unwrap()
        );
        assert!(described["hotkey"].starts_with(&full));
        assert!(described["hotkey"].contains(" (ss58 "));
    }

    #[test]
    fn previews_use_exact_native_amounts_and_ss58() {
        let function = get_precompile("staking-v2")
            .unwrap()
            .function("addStake")
            .unwrap();
        let described = describe_arguments(
            &function,
            &[
                json!(format!("0x{}", "11".repeat(32))),
                json!(u64::MAX),
                json!(1),
            ],
        )
        .unwrap();
        assert!(described["hotkey"].contains(" (ss58 5"));
        assert_eq!(
            described["amount"],
            "18,446,744,073,709,551,615 rao (= 18,446,744,073.709552765 TAO/alpha)"
        );
    }
}
