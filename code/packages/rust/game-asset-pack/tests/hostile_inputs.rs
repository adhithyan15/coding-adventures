//! Hostile-input, CWE proof, atomic preservation, and 3,000-case fuzz suite for `game-asset-pack`.

#![forbid(unsafe_code)]

use coding_adventures_sha256::sha256;
use game_asset_pack::{
    decode, encode, validate_asset_path, validate_entry_range, AssetError, AssetId, AssetKind,
    AssetPack, DIGEST_BYTES, MAX_ASSETS, MAX_PATH_LEN, MAX_PAYLOAD_BYTES, MAX_WIRE_BYTES,
    MIN_WIRE_BYTES, WIRE_HEADER_BYTES, WIRE_MAGIC, WIRE_VERSION,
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

fn baseline_pack() -> AssetPack {
    let mut pack = AssetPack::new(16, 4096).unwrap();
    pack.insert(AssetKind::Tilemap, "maps/intro.tmx", b"tile-bytes-01")
        .unwrap();
    pack.insert(AssetKind::Palette, "palettes/warm.pal", &[0x11, 0x22, 0x33])
        .unwrap();
    pack
}

fn sentinel_pack() -> AssetPack {
    let mut pack = AssetPack::new(16, 4096).unwrap();
    pack.insert(AssetKind::BinaryBlob, "sentinel/keep.bin", b"sentinel-ok")
        .unwrap();
    pack
}

fn seal_wire(body: &[u8]) -> Vec<u8> {
    let digest = sha256(body);
    let mut out = Vec::with_capacity(body.len() + DIGEST_BYTES);
    out.extend_from_slice(body);
    out.extend_from_slice(&digest);
    out
}

type RawManifestEntry<'a> = (u8, &'a [u8], u8, u32, u32, [u8; 32]);

fn build_resealed_raw_pack(
    entries: &[RawManifestEntry<'_>],
    total_payload: u32,
    payload: &[u8],
) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&WIRE_MAGIC);
    body.extend_from_slice(&WIRE_VERSION.to_le_bytes());
    body.extend_from_slice(&0_u16.to_le_bytes());
    body.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    body.extend_from_slice(&total_payload.to_le_bytes());
    for (path_len_raw, path_bytes, kind, offset, len, id) in entries {
        body.push(*path_len_raw);
        body.extend_from_slice(path_bytes);
        body.push(*kind);
        body.extend_from_slice(&offset.to_le_bytes());
        body.extend_from_slice(&len.to_le_bytes());
        body.extend_from_slice(id);
    }
    body.extend_from_slice(payload);
    seal_wire(&body)
}

#[test]
fn cwe_22_and_cwe_20_hostile_paths_rejected_in_insert_and_resealed_wire() {
    let overlong_path = "a".repeat(MAX_PATH_LEN + 1);
    let hostile_paths: &[(&str, AssetError)] = &[
        ("", AssetError::EmptyPath),
        (overlong_path.as_str(), AssetError::PathTooLong),
        (".", AssetError::PathTraversal),
        ("..", AssetError::PathTraversal),
        ("../", AssetError::InvalidPath),
        ("../secret.bin", AssetError::PathTraversal),
        ("./local.bin", AssetError::PathTraversal),
        ("a/../b", AssetError::PathTraversal),
        ("a/./b", AssetError::PathTraversal),
        ("a/..", AssetError::PathTraversal),
        ("a/.", AssetError::PathTraversal),
        ("/etc/passwd", AssetError::InvalidPath),
        ("/", AssetError::InvalidPath),
        ("tiles/", AssetError::InvalidPath),
        ("tiles//map.bin", AssetError::InvalidPath),
        ("a\\b", AssetError::InvalidPath),
        ("..\\secret", AssetError::InvalidPath),
        ("C:foo", AssetError::InvalidPath),
        ("c:foo", AssetError::InvalidPath),
        (":foo", AssetError::InvalidPath),
        ("a\0b", AssetError::InvalidPath),
        ("Tiles/Map.bin", AssetError::InvalidPath),
        ("a\nb", AssetError::InvalidPath),
        ("a\rb", AssetError::InvalidPath),
        ("a\tb", AssetError::InvalidPath),
        ("a b", AssetError::InvalidPath),
        ("café/map.bin", AssetError::InvalidPath),
    ];

    let mut dest = sentinel_pack();
    let snap = dest.clone();

    for &(bad_path, expected_err) in hostile_paths {
        assert_eq!(
            validate_asset_path(bad_path),
            Err(expected_err),
            "validate_asset_path failed for {bad_path:?}"
        );
        assert_eq!(
            dest.insert(AssetKind::BinaryBlob, bad_path, b"payload"),
            Err(expected_err),
            "insert must reject {bad_path:?}"
        );
        assert_eq!(dest, snap);

        // Also test inside a resealed GAP1 wire payload (except > 255 byte path_len)
        let bytes = bad_path.as_bytes();
        if bytes.len() <= u8::MAX as usize {
            let fake_id = sha256(b"fake");
            let wire =
                build_resealed_raw_pack(&[(bytes.len() as u8, bytes, 7, 0, 3, fake_id)], 3, b"abc");
            assert_eq!(
                decode(&wire, &mut dest),
                Err(expected_err),
                "decode must reject resealed path {bad_path:?}"
            );
            assert_eq!(dest, snap);
        }
    }
}

#[test]
fn cwe_345_single_bit_flip_anywhere_in_wire_rejected_atomically() {
    let src = baseline_pack();
    let wire_len = src.encoded_size().unwrap();
    let mut wire = vec![0_u8; wire_len];
    let written = encode(&src, &mut wire).unwrap();
    assert_eq!(written, wire_len);

    let mut dest = sentinel_pack();
    let snap = dest.clone();

    for (byte_idx, _) in wire.iter().enumerate() {
        for bit in 0..8_u8 {
            let mut tampered = wire.clone();
            tampered[byte_idx] ^= 1_u8 << bit;
            assert_eq!(
                decode(&tampered, &mut dest),
                Err(AssetError::ChecksumMismatch),
                "bit flip at byte {byte_idx} bit {bit} must fail checksum"
            );
            assert_eq!(dest, snap);
        }
    }
}

#[test]
fn cwe_20_authenticated_structural_failures_and_atomic_preservation() {
    let src = baseline_pack();
    let size = src.encoded_size().unwrap();
    let mut wire = vec![0_u8; size];
    encode(&src, &mut wire).unwrap();
    let body = &wire[..size - DIGEST_BYTES];

    let mut dest = sentinel_pack();
    let snap = dest.clone();

    // 1. Bad magic (resealed)
    let mut bad_magic = body.to_vec();
    bad_magic[0] = b'X';
    assert_eq!(
        decode(&seal_wire(&bad_magic), &mut dest),
        Err(AssetError::InvalidMagic)
    );
    assert_eq!(dest, snap);

    // 2. Unsupported versions (0, 2, u16::MAX)
    for bad_ver in [0_u16, 2_u16, u16::MAX] {
        let mut bad = body.to_vec();
        bad[4..6].copy_from_slice(&bad_ver.to_le_bytes());
        assert_eq!(
            decode(&seal_wire(&bad), &mut dest),
            Err(AssetError::UnsupportedVersion)
        );
        assert_eq!(dest, snap);
    }

    // 3. Non-zero header flags
    let mut bad_flags = body.to_vec();
    bad_flags[6..8].copy_from_slice(&1_u16.to_le_bytes());
    assert_eq!(
        decode(&seal_wire(&bad_flags), &mut dest),
        Err(AssetError::InvalidHeader)
    );
    assert_eq!(dest, snap);

    // 4. Truncated wire < MIN_WIRE_BYTES and mid-stream truncation (resealed)
    assert_eq!(
        decode(&wire[..MIN_WIRE_BYTES - 1], &mut dest),
        Err(AssetError::TruncatedInput)
    );
    assert_eq!(dest, snap);

    let trunc_body = &body[..WIRE_HEADER_BYTES + 10];
    assert_eq!(
        decode(&seal_wire(trunc_body), &mut dest),
        Err(AssetError::TruncatedInput)
    );
    assert_eq!(dest, snap);

    // 5. Trailing garbage bytes (resealed)
    let mut with_trailing = body.to_vec();
    with_trailing.extend_from_slice(&[0xDE, 0xAD]);
    assert_eq!(
        decode(&seal_wire(&with_trailing), &mut dest),
        Err(AssetError::TrailingBytes)
    );
    assert_eq!(dest, snap);

    // 6. Unknown AssetKind tags (0, 8, 255)
    for bad_kind in [0_u8, 8_u8, 255_u8] {
        let wire_bad_kind =
            build_resealed_raw_pack(&[(5, b"a.bin", bad_kind, 0, 1, [0; 32])], 1, b"x");
        assert_eq!(
            decode(&wire_bad_kind, &mut dest),
            Err(AssetError::InvalidAssetKind)
        );
        assert_eq!(dest, snap);
    }

    // 7. Non-canonical sort order ("z.bin" before "a.bin")
    let id_z = AssetId::compute(AssetKind::BinaryBlob, "z.bin", b"1")
        .unwrap()
        .0;
    let id_a = AssetId::compute(AssetKind::BinaryBlob, "a.bin", b"2")
        .unwrap()
        .0;
    let non_sorted = build_resealed_raw_pack(
        &[(5, b"z.bin", 7, 0, 1, id_z), (5, b"a.bin", 7, 1, 1, id_a)],
        2,
        b"12",
    );
    assert_eq!(
        decode(&non_sorted, &mut dest),
        Err(AssetError::NonCanonicalOrder)
    );
    assert_eq!(dest, snap);

    // 8. Duplicate path in manifest ("a.bin" twice)
    let dup_wire = build_resealed_raw_pack(
        &[(5, b"a.bin", 7, 0, 1, id_a), (5, b"a.bin", 7, 1, 1, id_a)],
        2,
        b"22",
    );
    assert_eq!(decode(&dup_wire, &mut dest), Err(AssetError::DuplicatePath));
    assert_eq!(dest, snap);

    // 9. Overlapping payload offsets
    let id_b = AssetId::compute(AssetKind::BinaryBlob, "b.bin", b"34")
        .unwrap()
        .0;
    let overlap_wire = build_resealed_raw_pack(
        &[(5, b"a.bin", 7, 0, 2, id_a), (5, b"b.bin", 7, 1, 2, id_b)],
        3,
        b"234",
    );
    assert_eq!(
        decode(&overlap_wire, &mut dest),
        Err(AssetError::OverlappingPayload)
    );
    assert_eq!(dest, snap);

    // 10. Non-canonical gap layout
    let gap_wire = build_resealed_raw_pack(
        &[(5, b"a.bin", 7, 0, 1, id_a), (5, b"b.bin", 7, 2, 2, id_b)],
        4,
        b"2\x0034",
    );
    assert_eq!(
        decode(&gap_wire, &mut dest),
        Err(AssetError::NonCanonicalLayout)
    );
    assert_eq!(dest, snap);

    // 11. Out-of-bounds payload range (offset + len > total_payload)
    let oob_wire = build_resealed_raw_pack(&[(5, b"a.bin", 7, 2, 5, id_a)], 4, b"1234");
    assert_eq!(
        decode(&oob_wire, &mut dest),
        Err(AssetError::OutOfBoundsPayload)
    );
    assert_eq!(dest, snap);

    // 12. Entry AssetId mismatch (valid pack trailer, corrupt entry SHA-256)
    let mut bad_entry_id = id_a;
    bad_entry_id[0] ^= 0xFF;
    let mismatch_wire = build_resealed_raw_pack(&[(5, b"a.bin", 7, 0, 1, bad_entry_id)], 1, b"2");
    assert_eq!(
        decode(&mismatch_wire, &mut dest),
        Err(AssetError::EntryDigestMismatch)
    );
    assert_eq!(dest, snap);

    // 13. Entry payload tampered while preserving outer pack trailer
    let payload_tampered = build_resealed_raw_pack(&[(5, b"a.bin", 7, 0, 1, id_a)], 1, b"X");
    assert_eq!(
        decode(&payload_tampered, &mut dest),
        Err(AssetError::EntryDigestMismatch)
    );
    assert_eq!(dest, snap);
}

#[test]
fn cwe_190_integer_overflow_rejections() {
    let mut dest = sentinel_pack();
    let snap = dest.clone();

    // offset + len overflow u32::MAX in resealed GAP1 manifest
    let overflow_wire =
        build_resealed_raw_pack(&[(5, b"a.bin", 7, u32::MAX, 1, [0; 32])], 4, b"1234");
    assert_eq!(
        decode(&overflow_wire, &mut dest),
        Err(AssetError::ArithmeticOverflow)
    );
    assert_eq!(dest, snap);

    let overflow_wire_2 =
        build_resealed_raw_pack(&[(5, b"a.bin", 7, u32::MAX - 3, 10, [0; 32])], 4, b"1234");
    assert_eq!(
        decode(&overflow_wire_2, &mut dest),
        Err(AssetError::ArithmeticOverflow)
    );
    assert_eq!(dest, snap);

    // u32::MAX entry_count and u32::MAX total_payload_bytes
    let mut huge_count = Vec::new();
    huge_count.extend_from_slice(&WIRE_MAGIC);
    huge_count.extend_from_slice(&WIRE_VERSION.to_le_bytes());
    huge_count.extend_from_slice(&0_u16.to_le_bytes());
    huge_count.extend_from_slice(&u32::MAX.to_le_bytes());
    huge_count.extend_from_slice(&0_u32.to_le_bytes());
    assert_eq!(
        decode(&seal_wire(&huge_count), &mut dest),
        Err(AssetError::PackFull)
    );
    assert_eq!(dest, snap);

    let mut huge_payload = Vec::new();
    huge_payload.extend_from_slice(&WIRE_MAGIC);
    huge_payload.extend_from_slice(&WIRE_VERSION.to_le_bytes());
    huge_payload.extend_from_slice(&0_u16.to_le_bytes());
    huge_payload.extend_from_slice(&0_u32.to_le_bytes());
    huge_payload.extend_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(
        decode(&seal_wire(&huge_payload), &mut dest),
        Err(AssetError::PayloadTooLarge)
    );
    assert_eq!(dest, snap);

    assert_eq!(
        validate_entry_range(u32::MAX, 1, 100),
        Err(AssetError::OutOfBoundsPayload)
    );
}

#[test]
fn cwe_400_and_cwe_835_bounds_and_capacity_enforcement() {
    assert_eq!(AssetPack::new(0, 64), Err(AssetError::InvalidCapacity));
    assert_eq!(
        AssetPack::new(MAX_ASSETS + 1, 64),
        Err(AssetError::InvalidCapacity)
    );
    assert_eq!(AssetPack::new(4, 0), Err(AssetError::InvalidCapacity));
    assert_eq!(
        AssetPack::new(4, MAX_PAYLOAD_BYTES + 1),
        Err(AssetError::InvalidCapacity)
    );

    // PackFull leaves pack untouched
    let mut small = AssetPack::new(1, 32).unwrap();
    small.insert(AssetKind::BinaryBlob, "a.bin", b"ok").unwrap();
    let snap = small.clone();
    assert_eq!(
        small.insert(AssetKind::BinaryBlob, "b.bin", b"no"),
        Err(AssetError::PackFull)
    );
    assert_eq!(small, snap);

    // PayloadTooLarge leaves pack untouched
    let mut small_payload = AssetPack::new(4, 32).unwrap();
    small_payload
        .insert(AssetKind::BinaryBlob, "a.bin", b"ok")
        .unwrap();
    let payload_snap = small_payload.clone();
    assert_eq!(
        small_payload.insert(AssetKind::BinaryBlob, "b.bin", &[0; 31]),
        Err(AssetError::PayloadTooLarge)
    );
    assert_eq!(small_payload, payload_snap);

    // Undersized encode buffer leaves buffer untouched
    let mut tiny_out = [0xAA_u8; MIN_WIRE_BYTES - 1];
    assert_eq!(
        encode(&small, &mut tiny_out),
        Err(AssetError::BufferTooSmall)
    );
    assert!(tiny_out.iter().all(|&b| b == 0xAA));

    // Oversized wire > MAX_WIRE_BYTES rejected immediately
    let oversized_wire = vec![0_u8; MAX_WIRE_BYTES + 1];
    assert_eq!(
        decode(&oversized_wire, &mut small),
        Err(AssetError::PayloadTooLarge)
    );
    assert_eq!(small, snap);

    // Valid wire exceeding destination entry or payload cap rejected atomically
    let src = baseline_pack();
    let mut wire = vec![0_u8; src.encoded_size().unwrap()];
    let n = encode(&src, &mut wire).unwrap();

    let mut cap_1_entry = AssetPack::new(1, 4096).unwrap();
    cap_1_entry
        .insert(AssetKind::BinaryBlob, "keep", b"x")
        .unwrap();
    let cap_1_snap = cap_1_entry.clone();
    assert_eq!(
        decode(&wire[..n], &mut cap_1_entry),
        Err(AssetError::PackFull)
    );
    assert_eq!(cap_1_entry, cap_1_snap);

    let mut cap_small_payload = AssetPack::new(16, 4).unwrap();
    cap_small_payload
        .insert(AssetKind::BinaryBlob, "keep", b"x")
        .unwrap();
    let small_snap = cap_small_payload.clone();
    assert_eq!(
        decode(&wire[..n], &mut cap_small_payload),
        Err(AssetError::PayloadTooLarge)
    );
    assert_eq!(cap_small_payload, small_snap);
}

#[test]
fn deterministic_3000_case_hostile_wire_fuzz_campaign() {
    let src = baseline_pack();
    let size = src.encoded_size().unwrap();
    let mut baseline = vec![0_u8; size];
    encode(&src, &mut baseline).unwrap();

    let mut dest = sentinel_pack();
    let snap = dest.clone();

    let mut rng = SplitMix64(0x4742_4C30_5550_3000);
    let mut scratch = Vec::with_capacity(512);

    for case in 0..3_000_usize {
        scratch.clear();
        match case % 5 {
            0 => {
                // Random length truncated/raw garbage
                let len = (rng.next_u64() as usize) % 256;
                for _ in 0..len {
                    scratch.push(rng.next_u8());
                }
            }
            1 => {
                // Mutate baseline wire without fixing SHA-256
                scratch.extend_from_slice(&baseline);
                let flips = 1 + ((rng.next_u64() as usize) % 4);
                for _ in 0..flips {
                    let idx = (rng.next_u64() as usize) % scratch.len();
                    scratch[idx] ^= 1_u8 << (rng.next_u8() & 7);
                }
            }
            2 => {
                // Mutate baseline body and reseal with valid SHA-256 trailer
                let body_len = baseline.len() - DIGEST_BYTES;
                let mut body = baseline[..body_len].to_vec();
                let idx = (rng.next_u64() as usize) % body.len();
                let mask = rng.next_u8() | 1;
                body[idx] ^= mask;
                scratch = seal_wire(&body);
            }
            3 => {
                // Synthetic resealed header + random manifest/payload bytes
                let len = WIRE_HEADER_BYTES + ((rng.next_u64() as usize) % 160);
                let mut body = Vec::with_capacity(len);
                body.extend_from_slice(&WIRE_MAGIC);
                body.extend_from_slice(&WIRE_VERSION.to_le_bytes());
                body.extend_from_slice(&0_u16.to_le_bytes());
                body.extend_from_slice(&((1 + (rng.next_u64() % 12)) as u32).to_le_bytes());
                body.extend_from_slice(&((rng.next_u64() % 512) as u32).to_le_bytes());
                while body.len() < len {
                    body.push(rng.next_u8());
                }
                scratch = seal_wire(&body);
            }
            _ => {
                // Truncated or extended resealed baseline body
                let body_len = baseline.len() - DIGEST_BYTES;
                if rng.next_u8() & 1 == 0 {
                    let cut = (rng.next_u64() as usize) % body_len;
                    scratch = seal_wire(&baseline[..cut]);
                } else {
                    let mut body = baseline[..body_len].to_vec();
                    let extra = 1 + ((rng.next_u64() as usize) % 32);
                    for _ in 0..extra {
                        body.push(rng.next_u8());
                    }
                    scratch = seal_wire(&body);
                }
            }
        }

        if let Err(_err) = decode(&scratch, &mut dest) {
            assert_eq!(
                dest, snap,
                "fuzz case {case} mutated destination pack on Err"
            );
        } else {
            // If a mutation ever produced a structurally valid resealed pack, restore dest
            dest = snap.clone();
        }
    }
}
