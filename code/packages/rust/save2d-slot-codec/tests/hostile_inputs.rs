//! Hostile-input CVE proof suite and seeded >= 2,500-case fuzz campaign for
//! `save2d-slot-codec` (`ITEM-43`).
//!
//! Covers:
//! - `CWE-20` / `CWE-117`: control/non-ASCII chars in slot label, invalid `slot_id >= slot_cap`,
//!   `payload_len > max_payload_bytes`, bad magic/version, trailing garbage, duplicate `slot_id`
//!   in `GSB1`, `occupied_mask` mismatch.
//! - `CWE-345`: single-bit flips anywhere in `GSS1` or `GSB1` wire rejected atomically
//!   (`ChecksumMismatch`).
//! - `CWE-190`: `u64::MAX` `playtime_ticks`/`save_seq`, `u16::MAX` `schema_version`,
//!   `u32::MAX` length claims (`checked_add`).
//! - `CWE-400` / `CWE-835`: oversized `slot_cap` (`> 16`), oversized `max_payload_bytes`
//!   (`> 65_536`), zero capacities, plus a deterministic `2,600`-case hostile wire fuzz campaign.

#![forbid(unsafe_code)]

use coding_adventures_sha256::sha256;
use save2d_slot_codec::{
    decode_slot, gss1_frame_len, FixedLabel, SaveBank, SaveError, SchemaRange, GSB1_MAGIC,
    GSS1_MAGIC, MAX_LABEL_LEN, MAX_SLOTS, MAX_SLOT_PAYLOAD, WIRE_FORMAT_VERSION,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_u8(&mut self) -> u8 {
        (self.next_u64() >> 56) as u8
    }
}

fn sign_frame(frame_without_digest: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(frame_without_digest.len() + 32);
    out.extend_from_slice(frame_without_digest);
    out.extend_from_slice(&sha256(frame_without_digest));
    out
}

fn craft_gss1(
    slot_id: u8,
    schema_version: u16,
    playtime_ticks: u64,
    save_seq: u64,
    label: &[u8],
    payload: &[u8],
    declared_payload_len: Option<u32>,
) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&GSS1_MAGIC);
    body.extend_from_slice(&WIRE_FORMAT_VERSION.to_le_bytes());
    body.push(slot_id);
    body.extend_from_slice(&schema_version.to_le_bytes());
    body.extend_from_slice(&playtime_ticks.to_le_bytes());
    body.extend_from_slice(&save_seq.to_le_bytes());
    body.push(label.len() as u8);
    body.extend_from_slice(label);
    body.extend_from_slice(
        &declared_payload_len
            .unwrap_or(payload.len() as u32)
            .to_le_bytes(),
    );
    body.extend_from_slice(payload);
    sign_frame(&body)
}

#[test]
fn cwe400_oversized_and_zero_capacities_rejected() {
    for &bad_slots in &[0, MAX_SLOTS + 1, usize::MAX] {
        assert_eq!(
            SaveBank::new(bad_slots, 64),
            Err(SaveError::InvalidSlotCapacity)
        );
    }
    for &bad_payload in &[0, MAX_SLOT_PAYLOAD + 1, usize::MAX] {
        assert_eq!(
            SaveBank::new(4, bad_payload),
            Err(SaveError::InvalidPayloadCapacity)
        );
    }
}

#[test]
fn cwe20_cwe117_hostile_labels_ids_magic_version_trailing_and_masks() {
    let range = SchemaRange::new(1, 4).expect("range");
    let mut out = [0x55_u8; 256];

    // Control char & non-ASCII in GSS1 label (even with valid SHA-256).
    for bad_label in [&b"bad\nlabel"[..], &b"bad\x7Flabel"[..], &[0x80, 0x81]] {
        let wire = craft_gss1(0, 1, 10, 1, bad_label, b"ok", None);
        assert_eq!(
            decode_slot(&wire, range, &mut out),
            Err(SaveError::InvalidLabel)
        );
        assert_eq!(out, [0x55_u8; 256]);
    }

    // Label len > 32 in GSS1.
    let long_label = [b'X'; MAX_LABEL_LEN + 1];
    let wire_long_label = craft_gss1(0, 1, 10, 1, &long_label, b"ok", None);
    assert_eq!(
        decode_slot(&wire_long_label, range, &mut out),
        Err(SaveError::InvalidLabel)
    );

    // Invalid slot_id >= MAX_SLOTS.
    let wire_bad_slot = craft_gss1(16, 1, 10, 1, b"ok", b"ok", None);
    assert_eq!(
        decode_slot(&wire_bad_slot, range, &mut out),
        Err(SaveError::InvalidSlotId)
    );

    // Bad magic & unsupported wire version.
    let mut bad_magic = craft_gss1(0, 1, 10, 1, b"ok", b"ok", None);
    bad_magic[0] = b'X';
    assert_eq!(
        decode_slot(&bad_magic, range, &mut out),
        Err(SaveError::InvalidMagic)
    );

    let mut bad_ver = craft_gss1(0, 1, 10, 1, b"ok", b"ok", None);
    bad_ver[4] = 99;
    assert_eq!(
        decode_slot(&bad_ver, range, &mut out),
        Err(SaveError::UnsupportedWireVersion)
    );

    // Trailing garbage in GSS1 (even with valid SHA-256 over the whole frame).
    let mut body_trailing = Vec::new();
    body_trailing.extend_from_slice(&GSS1_MAGIC);
    body_trailing.extend_from_slice(&WIRE_FORMAT_VERSION.to_le_bytes());
    body_trailing.push(0);
    body_trailing.extend_from_slice(&1_u16.to_le_bytes());
    body_trailing.extend_from_slice(&0_u64.to_le_bytes());
    body_trailing.extend_from_slice(&0_u64.to_le_bytes());
    body_trailing.push(2);
    body_trailing.extend_from_slice(b"ok");
    body_trailing.extend_from_slice(&2_u32.to_le_bytes());
    body_trailing.extend_from_slice(b"hi");
    body_trailing.extend_from_slice(b"GARBAGE");
    let wire_trailing = sign_frame(&body_trailing);
    assert_eq!(
        decode_slot(&wire_trailing, range, &mut out),
        Err(SaveError::TrailingBytes)
    );
    assert_eq!(out, [0x55_u8; 256]);

    // Duplicate slot_id in GSB1 (even with valid SHA-256).
    let mut dup_body = Vec::new();
    dup_body.extend_from_slice(&GSB1_MAGIC);
    dup_body.extend_from_slice(&WIRE_FORMAT_VERSION.to_le_bytes());
    dup_body.push(4);
    dup_body.extend_from_slice(&64_u32.to_le_bytes());
    dup_body.extend_from_slice(&0b0001_u16.to_le_bytes());
    for _ in 0..2 {
        dup_body.push(0); // slot_id 0 twice
        dup_body.extend_from_slice(&1_u16.to_le_bytes());
        dup_body.extend_from_slice(&1_u64.to_le_bytes());
        dup_body.extend_from_slice(&1_u64.to_le_bytes());
        dup_body.push(1);
        dup_body.push(b'a');
        dup_body.extend_from_slice(&1_u32.to_le_bytes());
        dup_body.push(0x42);
    }
    let dup_wire = sign_frame(&dup_body);
    let mut bank = SaveBank::new(4, 64).expect("bank");
    bank.write_slot(
        1,
        1,
        99,
        5,
        &FixedLabel::from_ascii_str("Keep").unwrap(),
        b"keep",
    )
    .expect("seed");
    let before = bank.bank_digest();
    assert_eq!(
        bank.decode_bank(&dup_wire, range),
        Err(SaveError::DuplicateSlotId)
    );
    assert_eq!(bank.bank_digest(), before);

    // occupied_mask mismatch in GSB1.
    let mut mask_body = Vec::new();
    mask_body.extend_from_slice(&GSB1_MAGIC);
    mask_body.extend_from_slice(&WIRE_FORMAT_VERSION.to_le_bytes());
    mask_body.push(4);
    mask_body.extend_from_slice(&64_u32.to_le_bytes());
    mask_body.extend_from_slice(&0b0011_u16.to_le_bytes()); // claims slot 0 and 1, only 0 present
    mask_body.push(0);
    mask_body.extend_from_slice(&1_u16.to_le_bytes());
    mask_body.extend_from_slice(&1_u64.to_le_bytes());
    mask_body.extend_from_slice(&1_u64.to_le_bytes());
    mask_body.push(0);
    mask_body.extend_from_slice(&1_u32.to_le_bytes());
    mask_body.push(0x42);
    let mask_wire = sign_frame(&mask_body);
    assert_eq!(
        bank.decode_bank(&mask_wire, range),
        Err(SaveError::OccupiedMaskMismatch)
    );
    assert_eq!(bank.bank_digest(), before);
}

#[test]
fn cwe345_single_bit_flip_anywhere_in_gss1_and_gsb1_rejected_atomically() {
    let mut bank = SaveBank::new(4, 64).expect("bank");
    let label = FixedLabel::from_ascii_str("Checksum Test").expect("label");
    bank.write_slot(0, 1, 123, 456, &label, b"payload-data-0123")
        .expect("write");

    // GSS1 bit-flip sweep.
    let mut gss1_wire = vec![0_u8; bank.encoded_slot_len(0).expect("len")];
    bank.encode_slot(0, &mut gss1_wire).expect("encode_slot");
    let range = SchemaRange::exact(1).expect("range");
    let mut out = [0xCC_u8; 64];

    for byte_idx in 0..gss1_wire.len() {
        for bit in 0..8_u8 {
            let mut corrupted = gss1_wire.clone();
            corrupted[byte_idx] ^= 1_u8 << bit;
            let res = decode_slot(&corrupted, range, &mut out);
            assert!(res.is_err(), "GSS1 bit flip at {byte_idx}:{bit} must fail");
            assert_eq!(out, [0xCC_u8; 64], "destination must stay untouched");
        }
    }

    // GSB1 bit-flip sweep.
    let mut gsb1_wire = vec![0_u8; bank.encoded_bank_len()];
    bank.encode_bank(&mut gsb1_wire).expect("encode_bank");
    let mut dst = SaveBank::new(4, 64).expect("dst");
    dst.write_slot(
        2,
        1,
        777,
        888,
        &FixedLabel::from_ascii_str("Keep").unwrap(),
        b"orig",
    )
    .expect("seed");
    let before_digest = dst.bank_digest();

    for byte_idx in 0..gsb1_wire.len() {
        let mut corrupted = gsb1_wire.clone();
        corrupted[byte_idx] ^= 0x01;
        let res = dst.decode_bank(&corrupted, range);
        assert!(res.is_err(), "GSB1 bit flip at {byte_idx} must fail");
        assert_eq!(dst.bank_digest(), before_digest);
    }
}

#[test]
fn cwe190_max_integer_fields_and_u32_max_length_claims() {
    let range = SchemaRange::new(1, u16::MAX).expect("range");
    let wire = craft_gss1(15, u16::MAX, u64::MAX, u64::MAX, b"max-ints", b"x", None);
    let mut out = [0_u8; 16];
    let meta = decode_slot(&wire, range, &mut out).expect("max int fields");
    assert_eq!(meta.schema_version, u16::MAX);
    assert_eq!(meta.playtime_ticks, u64::MAX);
    assert_eq!(meta.save_seq, u64::MAX);

    // u32::MAX payload_len claim with signed frame.
    let bad_len_wire = craft_gss1(0, 1, 0, 0, b"bad", b"x", Some(u32::MAX));
    assert_eq!(
        decode_slot(&bad_len_wire, range, &mut out),
        Err(SaveError::PayloadTooLarge)
    );

    assert_eq!(
        gss1_frame_len(0, MAX_SLOT_PAYLOAD + 1),
        Err(SaveError::PayloadTooLarge)
    );
}

#[test]
fn deterministic_hostile_wire_fuzz_campaign_2600_cases() {
    let mut prng = SplitMix64(0x5A7E_2D00_CAFE_BABE);
    let mut bank = SaveBank::new(4, 128).expect("bank");
    bank.write_slot(
        0,
        1,
        42,
        7,
        &FixedLabel::from_ascii_str("Baseline").unwrap(),
        b"safe",
    )
    .expect("seed");
    let baseline_digest = bank.bank_digest();

    let mut valid_gss1 = vec![0_u8; bank.encoded_slot_len(0).expect("len")];
    bank.encode_slot(0, &mut valid_gss1).expect("encode_slot");

    let mut valid_gsb1 = vec![0_u8; bank.encoded_bank_len()];
    bank.encode_bank(&mut valid_gsb1).expect("encode_bank");

    let range = SchemaRange::new(1, 3).expect("range");
    let mut out = [0x99_u8; 128];
    let mut buf = Vec::with_capacity(256);

    for case in 0..2_600_usize {
        buf.clear();
        let mode = case % 4;
        match mode {
            0 => {
                // Mutate valid GSS1.
                buf.extend_from_slice(&valid_gss1);
                let idx = (prng.next_u64() as usize) % buf.len();
                buf[idx] ^= prng.next_u8() | 1;
                assert!(decode_slot(&buf, range, &mut out).is_err());
                assert_eq!(out, [0x99_u8; 128]);
            }
            1 => {
                // Mutate valid GSB1.
                buf.extend_from_slice(&valid_gsb1);
                let idx = (prng.next_u64() as usize) % buf.len();
                buf[idx] ^= prng.next_u8() | 1;
                assert!(bank.decode_bank(&buf, range).is_err());
                assert_eq!(bank.bank_digest(), baseline_digest);
            }
            2 => {
                // Random garbage bytes of varying length.
                let len = (prng.next_u64() as usize) % 160;
                for _ in 0..len {
                    buf.push(prng.next_u8());
                }
                assert!(decode_slot(&buf, range, &mut out).is_err());
                assert!(bank.decode_bank(&buf, range).is_err());
                assert_eq!(bank.bank_digest(), baseline_digest);
            }
            _ => {
                // Truncated valid GSS1 / GSB1.
                let cut = (prng.next_u64() as usize) % valid_gss1.len();
                assert!(decode_slot(&valid_gss1[..cut], range, &mut out).is_err());
                let cut_b = (prng.next_u64() as usize) % valid_gsb1.len();
                assert!(bank.decode_bank(&valid_gsb1[..cut_b], range).is_err());
                assert_eq!(bank.bank_digest(), baseline_digest);
            }
        }
    }
}
