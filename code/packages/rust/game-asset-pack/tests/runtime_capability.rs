//! Runtime capability conformance gate (`VER08b`) for `game-asset-pack`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Pre-allocates compact `AssetPack` instances and stack wire buffer during Phase A
//! setup prior to arming `Rings::ALL` seccomp + Landlock sandboxing.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use game_asset_pack::{
    decode, encode, validate_asset_kind, validate_asset_path, validate_entry_range,
    validate_max_assets, validate_max_payload_bytes, validate_path_len, validate_wire_len,
    validate_wire_version, AssetError, AssetKind, AssetPack, MAX_ASSETS, MAX_PATH_LEN,
    MAX_PAYLOAD_BYTES, MAX_WIRE_BYTES, MIN_WIRE_BYTES,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    let mut src_pack = AssetPack::new(16, 2048).expect("src_pack");
    let mut dst_pack = AssetPack::new(16, 2048).expect("dst_pack");
    let mut wire_buf = [0_u8; 4096];

    Box::new(move || {
        let mut checks = Vec::with_capacity(4);

        let validators_ok = validate_max_assets(1).is_ok()
            && validate_max_assets(MAX_ASSETS).is_ok()
            && validate_max_assets(0) == Err(AssetError::InvalidCapacity)
            && validate_max_payload_bytes(MAX_PAYLOAD_BYTES).is_ok()
            && validate_path_len(MAX_PATH_LEN).is_ok()
            && validate_wire_version(1).is_ok()
            && validate_asset_kind(7).is_ok()
            && validate_wire_len(MIN_WIRE_BYTES).is_ok()
            && validate_wire_len(MAX_WIRE_BYTES).is_ok()
            && validate_entry_range(0, 16, 64).is_ok()
            && validate_asset_path("tiles/overworld.tmx").is_ok();
        checks.push(check("warrant contract validators", validators_ok));

        src_pack.clear();
        let pipeline_ok = match (
            src_pack.insert(AssetKind::Tilemap, "tiles/overworld.tmx", b"tile-bytes"),
            src_pack.insert(AssetKind::Palette, "palettes/base.pal", &[1, 2, 3, 4]),
        ) {
            (Ok(tile_id), Ok(pal_id)) => {
                let lookup_ok = src_pack.get_by_path("tiles/overworld.tmx").is_some()
                    && src_pack
                        .get_by_id(&pal_id)
                        .is_some_and(|e| e.kind() == AssetKind::Palette)
                    && src_pack
                        .get_by_id(&tile_id)
                        .is_some_and(|e| e.path() == "tiles/overworld.tmx");
                match encode(&src_pack, &mut wire_buf) {
                    Ok(n) => {
                        let roundtrip_ok =
                            decode(&wire_buf[..n], &mut dst_pack).is_ok() && dst_pack == src_pack;
                        wire_buf[0] ^= 1;
                        let tamper_ok = decode(&wire_buf[..n], &mut dst_pack)
                            == Err(AssetError::ChecksumMismatch);
                        lookup_ok && roundtrip_ok && tamper_ok
                    }
                    Err(_) => false,
                }
            }
            _ => false,
        };
        checks.push(check("asset pack + GAP1 codec pipeline", pipeline_ok));

        let hostile_ok = validate_asset_path("../etc/passwd") == Err(AssetError::PathTraversal)
            && validate_asset_path("C:foo") == Err(AssetError::InvalidPath)
            && decode(b"BAD", &mut dst_pack) == Err(AssetError::TruncatedInput);
        checks.push(check("hostile inputs rejected inside jail", hostile_ok));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/game-asset-pack",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
