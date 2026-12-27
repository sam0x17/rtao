//! Exercise literal hex-prefixed byte sequences through real Finney metadata.

use rtao_core::{codec::Value, runtime::TypeSpec};
use rtao_runtime::{CallBytes, RuntimeHandle};

#[test]
fn literal_hex_text_roundtrips_in_vectors_tuples_and_remarks()
-> Result<(), Box<dyn std::error::Error>> {
    let runtime = RuntimeHandle::parse(
        &std::fs::read("../../vendor/metadata/finney/602.v15.scale")?,
        602,
        3,
        42,
    )?;
    let rt = runtime.core();
    let spec = rt.type_spec("Vec<u8>")?;
    let mut controls = vec![
        vec![],
        b"hello".to_vec(),
        b"0X41".to_vec(),
        b"test0x".to_vec(),
        "0χ41".as_bytes().to_vec(),
    ];
    let mut affected = vec![
        b"0x".to_vec(),
        b"0x0x42".to_vec(),
        b"0xzz".to_vec(),
        b"0xf".to_vec(),
        "0xΩ".as_bytes().to_vec(),
    ];
    for n in 0..=255u8 {
        controls.push(vec![n]);
        controls.push(vec![48, 120, 255, n]);
        affected.push(format!("0x{n:02x}").into_bytes());
    }
    let mut vectors = 0;
    let mut calls = 0;
    for (ambiguous, raw) in controls
        .iter()
        .map(|v| (false, v))
        .chain(affected.iter().map(|v| (true, v)))
    {
        let bytes = rt.encode_spec(&spec, &Value::Bytes(raw.clone()))?;
        let decoded = rt.decode_spec(&spec, &bytes, true)?;
        let expected = match std::str::from_utf8(raw) {
            Ok(text) if !ambiguous => Value::str(text),
            _ => Value::hex(raw),
        };
        assert_eq!(decoded, expected);
        assert_eq!(rt.encode_spec(&spec, &expected)?, bytes);
        vectors += 1;
        let tuple = TypeSpec::Tuple(vec![spec.clone(), spec.clone()]);
        let pair = [bytes.as_slice(), bytes.as_slice()].concat();
        assert_eq!(
            rt.decode_spec(&tuple, &pair, true)?,
            Value::Tuple(vec![decoded.clone(), decoded.clone()])
        );
        assert_eq!(
            rt.encode_spec(
                &tuple,
                &Value::Tuple(vec![expected.clone(), expected.clone()])
            )?,
            pair
        );
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(rt.decode_spec(&spec, &trailing, true).is_err());
        assert!(
            rt.decode_spec(&spec, &bytes[..bytes.len() - 1], true)
                .is_err()
        );
        if ambiguous || raw.len() <= 1 {
            let params = Value::record(vec![("remark".into(), Value::Bytes(raw.clone()))]);
            let data = rt.compose_call("System", "remark", &params)?;
            assert_eq!(&data[2..], bytes);
            let shape = rt.decode_spec(&TypeSpec::Call, &data, true)?;
            let inspection = rtao_core::codec::value::to_corpus_json(&shape);
            assert_eq!(
                inspection["call_args"][0]["value"],
                rtao_core::codec::value::to_corpus_json(&decoded)
            );
            let imported = CallBytes::decode(&data, &runtime)?;
            assert_eq!(imported.as_bytes(), data);
            let mut extra = data.clone();
            extra.push(0);
            assert!(CallBytes::decode(&extra, &runtime).is_err());
            calls += 1;
        }
    }
    assert_eq!(vectors, 778);
    assert_eq!(calls, 518);
    Ok(())
}

#[test]
fn type_normalization_preserves_non_ascii_byte_offsets() {
    use rtao_core::codec::decode::convert_type_string;

    assert_eq!(convert_type_string("İVecDeque<u32>"), "İVec<u32>");
    assert_eq!(convert_type_string("İ<t as Config>::Field"), "İField");
    assert_eq!(convert_type_string("Box<VecDeque<u8>>"), "Bytes");
    assert_eq!(convert_type_string("İ<İ>"), "İ<İ>");
}
