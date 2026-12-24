//! Conformance tests for `tilemap-chunk2d` (`ITEM-44`).

#![forbid(unsafe_code)]

use game_render_list::{DrawCommand, RenderList};
use tilemap_chunk2d::{
    decode_chunk, encode_chunk, validate_chunk_capacity, validate_local_coord, validate_tile_size,
    validate_viewport_dim, validate_wire_len, validate_wire_version, world_to_chunk_local, Chunk,
    ChunkedTilemap, EmitParams, TileCell, TilemapError, CHUNK_AREA, CHUNK_DIM, ENCODING_RAW,
    ENCODING_RLE, MASK4_E, MASK4_N, MASK4_S, MASK4_W, MASK8_E, MASK8_N, MASK8_NE, MASK8_NW,
    MASK8_S, MASK8_SE, MASK8_SW, MASK8_W, MAX_CHUNKS, MAX_TILE_SIZE, MAX_VIEWPORT_DIM,
    MAX_WIRE_BYTES, MIN_WIRE_BYTES, WIRE_VERSION,
};

#[test]
fn warrant_validators_match_exact_bounds() {
    assert_eq!(validate_chunk_capacity(1), Ok(true));
    assert_eq!(validate_chunk_capacity(MAX_CHUNKS), Ok(true));
    assert_eq!(
        validate_chunk_capacity(0),
        Err(TilemapError::InvalidChunkCapacity)
    );
    assert_eq!(
        validate_chunk_capacity(MAX_CHUNKS + 1),
        Err(TilemapError::InvalidChunkCapacity)
    );

    assert_eq!(validate_local_coord(0, 0), Ok(true));
    assert_eq!(validate_local_coord(15, 15), Ok(true));
    assert_eq!(
        validate_local_coord(16, 0),
        Err(TilemapError::LocalOutOfBounds)
    );
    assert_eq!(
        validate_local_coord(0, 16),
        Err(TilemapError::LocalOutOfBounds)
    );

    assert_eq!(validate_tile_size(1), Ok(true));
    assert_eq!(validate_tile_size(MAX_TILE_SIZE), Ok(true));
    assert_eq!(validate_tile_size(0), Err(TilemapError::InvalidTileSize));
    assert_eq!(
        validate_tile_size(MAX_TILE_SIZE + 1),
        Err(TilemapError::InvalidTileSize)
    );

    assert_eq!(validate_viewport_dim(1), Ok(true));
    assert_eq!(validate_viewport_dim(MAX_VIEWPORT_DIM), Ok(true));
    assert_eq!(validate_viewport_dim(0), Err(TilemapError::InvalidViewport));
    assert_eq!(
        validate_viewport_dim(MAX_VIEWPORT_DIM + 1),
        Err(TilemapError::InvalidViewport)
    );

    assert_eq!(validate_wire_version(WIRE_VERSION), Ok(true));
    assert_eq!(
        validate_wire_version(2),
        Err(TilemapError::UnsupportedVersion)
    );

    assert_eq!(validate_wire_len(MIN_WIRE_BYTES), Ok(true));
    assert_eq!(validate_wire_len(MAX_WIRE_BYTES), Ok(true));
    assert_eq!(
        validate_wire_len(MIN_WIRE_BYTES - 1),
        Err(TilemapError::TruncatedWire)
    );
    assert_eq!(
        validate_wire_len(MAX_WIRE_BYTES + 1),
        Err(TilemapError::InvalidWireHeader)
    );
}

#[test]
fn chunk_arena_load_unload_dirty_and_negative_world_coords() {
    assert_eq!(world_to_chunk_local(0, 0), ((0, 0), (0, 0)));
    assert_eq!(world_to_chunk_local(-1, -1), ((-1, -1), (15, 15)));
    assert_eq!(world_to_chunk_local(-16, -17), ((-1, -2), (0, 15)));
    assert_eq!(world_to_chunk_local(16, 31), ((1, 1), (0, 15)));

    let mut map = ChunkedTilemap::new(4).expect("map");
    assert_eq!(map.max_chunks(), 4);
    assert_eq!(map.occupied_count(), 0);
    assert_eq!(map.dirty_mask(), 0);

    let s0 = map.load_chunk(0, 0).expect("load (0,0)");
    let s1 = map.load_chunk(-1, 0).expect("load (-1,0)");
    assert_eq!(s0, 0);
    assert_eq!(s1, 1);
    assert_eq!(map.load_chunk(0, 0), Err(TilemapError::ChunkAlreadyLoaded));

    let cell = TileCell::new(7, 2, 1);
    map.set_world_cell(-1, 5, cell).expect("set (-1,5)");
    assert_eq!(map.get_world_cell(-1, 5), Some(cell));
    assert_eq!(map.get_cell(-1, 0, 15, 5), Ok(cell));
    assert!(map.is_dirty(-1, 0));
    assert!(!map.is_dirty(0, 0));
    assert_eq!(map.dirty_mask(), 1_u64 << s1);

    let mut dirty_buf = [(0_i32, 0_i32); 4];
    let n_dirty = map.dirty_chunks(&mut dirty_buf);
    assert_eq!(n_dirty, 1);
    assert_eq!(dirty_buf[0], (-1, 0));

    map.mark_clean(-1, 0).expect("mark_clean");
    assert_eq!(map.dirty_mask(), 0);
    map.mark_dirty(0, 0).expect("mark_dirty");
    assert_eq!(map.dirty_mask(), 1_u64 << s0);
    map.clear_dirty();
    assert_eq!(map.dirty_mask(), 0);

    let removed = map.unload_chunk(0, 0).expect("unload");
    assert_eq!(removed.chunk_x, 0);
    assert_eq!(map.occupied_count(), 1);
    assert_eq!(map.load_chunk(10, 20), Ok(0));
}

#[test]
fn cross_chunk_autotile_mask4_and_wang_mask8() {
    let mut map = ChunkedTilemap::new(4).expect("map");
    map.load_chunk(-1, -1).expect("load");
    map.load_chunk(0, -1).expect("load");
    map.load_chunk(-1, 0).expect("load");
    map.load_chunk(0, 0).expect("load");

    let solid = TileCell::new(1, 0, 0);
    // Center at (0, 0) in chunk (0, 0)
    map.set_world_cell(0, 0, solid).expect("set");
    // Cardinals: N=(0,-1) in chunk (0,-1), E=(1,0) in (0,0), W=(-1,0) in (-1,0), S=(0,1) in (0,0)
    map.set_world_cell(0, -1, solid).expect("N");
    map.set_world_cell(1, 0, solid).expect("E");
    map.set_world_cell(-1, 0, solid).expect("W");
    // Leave S=(0,1) empty.
    // Diagonal NW=(-1,-1) has both N and W -> should be set.
    map.set_world_cell(-1, -1, solid).expect("NW");
    // Diagonal SE=(1,1) has E but NOT S -> must be gated out (0) in Wang/blob mask8!
    map.set_world_cell(1, 1, solid).expect("SE");

    assert_eq!(map.autotile_mask4(0, 0, 1), MASK4_N | MASK4_E | MASK4_W);
    assert_eq!(
        map.autotile_mask8(0, 0, 1),
        MASK8_N | MASK8_E | MASK8_W | MASK8_NW
    );

    // Now add S=(0,1) and NE=(1,-1): all 4 cardinals + NE + SE + NW should be set.
    map.set_world_cell(0, 1, solid).expect("S");
    map.set_world_cell(1, -1, solid).expect("NE");
    assert_eq!(
        map.autotile_mask4(0, 0, 1),
        MASK4_N | MASK4_E | MASK4_S | MASK4_W
    );
    assert_eq!(
        map.autotile_mask8(0, 0, 1),
        MASK8_N | MASK8_NE | MASK8_E | MASK8_SE | MASK8_S | MASK8_W | MASK8_NW
    );
    assert_eq!(MASK8_SW & map.autotile_mask8(0, 0, 1), 0);
}

#[test]
fn viewport_clipped_emit_and_order_independent_digests() {
    let mut map_a = ChunkedTilemap::new(8).expect("map_a");
    let mut map_b = ChunkedTilemap::new(8).expect("map_b");

    // Load chunks in opposite orders
    map_a.load_chunk(-1, 0).expect("a");
    map_a.load_chunk(0, 0).expect("a");
    map_b.load_chunk(0, 0).expect("b");
    map_b.load_chunk(-1, 0).expect("b");

    for map in [&mut map_a, &mut map_b] {
        // Place a 4x2 block spanning chunk boundary x = -2..2, y = 0..2
        for y in 0..2 {
            for x in -2..2 {
                map.set_world_cell(x, y, TileCell::new((x + 10) as u16, 1, 0))
                    .expect("set");
            }
        }
        // Empty tile should be skipped
        map.set_world_cell(0, 0, TileCell::new(0, 0, 0))
            .expect("empty");
        // Off-screen tile
        map.set_world_cell(15, 15, TileCell::new(99, 0, 0))
            .expect("offscreen");
    }

    assert_eq!(map_a.map_digest(), map_b.map_digest());

    // Viewport at (-16, 0) with size 32x16 and tile_size 16 covers x in [-1, 0], y in [0, 0]
    let params = EmitParams {
        viewport_x: -16,
        viewport_y: 0,
        viewport_w: 32,
        viewport_h: 16,
        tile_size: 16,
        tileset_id: 3,
        layer: 1,
        palette_bank: 2,
        base_y_sort: 100,
    };

    let mut list_a = RenderList::new(128, 8).expect("rl");
    let mut list_b = RenderList::new(128, 8).expect("rl");
    list_a.begin_frame(1, 320, 240).expect("begin");
    list_b.begin_frame(1, 320, 240).expect("begin");

    let rep_a = map_a
        .emit_visible_tiles(&mut list_a, &params)
        .expect("emit");
    let rep_b = map_b
        .emit_visible_tiles(&mut list_b, &params)
        .expect("emit");
    assert_eq!(rep_a, rep_b);
    assert_eq!(rep_a.chunks_visited, 2);
    // (-1, 0) is non-empty; (0, 0) is empty -> 1 tile emitted
    assert_eq!(rep_a.tiles_emitted, 1);

    let frame_a = list_a.finalize().expect("fin");
    let frame_b = list_b.finalize().expect("fin");
    assert_eq!(frame_a.digest(), frame_b.digest());
    assert_eq!(
        frame_a.items()[0].command,
        DrawCommand::TileSpan {
            tileset_id: 3,
            tile_index: 9,
            dst_x: -16,
            dst_y: 0,
            width: 16,
            height: 16,
            flip_flags: 1,
            palette_bank: 2,
        }
    );
}

#[test]
fn gtm1_codec_rle_and_raw_roundtrip() {
    // 1. Sparse/uniform chunk -> RLE
    let mut sparse = Chunk::new(-3, 7);
    for cell in sparse.cells.iter_mut().take(100) {
        *cell = TileCell::new(5, 1, 2);
    }
    sparse.dirty = true;

    let mut wire = [0_u8; MAX_WIRE_BYTES];
    let len = encode_chunk(&sparse, &mut wire).expect("encode rle");
    assert_eq!(wire[6], ENCODING_RLE);
    assert!(len < MAX_WIRE_BYTES);

    let mut decoded = Chunk::new(0, 0);
    decode_chunk(&wire[..len], &mut decoded).expect("decode rle");
    assert_eq!(decoded, sparse);

    // 2. Dense unique chunk (256 distinct cells) -> Raw
    let mut dense = Chunk::new(12, -9);
    for (i, cell) in dense.cells.iter_mut().enumerate().take(CHUNK_AREA) {
        *cell = TileCell::new((i as u16) + 1, (i & 3) as u8, (i & 7) as u8);
    }
    dense.dirty = false;

    let len_raw = encode_chunk(&dense, &mut wire).expect("encode raw");
    assert_eq!(wire[6], ENCODING_RAW);
    assert_eq!(len_raw, MAX_WIRE_BYTES);
    assert_eq!(CHUNK_DIM * CHUNK_DIM, CHUNK_AREA);

    decode_chunk(&wire[..len_raw], &mut decoded).expect("decode raw");
    assert_eq!(decoded, dense);
}
