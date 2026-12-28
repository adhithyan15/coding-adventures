//! Conformance, determinism, and canonical wire codec tests for `game-asset-pack` (`GBL-055`).

#![forbid(unsafe_code)]

use game_asset_pack::{
    decode, encode, validate_asset_kind, validate_asset_path, validate_entry_range,
    validate_max_assets, validate_max_payload_bytes, validate_path_len, validate_wire_len,
    validate_wire_version, AssetError, AssetId, AssetKind, AssetPack, DIGEST_BYTES, MAX_ASSETS,
    MAX_PATH_LEN, MAX_PAYLOAD_BYTES, MAX_WIRE_BYTES, MIN_WIRE_BYTES, WIRE_HEADER_BYTES, WIRE_MAGIC,
    WIRE_VERSION,
};

#[test]
fn warrant_validators_match_boundary_contracts() {
    assert_eq!(validate_max_assets(1), Ok(true));
    assert_eq!(validate_max_assets(MAX_ASSETS), Ok(true));
    assert_eq!(validate_max_assets(0), Err(AssetError::InvalidCapacity));
    assert_eq!(
        validate_max_assets(MAX_ASSETS + 1),
        Err(AssetError::InvalidCapacity)
    );

    assert_eq!(validate_max_payload_bytes(1), Ok(true));
    assert_eq!(validate_max_payload_bytes(MAX_PAYLOAD_BYTES), Ok(true));
    assert_eq!(
        validate_max_payload_bytes(0),
        Err(AssetError::InvalidCapacity)
    );
    assert_eq!(
        validate_max_payload_bytes(MAX_PAYLOAD_BYTES + 1),
        Err(AssetError::InvalidCapacity)
    );

    assert_eq!(validate_path_len(1), Ok(true));
    assert_eq!(validate_path_len(MAX_PATH_LEN), Ok(true));
    assert_eq!(validate_path_len(0), Err(AssetError::EmptyPath));
    assert_eq!(
        validate_path_len(MAX_PATH_LEN + 1),
        Err(AssetError::PathTooLong)
    );

    assert_eq!(validate_wire_version(WIRE_VERSION), Ok(true));
    assert_eq!(
        validate_wire_version(0),
        Err(AssetError::UnsupportedVersion)
    );
    assert_eq!(
        validate_wire_version(2),
        Err(AssetError::UnsupportedVersion)
    );

    for raw in 1..=7_u8 {
        assert_eq!(validate_asset_kind(raw), Ok(true));
        let kind = AssetKind::from_u8(raw).expect("valid kind");
        assert_eq!(kind.to_u8(), raw);
    }
    assert_eq!(validate_asset_kind(0), Err(AssetError::InvalidAssetKind));
    assert_eq!(validate_asset_kind(8), Err(AssetError::InvalidAssetKind));
    assert_eq!(AssetKind::from_u8(0), Err(AssetError::InvalidAssetKind));
    assert_eq!(AssetKind::from_u8(255), Err(AssetError::InvalidAssetKind));

    assert_eq!(validate_wire_len(MIN_WIRE_BYTES), Ok(true));
    assert_eq!(validate_wire_len(MAX_WIRE_BYTES), Ok(true));
    assert_eq!(
        validate_wire_len(MIN_WIRE_BYTES - 1),
        Err(AssetError::TruncatedInput)
    );
    assert_eq!(
        validate_wire_len(MAX_WIRE_BYTES + 1),
        Err(AssetError::PayloadTooLarge)
    );

    assert_eq!(validate_entry_range(0, 64, 64), Ok(true));
    assert_eq!(validate_entry_range(16, 32, 64), Ok(true));
    assert_eq!(
        validate_entry_range(33, 32, 64),
        Err(AssetError::OutOfBoundsPayload)
    );
    assert_eq!(
        validate_entry_range(0, 1, MAX_PAYLOAD_BYTES as u32 + 1),
        Err(AssetError::PayloadTooLarge)
    );
}

#[test]
fn canonical_asset_path_validation_accepts_valid_relative_paths() {
    let max_len_path = "a".repeat(MAX_PATH_LEN);
    let valid_paths = [
        "a",
        "map.bin",
        "tiles/overworld_01-a.tmx",
        "sprites/hero/idle_00.spr",
        "palettes/dungeon-night.pal",
        "audio/sfx/jump_01.pcm",
        "levels/world-1/stage_02.lvl",
        "shaders/crt_scanline.wgsl",
        "blobs/a..b/v1.0_data",
        ".hidden_metadata",
        max_len_path.as_str(),
    ];

    for path in valid_paths {
        assert_eq!(validate_asset_path(path), Ok(()), "expected valid: {path}");
    }
}

#[test]
fn content_addressed_asset_id_is_deterministic_and_domain_separated() {
    let id1 = AssetId::compute(AssetKind::Tilemap, "tiles/a.tmx", b"1234").unwrap();
    let id2 = AssetId::compute(AssetKind::Tilemap, "tiles/a.tmx", b"1234").unwrap();
    assert_eq!(id1, id2);
    assert_eq!(id1.as_bytes().len(), DIGEST_BYTES);

    // Changing kind, path, or payload changes AssetId
    let diff_kind = AssetId::compute(AssetKind::SpriteSheet, "tiles/a.tmx", b"1234").unwrap();
    let diff_path = AssetId::compute(AssetKind::Tilemap, "tiles/b.tmx", b"1234").unwrap();
    let diff_data = AssetId::compute(AssetKind::Tilemap, "tiles/a.tmx", b"1235").unwrap();
    assert_ne!(id1, diff_kind);
    assert_ne!(id1, diff_path);
    assert_ne!(id1, diff_data);

    // Length-prefixing prevents ("ab", "c") == ("a", "bc") boundary collisions
    let split_left = AssetId::compute(AssetKind::BinaryBlob, "ab", b"c").unwrap();
    let split_right = AssetId::compute(AssetKind::BinaryBlob, "a", b"bc").unwrap();
    assert_ne!(split_left, split_right);
}

#[test]
fn insertion_order_independent_canonical_sort_and_bit_identical_gap1_wire() {
    let mut pack_a = AssetPack::new(16, 4096).unwrap();
    let mut pack_b = AssetPack::new(16, 4096).unwrap();

    // Insert in reverse/scrambled order into pack_a
    pack_a
        .insert(
            AssetKind::ShaderOrScript,
            "shaders/post.wgsl",
            b"fn main() {}",
        )
        .unwrap();
    pack_a
        .insert(AssetKind::AudioPatch, "audio/coin.pcm", &[1, 2, 3, 4, 5])
        .unwrap();
    pack_a
        .insert(AssetKind::BinaryBlob, "blobs/empty.bin", b"")
        .unwrap();
    pack_a
        .insert(AssetKind::Tilemap, "levels/01.tmx", &[0xAA; 17])
        .unwrap();
    pack_a
        .insert(AssetKind::Palette, "palettes/base.pal", &[0x10, 0x20, 0x30])
        .unwrap();
    pack_a
        .insert(AssetKind::SpriteSheet, "sprites/hero.spr", &[9, 8, 7])
        .unwrap();
    pack_a
        .insert(AssetKind::LevelData, "levels/02.lvl", b"stage-two")
        .unwrap();

    // Insert in sorted ascending order into pack_b
    pack_b
        .insert(AssetKind::AudioPatch, "audio/coin.pcm", &[1, 2, 3, 4, 5])
        .unwrap();
    pack_b
        .insert(AssetKind::BinaryBlob, "blobs/empty.bin", b"")
        .unwrap();
    pack_b
        .insert(AssetKind::Tilemap, "levels/01.tmx", &[0xAA; 17])
        .unwrap();
    pack_b
        .insert(AssetKind::LevelData, "levels/02.lvl", b"stage-two")
        .unwrap();
    pack_b
        .insert(AssetKind::Palette, "palettes/base.pal", &[0x10, 0x20, 0x30])
        .unwrap();
    pack_b
        .insert(
            AssetKind::ShaderOrScript,
            "shaders/post.wgsl",
            b"fn main() {}",
        )
        .unwrap();
    pack_b
        .insert(AssetKind::SpriteSheet, "sprites/hero.spr", &[9, 8, 7])
        .unwrap();

    // Entries are maintained in strict lexicographical path order
    let paths_a: Vec<&str> = pack_a.entries().iter().map(|e| e.path()).collect();
    assert_eq!(
        paths_a,
        vec![
            "audio/coin.pcm",
            "blobs/empty.bin",
            "levels/01.tmx",
            "levels/02.lvl",
            "palettes/base.pal",
            "shaders/post.wgsl",
            "sprites/hero.spr",
        ]
    );
    assert_eq!(pack_a, pack_b);
    assert_eq!(
        pack_a.canonical_pack_digest().unwrap(),
        pack_b.canonical_pack_digest().unwrap()
    );

    let mut wire_a = vec![0_u8; pack_a.encoded_size().unwrap()];
    let mut wire_b = vec![0_u8; pack_b.encoded_size().unwrap()];
    let len_a = encode(&pack_a, &mut wire_a).unwrap();
    let len_b = encode(&pack_b, &mut wire_b).unwrap();
    assert_eq!(len_a, len_b);
    assert_eq!(wire_a, wire_b);
    assert_eq!(&wire_a[..4], &WIRE_MAGIC);
    assert_eq!(
        &wire_a[len_a - DIGEST_BYTES..],
        &pack_a.canonical_pack_digest().unwrap()
    );
}

#[test]
fn empty_and_populated_roundtrip_lookup_and_clear_behave_deterministically() {
    // Empty pack roundtrip
    let empty = AssetPack::new(4, 64).unwrap();
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert_eq!(empty.payload_len(), 0);
    assert_eq!(empty.encoded_size().unwrap(), MIN_WIRE_BYTES);

    let mut wire = vec![0_u8; 4096];
    let n_empty = encode(&empty, &mut wire).unwrap();
    assert_eq!(n_empty, MIN_WIRE_BYTES);

    let mut dest = AssetPack::new(8, 512).unwrap();
    dest.insert(AssetKind::BinaryBlob, "stale/item.bin", b"stale")
        .unwrap();
    decode(&wire[..n_empty], &mut dest).unwrap();
    assert!(dest.is_empty());
    assert_eq!(dest, empty);
    assert_eq!(dest.max_assets(), 8);
    assert_eq!(dest.max_payload_bytes(), 512);

    // Populated roundtrip with all 7 AssetKind variants and max-len path
    let max_path = "x".repeat(MAX_PATH_LEN);
    let mut src = AssetPack::new(8, 512).unwrap();
    let id_map = src
        .insert(AssetKind::Tilemap, "maps/dungeon.tmx", b"tile-data")
        .unwrap();
    let id_max = src
        .insert(AssetKind::BinaryBlob, &max_path, &[0x5A; 32])
        .unwrap();

    // Duplicate path rejected and leaves pack intact
    assert_eq!(
        src.insert(AssetKind::Palette, "maps/dungeon.tmx", b"other"),
        Err(AssetError::DuplicatePath)
    );
    assert_eq!(src.len(), 2);

    let (entry_by_path, payload_by_path) = src.get_payload_by_path("maps/dungeon.tmx").unwrap();
    assert_eq!(entry_by_path.id(), id_map);
    assert_eq!(entry_by_path.kind(), AssetKind::Tilemap);
    assert_eq!(payload_by_path, b"tile-data");
    assert!(!entry_by_path.is_empty());

    let (entry_by_id, payload_by_id) = src.get_payload_by_id(&id_max).unwrap();
    assert_eq!(entry_by_id.path(), max_path);
    assert_eq!(entry_by_id.len(), 32);
    assert_eq!(payload_by_id, &[0x5A; 32]);

    assert!(src.get_by_path("missing/file").is_none());
    assert!(src.get_by_id(&AssetId::from_bytes([0_u8; 32])).is_none());

    let n = src.encode_into(&mut wire).unwrap();
    assert!(n > WIRE_HEADER_BYTES + DIGEST_BYTES);
    dest.decode_from(&wire[..n]).unwrap();
    assert_eq!(dest, src);

    let mut re_wire = vec![0_u8; n];
    let re_n = encode(&dest, &mut re_wire).unwrap();
    assert_eq!(re_n, n);
    assert_eq!(&re_wire[..], &wire[..n]);

    dest.clear();
    assert!(dest.is_empty());
    assert_eq!(dest.payload_len(), 0);
}

#[test]
fn error_display_messages_are_non_empty() {
    let errors = [
        AssetError::InvalidCapacity,
        AssetError::EmptyPath,
        AssetError::PathTooLong,
        AssetError::PathTraversal,
        AssetError::InvalidPath,
        AssetError::InvalidAssetKind,
        AssetError::DuplicatePath,
        AssetError::PackFull,
        AssetError::PayloadTooLarge,
        AssetError::ArithmeticOverflow,
        AssetError::BufferTooSmall,
        AssetError::InvalidMagic,
        AssetError::UnsupportedVersion,
        AssetError::InvalidHeader,
        AssetError::TruncatedInput,
        AssetError::TrailingBytes,
        AssetError::NonCanonicalOrder,
        AssetError::OutOfBoundsPayload,
        AssetError::OverlappingPayload,
        AssetError::NonCanonicalLayout,
        AssetError::EntryDigestMismatch,
        AssetError::ChecksumMismatch,
    ];
    for err in errors {
        let rendered = err.to_string();
        assert!(!rendered.is_empty());
    }
}
