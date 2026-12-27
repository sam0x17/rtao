//! Check the v602 encoder through the portable SDK boundary.
use rtao_core::{codec::Value, extrinsic::era_birth, runtime::Runtime};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn runtime() -> Result<Runtime> {
    let data = std::fs::read("../../vendor/metadata/finney/602.v15.scale")?;
    Ok(Runtime::parse(&data, 602, 3, 42)?)
}

fn eras() -> impl Iterator<Item = (u64, u64)> {
    let periods = [
        0,
        1,
        3,
        4,
        5,
        8,
        63,
        64,
        65,
        4095,
        4096,
        4097,
        8192,
        8193,
        32768,
        65535,
        65536,
        65537,
        1 << 63,
        (1 << 63) + 1,
        u64::MAX,
    ];
    periods.into_iter().flat_map(|p| {
        [
            0,
            1,
            15,
            16,
            17,
            4095,
            4096,
            65535,
            65536,
            9815714,
            u64::MAX,
        ]
        .into_iter()
        .map(move |height| (p, height))
    })
}

#[test]
fn era_anchor_uses_the_representable_phase_even_above_two_to_the_63() {
    for (period, height) in eras() {
        let width = (2..=16)
            .map(|n| 1u64 << n)
            .find(|n| *n >= period)
            .unwrap_or(65536);
        let quantum = (width / 4096).max(1);
        assert_eq!(
            era_birth(period, height),
            height - height % quantum,
            "{period} at {height}"
        );
    }
}

#[test]
fn mortal_era_bytes_match_current_and_explicit_phase() -> Result<()> {
    let rt = runtime()?;
    for (period, height) in eras() {
        let exp = (2..=16).find(|n| (1u64 << n) >= period).unwrap_or(16);
        let width = 1u64 << exp;
        let phase = (height % width) / (width / 4096).max(1);
        let expected = u16::try_from((phase << 4) | (exp - 1))?.to_le_bytes();
        for (key, value) in [("current", height), ("phase", height % width)] {
            let mut encoded = vec![];
            let era = Value::record(vec![
                ("period".into(), Value::Uint(period.into())),
                (key.into(), Value::Uint(value.into())),
            ]);
            rt.encode_era_value(&era, &mut encoded)?;
            assert_eq!(encoded, expected, "{period} at {height}, {key}");
        }
    }
    Ok(())
}

#[test]
fn a_misspelled_extra_parameter_must_not_disappear() -> Result<()> {
    let rt = runtime()?;
    let item = ("remark".into(), Value::Bytes(vec![4]));
    let params = Value::record(vec![item.clone()]);
    let raw = rt.compose_call("System", "remark", &params)?;
    assert_eq!(raw[2..], [4, 4]);
    let extra = Value::record(vec![item, ("remrak".into(), Value::Bytes(vec![5]))]);
    let err = rt
        .compose_call("System", "remark", &extra)
        .err()
        .ok_or("unexpected field accepted")?;
    assert!(err.to_string().contains("unknown call param"));
    Ok(())
}

#[test]
fn a_misspelled_struct_field_must_not_disappear() -> Result<()> {
    let rt = runtime()?;
    let id = rt
        .types
        .types
        .iter()
        .find(|t| t.ty.path.segments == ["sp_weights", "weight_v2", "Weight"])
        .ok_or("weight")?
        .id;
    let mut fields = vec![
        ("ref_time".into(), Value::Uint(1)),
        ("proof_size".into(), Value::Uint(2)),
    ];
    let mut encoded = vec![];
    rt.encode_id(id, &Value::record(fields.clone()), &mut encoded)?;
    assert_eq!(encoded, [4, 8]);
    fields.push(("proofSize".into(), Value::Uint(3)));
    let err = rt
        .encode_id(id, &Value::record(fields), &mut vec![])
        .err()
        .ok_or("unexpected field accepted")?;
    assert!(err.to_string().contains("unknown struct field"));
    Ok(())
}

#[test]
fn nested_call_bytes_follow_the_runtime_call_metadata() -> Result<()> {
    let mut rt = runtime()?;
    let call = rt.compose_call(
        "System",
        "remark",
        &Value::List(vec![Value::Bytes(vec![7])]),
    )?;
    let id = rt.extrinsic.call_type.take().ok_or("V15 outer call")?;
    assert_eq!(
        rt.resolve(id)?.path.segments.last().map(String::as_str),
        Some("RuntimeCall")
    );
    let mut out = vec![];
    rt.encode_id(id, &Value::Bytes(call.clone()), &mut out)?;
    assert_eq!(call, out);
    Ok(())
}

#[test]
fn authority_bytes_require_a_canonical_variant_and_length() -> Result<()> {
    let rt = runtime()?;
    let id = rt
        .types
        .types
        .iter()
        .find(|t| t.ty.path.segments == ["subtensor_pq_consensus", "PqAuthorityId"])
        .ok_or("authority")?
        .id;
    let encode = |bytes: Vec<u8>| -> Result<Vec<u8>> {
        let mut out = vec![];
        rt.encode_id(id, &Value::Bytes(bytes), &mut out)?;
        Ok(out)
    };
    let legacy = [vec![0], vec![7; 32]].concat();
    assert_eq!(encode(vec![7; 32])?, legacy);
    assert_eq!(encode(legacy.clone())?, legacy);
    for (scheme, n) in [(1, 32usize), (2, 1312), (3, 1952), (4, 2592)] {
        let mut bytes = vec![1, scheme];
        if n < 64 {
            bytes.push(u8::try_from(n << 2)?);
        } else {
            bytes.extend_from_slice(&u16::try_from((n << 2) | 1)?.to_le_bytes());
        }
        bytes.extend(vec![7; n]);
        assert_eq!(encode(bytes.clone())?, bytes);
        assert!(encode(bytes[..bytes.len() - 1].to_vec()).is_err());
        bytes.push(0);
        assert!(encode(bytes).is_err());
    }
    for malformed in [
        vec![],
        vec![1],
        vec![1, 0],
        vec![1, 5],
        vec![2; 33],
        vec![0; 34],
        vec![1, 1, 0],
        vec![1, 2, 1],
    ] {
        assert!(encode(malformed).is_err());
    }
    Ok(())
}
