//! Runtime capability conformance gate (`VER08b`) for `save2d-slot-codec`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Pre-allocates compact 4-slot `SaveBank`s and fixed wire/payload buffers (`< 8 KiB`,
//! strictly `< 1 MiB`) during Phase A setup prior to arming `Rings::ALL` seccomp +
//! Landlock sandboxing so glibc never issues `mremap` or dynamic allocations during
//! the sandboxed Phase B exercise.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use save2d_slot_codec::{
    decode_slot, validate_label_len, validate_payload_capacity, validate_schema_version,
    validate_slot_capacity, validate_slot_id, FixedLabel, SaveBank, SaveError, SchemaRange,
    MAX_LABEL_LEN, MAX_SLOTS, MAX_SLOT_PAYLOAD,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    // Pre-allocate compact 4-slot banks and wire buffers (< 8 KiB) during Phase A.
    let mut src = SaveBank::new(4, 256).expect("src");
    let mut dst = SaveBank::new(4, 256).expect("dst");
    let mut slot_wire = vec![0_u8; 512];
    let mut bank_wire = vec![0_u8; 2048];
    let mut out_payload = vec![0_u8; 256];
    let label = FixedLabel::from_ascii_str("Gate Slot").expect("label");

    Box::new(move || {
        let mut checks = Vec::with_capacity(4);

        let validators_ok = validate_slot_capacity(1).is_ok()
            && validate_slot_capacity(MAX_SLOTS).is_ok()
            && validate_slot_capacity(0) == Err(SaveError::InvalidSlotCapacity)
            && validate_payload_capacity(MAX_SLOT_PAYLOAD).is_ok()
            && validate_payload_capacity(0) == Err(SaveError::InvalidPayloadCapacity)
            && validate_slot_id(0, 4).is_ok()
            && validate_slot_id(4, 4) == Err(SaveError::InvalidSlotId)
            && validate_label_len(MAX_LABEL_LEN).is_ok()
            && validate_label_len(MAX_LABEL_LEN + 1) == Err(SaveError::InvalidLabel)
            && validate_schema_version(1, 1, 2).is_ok()
            && validate_schema_version(3, 1, 2) == Err(SaveError::UnsupportedSchemaVersion);
        checks.push(check("warrant contract validators", validators_ok));

        src.clear();
        let w_ok = src.write_slot(0, 1, 100, 1, &label, b"save-bytes").is_ok();
        let es_len = src.encode_slot(0, &mut slot_wire).unwrap_or(0);
        let range = SchemaRange::exact(1).expect("range");
        let ds_ok = es_len > 0
            && decode_slot(&slot_wire[..es_len], range, &mut out_payload)
                .map(|m| m.payload_len == 10)
                .unwrap_or(false);
        checks.push(check("GSS1 slot encode/decode zero-alloc", w_ok && ds_ok));

        let eb_len = src.encode_bank(&mut bank_wire).unwrap_or(0);
        let db_ok = eb_len > 0
            && dst.decode_bank(&bank_wire[..eb_len], range).is_ok()
            && dst.bank_digest() == src.bank_digest();
        checks.push(check("GSB1 bank encode/decode + digest zero-alloc", db_ok));

        let mut corrupted = [0_u8; 512];
        let hostile_ok = if es_len <= corrupted.len() && es_len > 0 {
            corrupted[..es_len].copy_from_slice(&slot_wire[..es_len]);
            corrupted[0] ^= 0x01;
            decode_slot(&corrupted[..es_len], range, &mut out_payload).is_err()
                && FixedLabel::new(&[0x0A]).is_err()
        } else {
            false
        };
        checks.push(check("hostile wire & label bounds enforced", hostile_ok));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/save2d-slot-codec",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
