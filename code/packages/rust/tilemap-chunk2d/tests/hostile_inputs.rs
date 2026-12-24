//! Hostile input, CVE-proofing (CWE-190/20/117/345/400/835), and deterministic fuzz tests.

#![forbid(unsafe_code)]

use coding_adventures_sha256::sha256;
use game_render_list::RenderList;
use tilemap_chunk2d::{
    decode_chunk, encode_chunk, Chunk, ChunkedTilemap, EmitParams, TileCell, TilemapError,
    CHUNK_AREA, ENCODING_RAW, ENCODING_RLE, MAX_CHUNKS, MAX_WIRE_BYTES, MIN_WIRE_BYTES,
    WIRE_HEADER_BYTES, WIRE_MAGIC, WIRE_TRAILER_BYTES, WIRE_VERSION,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }
}

fn sign_gtm1(frame: &mut [u8]) {
    let payload_end = frame.len() - WIRE_TRAILER_BYTES;
    let digest = sha256(&frame[..payload_end]);
    frame[payload_end..].copy_from_slice(&digest);
}

#[test]
fn cwe190_extreme_coordinates_and_overflow_guards() {
    let mut map = ChunkedTilemap::new(4).expect("map");
    // i32::MIN and i32::MAX world coordinates must never panic or wrap in autotiling
    assert_eq!(map.autotile_mask4(i32::MIN, i32::MIN, 1), 0);
    assert_eq!(map.autotile_mask4(i32::MAX, i32::MAX, 1), 0);
    assert_eq!(map.autotile_mask8(i32::MIN, i32::MAX, 1), 0);
    assert_eq!(map.autotile_mask8(i32::MAX, i32::MIN, 1), 0);

    // Trigger ArithmeticOverflow in emit_visible_tiles via base_y_sort = i32::MAX and dst_y > 0
    map.load_chunk(0, 0).expect("load");
    map.set_cell(0, 0, 0, 1, TileCell::new(1, 0, 0))
        .expect("set");

    let mut rl = RenderList::new(64, 4).expect("rl");
    rl.begin_frame(1, 320, 240).expect("begin");
    let params = EmitParams {
        viewport_x: 0,
        viewport_y: 0,
        viewport_w: 256,
        viewport_h: 256,
        tile_size: 16,
        tileset_id: 1,
        layer: 0,
        palette_bank: 0,
        base_y_sort: i32::MAX,
    };
    assert_eq!(
        map.emit_visible_tiles(&mut rl, &params),
        Err(TilemapError::ArithmeticOverflow)
    );
}

#[test]
fn cwe20_400_835_hostile_wire_frames_preserve_destination() {
    let mut sentinel = Chunk::new(77, -88);
    sentinel.dirty = true;
    sentinel.cells[0] = TileCell::new(42, 3, 9);
    let original_sentinel = sentinel;

    // 1. Zero-length RLE run (CWE-835 / CWE-20), properly SHA-256 signed
    let mut zero_run = vec![0_u8; WIRE_HEADER_BYTES + 6 + WIRE_TRAILER_BYTES];
    zero_run[0..4].copy_from_slice(&WIRE_MAGIC);
    zero_run[4..6].copy_from_slice(&WIRE_VERSION.to_le_bytes());
    zero_run[6] = ENCODING_RLE;
    zero_run[7] = 0;
    zero_run[16..18].copy_from_slice(&6_u16.to_le_bytes());
    // run = 0
    zero_run[18..20].copy_from_slice(&0_u16.to_le_bytes());
    sign_gtm1(&mut zero_run);
    assert_eq!(
        decode_chunk(&zero_run, &mut sentinel),
        Err(TilemapError::InvalidPayload)
    );
    assert_eq!(sentinel, original_sentinel);

    // 2. RLE run exceeding CHUNK_AREA (u16::MAX = 65535, CWE-400), properly signed
    let mut over_run = zero_run.clone();
    over_run[18..20].copy_from_slice(&u16::MAX.to_le_bytes());
    sign_gtm1(&mut over_run);
    assert_eq!(
        decode_chunk(&over_run, &mut sentinel),
        Err(TilemapError::InvalidPayload)
    );
    assert_eq!(sentinel, original_sentinel);

    // 3. RLE run under-filling CHUNK_AREA (255 < 256), properly signed
    let mut under_run = zero_run.clone();
    under_run[18..20].copy_from_slice(&255_u16.to_le_bytes());
    sign_gtm1(&mut under_run);
    assert_eq!(
        decode_chunk(&under_run, &mut sentinel),
        Err(TilemapError::InvalidPayload)
    );
    assert_eq!(sentinel, original_sentinel);

    // 4. Invalid flags / encoding / payload_len mismatch / trailing bytes
    let mut bad_flags = over_run.clone();
    bad_flags[7] = 2;
    sign_gtm1(&mut bad_flags);
    assert_eq!(
        decode_chunk(&bad_flags, &mut sentinel),
        Err(TilemapError::InvalidWireHeader)
    );
    assert_eq!(sentinel, original_sentinel);

    let mut bad_enc = over_run.clone();
    bad_enc[6] = 2;
    sign_gtm1(&mut bad_enc);
    assert_eq!(
        decode_chunk(&bad_enc, &mut sentinel),
        Err(TilemapError::InvalidWireHeader)
    );
    assert_eq!(sentinel, original_sentinel);

    // 5. Trailing bytes (header says payload_len=6, buffer has 7 bytes payload)
    let mut trailing = vec![0_u8; WIRE_HEADER_BYTES + 7 + WIRE_TRAILER_BYTES];
    trailing[0..4].copy_from_slice(&WIRE_MAGIC);
    trailing[4..6].copy_from_slice(&WIRE_VERSION.to_le_bytes());
    trailing[6] = ENCODING_RLE;
    trailing[16..18].copy_from_slice(&6_u16.to_le_bytes());
    trailing[18..20].copy_from_slice(&(CHUNK_AREA as u16).to_le_bytes());
    sign_gtm1(&mut trailing);
    assert_eq!(
        decode_chunk(&trailing, &mut sentinel),
        Err(TilemapError::TrailingBytes)
    );
    assert_eq!(sentinel, original_sentinel);

    // 6. Oversized wire (> MAX_WIRE_BYTES) and undersized (< MIN_WIRE_BYTES)
    let oversized = vec![0_u8; MAX_WIRE_BYTES + 1];
    assert_eq!(
        decode_chunk(&oversized, &mut sentinel),
        Err(TilemapError::InvalidWireHeader)
    );
    assert_eq!(sentinel, original_sentinel);

    let undersized = vec![0_u8; MIN_WIRE_BYTES - 1];
    assert_eq!(
        decode_chunk(&undersized, &mut sentinel),
        Err(TilemapError::TruncatedWire)
    );
    assert_eq!(sentinel, original_sentinel);

    // 7. Raw frame with mismatched payload_len
    let mut bad_raw = vec![0_u8; WIRE_HEADER_BYTES + 6 + WIRE_TRAILER_BYTES];
    bad_raw[0..4].copy_from_slice(&WIRE_MAGIC);
    bad_raw[4..6].copy_from_slice(&WIRE_VERSION.to_le_bytes());
    bad_raw[6] = ENCODING_RAW;
    bad_raw[16..18].copy_from_slice(&6_u16.to_le_bytes());
    sign_gtm1(&mut bad_raw);
    assert_eq!(
        decode_chunk(&bad_raw, &mut sentinel),
        Err(TilemapError::InvalidPayload)
    );
    assert_eq!(sentinel, original_sentinel);
}

#[test]
fn bit_flip_sweep_preserves_destination_atomically() {
    let mut src = Chunk::new(-5, 11);
    for cell in src.cells.iter_mut().take(64) {
        *cell = TileCell::new(3, 1, 0);
    }
    let mut wire = [0_u8; MAX_WIRE_BYTES];
    let len = encode_chunk(&src, &mut wire).expect("encode");

    let mut sentinel = Chunk::new(999, 999);
    sentinel.cells[255] = TileCell::new(777, 1, 2);
    let original_sentinel = sentinel;

    for byte_idx in 0..len {
        let mut mutated = wire[..len].to_vec();
        mutated[byte_idx] ^= 0x01;
        let res = decode_chunk(&mutated, &mut sentinel);
        assert!(res.is_err(), "bit flip at byte {byte_idx} must fail");
        assert_eq!(
            sentinel, original_sentinel,
            "destination modified on failed decode at byte {byte_idx}"
        );
    }
}

#[test]
fn deterministic_fuzz_2600_cases() {
    let mut rng = SplitMix64(0x5449_4c45_3244_465a);
    let mut wire = [0_u8; MAX_WIRE_BYTES];
    let mut map = ChunkedTilemap::new(MAX_CHUNKS).expect("map");
    let mut rl = RenderList::new(4096, 8).expect("rl");

    for case in 0..2600_usize {
        if case % 64 == 0 {
            map = ChunkedTilemap::new(MAX_CHUNKS).expect("map");
        }
        let wx = (rng.next_u32() as i32) >> 20;
        let wy = (rng.next_u32() as i32) >> 20;
        let ((cx, cy), (lx, ly)) = tilemap_chunk2d::world_to_chunk_local(wx, wy);
        assert!(lx < 16 && ly < 16);

        if map.find_slot(cx, cy).is_none() && map.occupied_count() < MAX_CHUNKS {
            map.load_chunk(cx, cy).expect("load");
        }
        if map.find_slot(cx, cy).is_some() {
            let tid = (rng.next_u32() % 8) as u16;
            let cell = TileCell::new(tid, (rng.next_u32() & 3) as u8, 0);
            map.set_world_cell(wx, wy, cell).expect("set");
            assert_eq!(map.get_world_cell(wx, wy), Some(cell));
            let m4 = map.autotile_mask4(wx, wy, tid);
            let m8 = map.autotile_mask8(wx, wy, tid);
            assert!(m4 <= 0x0F);
            // Verify corner gating invariant: NE => N && E, etc.
            if (m8 & 2) != 0 {
                assert!((m8 & 1) != 0 && (m8 & 4) != 0);
            }
            if (m8 & 8) != 0 {
                assert!((m8 & 4) != 0 && (m8 & 16) != 0);
            }
            if (m8 & 32) != 0 {
                assert!((m8 & 16) != 0 && (m8 & 64) != 0);
            }
            if (m8 & 128) != 0 {
                assert!((m8 & 64) != 0 && (m8 & 1) != 0);
            }

            let chunk = map.get_chunk(cx, cy).expect("chunk");
            let len = encode_chunk(chunk, &mut wire).expect("encode");
            let mut decoded = Chunk::new(0, 0);
            decode_chunk(&wire[..len], &mut decoded).expect("decode");
            assert_eq!(&decoded, chunk);

            // Mutate random byte in wire and confirm decode fails atomically
            let mut bad = wire[..len].to_vec();
            let mut_pos = (rng.next_u32() as usize) % len;
            bad[mut_pos] ^= 0x80;
            let before = decoded;
            assert!(decode_chunk(&bad, &mut decoded).is_err());
            assert_eq!(decoded, before);
        }

        if case % 128 == 0 {
            rl.begin_frame(case as u64, 320, 240).expect("begin");
            let params = EmitParams {
                viewport_x: wx.saturating_mul(16),
                viewport_y: wy.saturating_mul(16),
                viewport_w: 320,
                viewport_h: 240,
                tile_size: 16,
                tileset_id: 1,
                layer: 0,
                palette_bank: 0,
                base_y_sort: 0,
            };
            let _ = map.emit_visible_tiles(&mut rl, &params).expect("emit");
            let _ = rl.finalize().expect("finalize");
        }
    }
}
