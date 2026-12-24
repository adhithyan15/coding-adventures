//! Runtime capability conformance gate (`VER08b`) for `tilemap-chunk2d`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Pre-allocates a compact 4-chunk `ChunkedTilemap`, `RenderList`, and `GTM1` wire
//! buffer (`< 32 KiB`, strictly `< 1 MiB`) during Phase A setup prior to arming
//! `Rings::ALL` seccomp + Landlock sandboxing.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use game_render_list::RenderList;
use tilemap_chunk2d::{
    decode_chunk, encode_chunk, validate_chunk_capacity, validate_local_coord, validate_tile_size,
    validate_viewport_dim, validate_wire_len, validate_wire_version, Chunk, ChunkedTilemap,
    EmitParams, TileCell, TilemapError, MAX_CHUNKS, MAX_TILE_SIZE, MAX_VIEWPORT_DIM,
    MAX_WIRE_BYTES, MIN_WIRE_BYTES,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    let mut map = ChunkedTilemap::new(4).expect("map");
    let mut rl = RenderList::new(256, 4).expect("rl");
    let mut wire = [0_u8; MAX_WIRE_BYTES];
    let mut out_chunk = Chunk::new(0, 0);

    Box::new(move || {
        let mut checks = Vec::with_capacity(4);

        let validators_ok = validate_chunk_capacity(1).is_ok()
            && validate_chunk_capacity(MAX_CHUNKS).is_ok()
            && validate_chunk_capacity(0) == Err(TilemapError::InvalidChunkCapacity)
            && validate_local_coord(15, 15).is_ok()
            && validate_local_coord(16, 0) == Err(TilemapError::LocalOutOfBounds)
            && validate_tile_size(MAX_TILE_SIZE).is_ok()
            && validate_tile_size(0) == Err(TilemapError::InvalidTileSize)
            && validate_viewport_dim(MAX_VIEWPORT_DIM).is_ok()
            && validate_wire_version(1).is_ok()
            && validate_wire_len(MIN_WIRE_BYTES).is_ok();
        checks.push(check("warrant contract validators", validators_ok));

        let _ = map.unload_chunk(0, 0);
        let _ = map.unload_chunk(-1, 0);
        let load_ok = map.load_chunk(0, 0).is_ok() && map.load_chunk(-1, 0).is_ok();
        let set_ok = map.set_world_cell(0, 0, TileCell::new(3, 1, 0)).is_ok()
            && map.set_world_cell(-1, 0, TileCell::new(3, 0, 0)).is_ok();
        let mask_ok = map.autotile_mask4(0, 0, 3) == tilemap_chunk2d::MASK4_W
            && map.autotile_mask8(0, 0, 3) == tilemap_chunk2d::MASK8_W;
        checks.push(check(
            "chunk arena + cross-chunk autotile zero-alloc",
            load_ok && set_ok && mask_ok,
        ));

        let params = EmitParams {
            viewport_x: -16,
            viewport_y: 0,
            viewport_w: 64,
            viewport_h: 64,
            tile_size: 16,
            tileset_id: 1,
            layer: 0,
            palette_bank: 0,
            base_y_sort: 0,
        };
        let emit_ok = rl.begin_frame(1, 64, 64).is_ok()
            && map
                .emit_visible_tiles(&mut rl, &params)
                .map(|r| r.tiles_emitted == 2)
                .unwrap_or(false)
            && rl.finalize().is_ok();
        checks.push(check("emit_visible_tiles zero-alloc", emit_ok));

        let codec_ok = match map.get_chunk(0, 0) {
            Ok(c) => match encode_chunk(c, &mut wire) {
                Ok(n) => decode_chunk(&wire[..n], &mut out_chunk).is_ok() && out_chunk == *c,
                Err(_) => false,
            },
            Err(_) => false,
        };
        let digest_ok = map.map_digest() != [0_u8; 32];
        checks.push(check(
            "gtm1 codec + map_digest zero-alloc",
            codec_ok && digest_ok,
        ));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/tilemap-chunk2d",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
