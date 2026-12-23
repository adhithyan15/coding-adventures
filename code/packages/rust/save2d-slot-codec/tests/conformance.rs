//! Conformance, GSS1/GSB1 wire round-trip, schema migration, and atomic
//! destination preservation tests for `save2d-slot-codec` (`ITEM-43`).

#![forbid(unsafe_code)]

use coding_adventures_sha256::sha256;
use save2d_slot_codec::{
    decode_slot, decode_slot_with_migration, encode_slot_record, validate_label_len,
    validate_payload_capacity, validate_schema_version, validate_slot_capacity, validate_slot_id,
    FixedLabel, MigrationFn, PureCapabilities, SaveBank, SaveError, SchemaRange, SlotMeta,
    MAX_LABEL_LEN, MAX_SLOTS, MAX_SLOT_PAYLOAD,
};

#[test]
fn warrant_scalar_validators_match_domain_boundaries() {
    assert_eq!(validate_slot_capacity(1), Ok(true));
    assert_eq!(validate_slot_capacity(MAX_SLOTS), Ok(true));
    assert_eq!(
        validate_slot_capacity(0),
        Err(SaveError::InvalidSlotCapacity)
    );
    assert_eq!(
        validate_slot_capacity(MAX_SLOTS + 1),
        Err(SaveError::InvalidSlotCapacity)
    );

    assert_eq!(validate_payload_capacity(1), Ok(true));
    assert_eq!(validate_payload_capacity(MAX_SLOT_PAYLOAD), Ok(true));
    assert_eq!(
        validate_payload_capacity(0),
        Err(SaveError::InvalidPayloadCapacity)
    );
    assert_eq!(
        validate_payload_capacity(MAX_SLOT_PAYLOAD + 1),
        Err(SaveError::InvalidPayloadCapacity)
    );

    assert_eq!(validate_slot_id(0, 1), Ok(true));
    assert_eq!(validate_slot_id(15, 16), Ok(true));
    assert_eq!(validate_slot_id(4, 4), Err(SaveError::InvalidSlotId));
    assert_eq!(validate_slot_id(0, 0), Err(SaveError::InvalidSlotId));
    assert_eq!(validate_slot_id(0, 17), Err(SaveError::InvalidSlotId));

    assert_eq!(validate_label_len(0), Ok(true));
    assert_eq!(validate_label_len(MAX_LABEL_LEN), Ok(true));
    assert_eq!(
        validate_label_len(MAX_LABEL_LEN + 1),
        Err(SaveError::InvalidLabel)
    );

    assert_eq!(validate_schema_version(1, 1, 1), Ok(true));
    assert_eq!(validate_schema_version(2, 1, 3), Ok(true));
    assert_eq!(
        validate_schema_version(0, 1, 3),
        Err(SaveError::UnsupportedSchemaVersion)
    );
    assert_eq!(
        validate_schema_version(4, 1, 3),
        Err(SaveError::UnsupportedSchemaVersion)
    );
    assert_eq!(
        validate_schema_version(1, 0, 3),
        Err(SaveError::UnsupportedSchemaVersion)
    );
}

#[test]
fn pure_capabilities_witness_is_constructible() {
    let witness = PureCapabilities;
    assert_eq!(witness, PureCapabilities);
}

#[test]
fn fixed_label_accepts_printable_ascii_and_rejects_control_or_non_ascii() {
    let empty = FixedLabel::empty();
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert_eq!(empty.as_str(), "");

    let full = FixedLabel::new(&[b'A'; MAX_LABEL_LEN]).expect("32-byte ASCII");
    assert_eq!(full.len(), MAX_LABEL_LEN);

    let boundary = FixedLabel::new(&[0x20, 0x7E]).expect("space and tilde");
    assert_eq!(boundary.as_bytes(), &[0x20, 0x7E]);

    assert_eq!(
        FixedLabel::new(&[b'A'; MAX_LABEL_LEN + 1]),
        Err(SaveError::InvalidLabel)
    );
    assert_eq!(FixedLabel::new(&[0x1F]), Err(SaveError::InvalidLabel));
    assert_eq!(FixedLabel::new(&[0x7F]), Err(SaveError::InvalidLabel));
    assert_eq!(FixedLabel::new(&[0x80]), Err(SaveError::InvalidLabel));
    assert_eq!(
        FixedLabel::from_ascii_str("line1\nline2"),
        Err(SaveError::InvalidLabel)
    );
}

#[test]
fn save_bank_crud_copy_delete_and_digest_determinism() {
    let mut bank = SaveBank::new(4, 256).expect("bank");
    assert_eq!(bank.slot_capacity(), 4);
    assert_eq!(bank.max_payload_bytes(), 256);
    assert_eq!(bank.occupied_mask(), 0);
    assert_eq!(bank.occupied_count(), 0);

    let empty_digest = bank.bank_digest();

    let label0 = FixedLabel::from_ascii_str("Slot 0 - Village").expect("label0");
    let payload0 = b"hp=100;gold=42;area=village";
    let meta0 = bank
        .write_slot(0, 1, 10_000, 1, &label0, payload0)
        .expect("write slot 0");
    assert_eq!(meta0.slot_id, 0);
    assert!(meta0.occupied);
    assert_eq!(meta0.payload_digest, sha256(payload0));
    assert_eq!(bank.occupied_mask(), 0b0001);
    assert_eq!(bank.occupied_count(), 1);

    let mut read_buf = [0_u8; 256];
    let read_meta = bank.read_slot(0, &mut read_buf).expect("read slot 0");
    assert_eq!(read_meta, meta0);
    assert_eq!(&read_buf[..payload0.len()], payload0);

    let copied = bank.copy_slot(0, 2).expect("copy 0 -> 2");
    assert_eq!(copied.slot_id, 2);
    assert_eq!(copied.payload_digest, meta0.payload_digest);
    assert_eq!(bank.occupied_mask(), 0b0101);
    assert_eq!(bank.occupied_count(), 2);

    let mut bank_clone = SaveBank::new(4, 256).expect("bank_clone");
    bank_clone
        .write_slot(0, 1, 10_000, 1, &label0, payload0)
        .expect("w0");
    bank_clone
        .write_slot(2, 1, 10_000, 1, &label0, payload0)
        .expect("w2");
    assert_eq!(bank.bank_digest(), bank_clone.bank_digest());
    assert_ne!(bank.bank_digest(), empty_digest);

    assert_eq!(bank.delete_slot(1), Ok(false));
    assert_eq!(bank.delete_slot(0), Ok(true));
    assert_eq!(bank.occupied_mask(), 0b0100);

    bank.clear();
    assert_eq!(bank.occupied_mask(), 0);
    assert_eq!(bank.bank_digest(), empty_digest);
}

#[test]
fn gss1_single_slot_roundtrip_and_standalone_record() {
    let mut bank = SaveBank::new(4, 512).expect("bank");
    let label = FixedLabel::from_ascii_str("Boss Gate").expect("label");
    let payload: Vec<u8> = (0..128_u8).map(|i| i.wrapping_mul(7)).collect();
    bank.write_slot(3, 2, 999_999, 42, &label, &payload)
        .expect("write");

    let needed = bank.encoded_slot_len(3).expect("len");
    let mut wire = vec![0_u8; needed];
    let written = bank.encode_slot(3, &mut wire).expect("encode_slot");
    assert_eq!(written, needed);
    assert_eq!(&wire[0..4], b"GSS1");

    let mut out_payload = [0_u8; 512];
    let decoded = decode_slot(
        &wire,
        SchemaRange::new(1, 2).expect("range"),
        &mut out_payload,
    )
    .expect("decode_slot");
    assert_eq!(decoded.slot_id, 3);
    assert_eq!(decoded.schema_version, 2);
    assert_eq!(decoded.playtime_ticks, 999_999);
    assert_eq!(decoded.save_seq, 42);
    assert_eq!(decoded.label, label);
    assert_eq!(decoded.payload_len as usize, payload.len());
    assert_eq!(&out_payload[..payload.len()], payload.as_slice());

    // Empty payload round-trip via `encode_slot_record`.
    let empty_meta = SlotMeta {
        slot_id: 0,
        occupied: true,
        schema_version: 1,
        playtime_ticks: 0,
        save_seq: 0,
        label: FixedLabel::empty(),
        payload_len: 0,
        payload_digest: sha256(&[]),
    };
    let mut wire2 = [0_u8; 128];
    let n2 = encode_slot_record(&empty_meta, &[], &mut wire2).expect("encode empty");
    let mut out2 = [0xAA_u8; 8];
    let d2 = decode_slot(&wire2[..n2], SchemaRange::exact(1).expect("r"), &mut out2)
        .expect("decode empty");
    assert_eq!(d2.payload_len, 0);
    assert_eq!(out2, [0xAA_u8; 8]);
}

#[test]
fn gsb1_bank_roundtrip_sparse_and_full_16_slots() {
    let mut src = SaveBank::new(MAX_SLOTS, 128).expect("src");
    for slot_id in [0_u8, 3, 7, 15] {
        let label_str = format!("Save #{slot_id}");
        let label = FixedLabel::from_ascii_str(&label_str).expect("label");
        let payload = [slot_id.wrapping_add(0x10); 32];
        src.write_slot(
            slot_id,
            1,
            u64::from(slot_id) * 100,
            u64::from(slot_id),
            &label,
            &payload,
        )
        .expect("write");
    }

    let mut wire = vec![0_u8; src.encoded_bank_len()];
    let written = src.encode_bank(&mut wire).expect("encode_bank");
    assert_eq!(written, wire.len());
    assert_eq!(&wire[0..4], b"GSB1");

    let mut dst = SaveBank::new(MAX_SLOTS, 128).expect("dst");
    dst.decode_bank(&wire, SchemaRange::exact(1).expect("range"))
        .expect("decode_bank");
    assert_eq!(dst.bank_digest(), src.bank_digest());
    assert_eq!(dst.occupied_mask(), src.occupied_mask());

    // Empty bank round-trip.
    let empty_bank = SaveBank::new(2, 64).expect("empty");
    let mut empty_wire = vec![0_u8; empty_bank.encoded_bank_len()];
    let ew = empty_bank
        .encode_bank(&mut empty_wire)
        .expect("encode empty");
    let mut dst_empty = SaveBank::new(2, 64).expect("dst_empty");
    dst_empty
        .write_slot(0, 1, 1, 1, &FixedLabel::empty(), b"old")
        .expect("seed");
    dst_empty
        .decode_bank(&empty_wire[..ew], SchemaRange::exact(1).expect("r"))
        .expect("decode empty");
    assert_eq!(dst_empty.occupied_count(), 0);
    assert_eq!(dst_empty.bank_digest(), empty_bank.bank_digest());
}

fn migrate_v1_to_v2(
    from_version: u16,
    to_version: u16,
    payload: &[u8],
    out_payload: &mut [u8],
) -> Result<usize, SaveError> {
    if from_version != 1 || to_version != 2 {
        return Err(SaveError::MigrationFailed);
    }
    let needed = payload.len() + 2;
    if out_payload.len() < needed {
        return Err(SaveError::BufferTooSmall);
    }
    out_payload[0] = 0x56; // 'V'
    out_payload[1] = 0x32; // '2'
    out_payload[2..needed].copy_from_slice(payload);
    Ok(needed)
}

#[test]
fn schema_migration_upgrades_v1_to_v2_and_preserves_destination_on_failure() {
    let mut bank = SaveBank::new(2, 64).expect("bank");
    let label = FixedLabel::from_ascii_str("Legacy").expect("label");
    bank.write_slot(0, 1, 500, 3, &label, b"abc").expect("w0");

    let mut slot_wire = vec![0_u8; bank.encoded_slot_len(0).expect("len")];
    bank.encode_slot(0, &mut slot_wire).expect("encode_slot");

    let mig: MigrationFn = migrate_v1_to_v2;
    let range = SchemaRange::new(1, 2).expect("range");
    let mut out = [0_u8; 64];
    let migrated_meta =
        decode_slot_with_migration(&slot_wire, range, &mut out, &mig).expect("migrate slot");
    assert_eq!(migrated_meta.schema_version, 2);
    assert_eq!(migrated_meta.payload_len, 5);
    assert_eq!(&out[..5], b"V2abc");
    assert_eq!(migrated_meta.payload_digest, sha256(b"V2abc"));

    // Bank-level migration.
    let mut bank_wire = vec![0_u8; bank.encoded_bank_len()];
    bank.encode_bank(&mut bank_wire).expect("encode_bank");

    let mut dst = SaveBank::new(2, 64).expect("dst");
    dst.decode_bank_with_migration(&bank_wire, range, &mig)
        .expect("migrate bank");
    let dst_meta = dst.slot_meta(0).expect("meta");
    assert_eq!(dst_meta.schema_version, 2);
    assert_eq!(dst_meta.payload_digest, sha256(b"V2abc"));

    // Atomic preservation when migration fails (range 1..=3 causes migrate_v1_to_v2 to fail).
    let before_digest = dst.bank_digest();
    let bad_range = SchemaRange::new(1, 3).expect("bad_range");
    assert_eq!(
        dst.decode_bank_with_migration(&bank_wire, bad_range, &mig),
        Err(SaveError::MigrationFailed)
    );
    assert_eq!(dst.bank_digest(), before_digest);
}
