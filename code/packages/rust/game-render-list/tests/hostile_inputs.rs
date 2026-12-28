//! Hostile-input CVE proof suite and seeded 2,500-case fuzz campaign for `game-render-list`.
//!
//! Covers:
//! - `CWE-20` / `CWE-345`: malformed `GRL1` wire payloads, invalid magic/version/flags,
//!   truncated buffers at every byte offset, trailing garbage (sealed and unsealed),
//!   single-bit flips at every byte position, unknown command tags, non-canonical SortKeys,
//!   and unbalanced clip stacks in sealed wires — all preserving destination atomically.
//! - `CWE-190`: `i32::MIN`/`i32::MAX` rect/tile/sprite/line coordinates, `u16::MAX` widths/heights,
//!   overflow detection in `checked_right`/`checked_bottom`/`checked_bounds`, `line_abs_span`,
//!   and `SortKey::checked_next_order(u32::MAX)` / `u32::MAX` wire command-count claims.
//! - `CWE-400` / `CWE-835`: capacity caps (`MAX_COMMANDS`, `MAX_CLIP_DEPTH`), clip stack
//!   overflow/underflow/unclosed/out-of-order, zero-dimension viewports, oversized wire claims,
//!   and a deterministic 2,500-case hostile fuzz campaign.

#![forbid(unsafe_code)]

use coding_adventures_sha256::sha256;
use game_render_list::{
    decode, encode, DrawCommand, IntRect, RenderError, RenderList, SortKey, MAX_CLIP_DEPTH,
    MAX_COMMANDS, MAX_VIEWPORT_DIM, MAX_WIRE_BYTES, MIN_WIRE_BYTES, WIRE_HEADER_BYTES,
    WIRE_TRAILER_BYTES,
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

    fn next_u16(&mut self) -> u16 {
        (self.next_u64() >> 48) as u16
    }

    fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    fn next_i32_hostile(&mut self) -> i32 {
        match self.next_u64() % 8 {
            0 => i32::MIN,
            1 => i32::MAX,
            2 => i32::MIN + 1,
            3 => i32::MAX - 1,
            4 => 0,
            5 => -1,
            _ => self.next_u32() as i32,
        }
    }
}

fn reseal_wire(wire: &mut [u8]) {
    let payload_end = wire.len() - WIRE_TRAILER_BYTES;
    let digest = sha256(&wire[..payload_end]);
    wire[payload_end..].copy_from_slice(&digest);
}

fn build_sentinel_list() -> RenderList {
    let mut list = RenderList::new(16, 4).unwrap();
    list.begin_frame(777, 800, 600).unwrap();
    list.submit_clear(0, 0, 0xCAFE_BABE).unwrap();
    list.fill_rect(1, 5, IntRect::new(10, 20, 30, 40), 0x1234_5678)
        .unwrap();
    let _ = list.finalize().unwrap();
    list
}

fn build_sample_wire() -> Vec<u8> {
    let mut list = RenderList::new(16, 4).unwrap();
    list.begin_frame(10, 640, 480).unwrap();
    list.submit_clear(-1, 0, 0x0000_00FF).unwrap();
    list.push_clip(0, 0, IntRect::new(0, 0, 320, 240)).unwrap();
    list.fill_rect(0, 1, IntRect::new(4, 8, 16, 16), 0xFF00_00FF)
        .unwrap();
    list.submit(
        0,
        2,
        DrawCommand::TileSpan {
            tileset_id: 1,
            tile_index: 2,
            dst_x: 10,
            dst_y: 20,
            width: 16,
            height: 16,
            flip_flags: 0,
            palette_bank: 0,
        },
    )
    .unwrap();
    list.submit(
        0,
        3,
        DrawCommand::Sprite {
            sheet_id: 3,
            frame_index: 4,
            dst_x: 30,
            dst_y: 40,
            width: 24,
            height: 24,
            flip_flags: 1,
            palette_bank: 2,
            tint_rgba: 0xFFFF_FFFF,
        },
    )
    .unwrap();
    list.line(0, 4, 0, 0, 100, 100, 0x00FF_00FF).unwrap();
    list.pop_clip(0, 5).unwrap();
    let frame = list.finalize().unwrap();
    let mut out = vec![0u8; frame.wire_len()];
    let n = encode(&frame, &mut out).unwrap();
    assert_eq!(n, out.len());
    out
}

#[test]
fn cwe20_cwe345_wire_corruption_truncation_trailing_and_bitflips_rejected_atomically() {
    let valid_wire = build_sample_wire();
    let sentinel = build_sentinel_list();
    let mut dst = sentinel.clone();

    // 1. Every truncated prefix 0..valid_wire.len() must fail atomically.
    for len in 0..valid_wire.len() {
        assert!(
            decode(&valid_wire[..len], &mut dst).is_err(),
            "truncated length {len} succeeded"
        );
        assert_eq!(dst, sentinel, "destination mutated on truncated len {len}");
    }

    // 2. Single-bit flip at every byte position across the entire wire must fail atomically.
    for (idx, _) in valid_wire.iter().enumerate() {
        for bit in 0..8 {
            let mut corrupted = valid_wire.clone();
            corrupted[idx] ^= 1u8 << bit;
            assert!(
                decode(&corrupted, &mut dst).is_err(),
                "bit flip at byte {idx} bit {bit} succeeded"
            );
            assert_eq!(dst, sentinel, "destination mutated on bit flip {idx}:{bit}");
        }
    }

    // 3. Trailing garbage (both raw and SHA-256-re-sealed!).
    let mut raw_trailing = valid_wire.clone();
    raw_trailing.push(0xAA);
    assert_eq!(
        decode(&raw_trailing, &mut dst),
        Err(RenderError::IntegrityCheckFailed)
    );
    assert_eq!(dst, sentinel);

    let mut sealed_trailing = Vec::with_capacity(valid_wire.len() + 1);
    sealed_trailing.extend_from_slice(&valid_wire[..valid_wire.len() - WIRE_TRAILER_BYTES]);
    sealed_trailing.push(0x00);
    sealed_trailing.extend_from_slice(&[0u8; WIRE_TRAILER_BYTES]);
    reseal_wire(&mut sealed_trailing);
    assert_eq!(
        decode(&sealed_trailing, &mut dst),
        Err(RenderError::TrailingBytes)
    );
    assert_eq!(dst, sentinel);

    // 4. Authentic SHA-256-sealed hostile header mutations: bad magic, bad version, non-zero flags,
    //    zero viewport, > MAX_VIEWPORT_DIM, command_count = u32::MAX, > MAX_COMMANDS.
    let mut bad_magic = valid_wire.clone();
    bad_magic[0..4].copy_from_slice(b"NOPE");
    reseal_wire(&mut bad_magic);
    assert_eq!(decode(&bad_magic, &mut dst), Err(RenderError::InvalidMagic));
    assert_eq!(dst, sentinel);

    let mut bad_ver = valid_wire.clone();
    bad_ver[4..6].copy_from_slice(&2u16.to_le_bytes());
    reseal_wire(&mut bad_ver);
    assert_eq!(
        decode(&bad_ver, &mut dst),
        Err(RenderError::UnsupportedVersion)
    );
    assert_eq!(dst, sentinel);

    let mut bad_flags = valid_wire.clone();
    bad_flags[6..8].copy_from_slice(&1u16.to_le_bytes());
    reseal_wire(&mut bad_flags);
    assert_eq!(
        decode(&bad_flags, &mut dst),
        Err(RenderError::InvalidWireHeader)
    );
    assert_eq!(dst, sentinel);

    let mut zero_vp = valid_wire.clone();
    zero_vp[16..18].copy_from_slice(&0u16.to_le_bytes());
    reseal_wire(&mut zero_vp);
    assert_eq!(
        decode(&zero_vp, &mut dst),
        Err(RenderError::InvalidViewport)
    );
    assert_eq!(dst, sentinel);

    let mut huge_vp = valid_wire.clone();
    huge_vp[18..20].copy_from_slice(&(MAX_VIEWPORT_DIM + 1).to_le_bytes());
    reseal_wire(&mut huge_vp);
    assert_eq!(
        decode(&huge_vp, &mut dst),
        Err(RenderError::InvalidViewport)
    );
    assert_eq!(dst, sentinel);

    let mut u32max_cmds = valid_wire.clone();
    u32max_cmds[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
    reseal_wire(&mut u32max_cmds);
    assert_eq!(
        decode(&u32max_cmds, &mut dst),
        Err(RenderError::CommandCapacityExceeded)
    );
    assert_eq!(dst, sentinel);

    // 5. Authentic SHA-256-sealed semantic attacks: invalid command tag, duplicate SortKey,
    //    non-monotonic SortKey, unbalanced PushClip, and PopClip underflow.
    let mut bad_tag = vec![0u8; WIRE_HEADER_BYTES + 11 + WIRE_TRAILER_BYTES];
    bad_tag[0..4].copy_from_slice(b"GRL1");
    bad_tag[4..6].copy_from_slice(&1u16.to_le_bytes());
    bad_tag[16..18].copy_from_slice(&64u16.to_le_bytes());
    bad_tag[18..20].copy_from_slice(&64u16.to_le_bytes());
    bad_tag[20..24].copy_from_slice(&1u32.to_le_bytes());
    bad_tag[WIRE_HEADER_BYTES + 10] = 7;
    reseal_wire(&mut bad_tag);
    assert_eq!(
        decode(&bad_tag, &mut dst),
        Err(RenderError::InvalidCommandTag)
    );
    assert_eq!(dst, sentinel);

    let mut unclosed_clip = vec![0u8; WIRE_HEADER_BYTES + 23 + WIRE_TRAILER_BYTES];
    unclosed_clip[0..4].copy_from_slice(b"GRL1");
    unclosed_clip[4..6].copy_from_slice(&1u16.to_le_bytes());
    unclosed_clip[16..18].copy_from_slice(&64u16.to_le_bytes());
    unclosed_clip[18..20].copy_from_slice(&64u16.to_le_bytes());
    unclosed_clip[20..24].copy_from_slice(&1u32.to_le_bytes());
    unclosed_clip[WIRE_HEADER_BYTES + 10] = 1; // PushClip
    reseal_wire(&mut unclosed_clip);
    assert_eq!(
        decode(&unclosed_clip, &mut dst),
        Err(RenderError::UnbalancedClipStack)
    );
    assert_eq!(dst, sentinel);

    let mut pop_underflow = vec![0u8; WIRE_HEADER_BYTES + 11 + WIRE_TRAILER_BYTES];
    pop_underflow[0..4].copy_from_slice(b"GRL1");
    pop_underflow[4..6].copy_from_slice(&1u16.to_le_bytes());
    pop_underflow[16..18].copy_from_slice(&64u16.to_le_bytes());
    pop_underflow[18..20].copy_from_slice(&64u16.to_le_bytes());
    pop_underflow[20..24].copy_from_slice(&1u32.to_le_bytes());
    pop_underflow[WIRE_HEADER_BYTES + 10] = 2; // PopClip
    reseal_wire(&mut pop_underflow);
    assert_eq!(
        decode(&pop_underflow, &mut dst),
        Err(RenderError::UnbalancedClipStack)
    );
    assert_eq!(dst, sentinel);

    // Duplicate SortKey across two PopClip-free Clear commands (each 15 bytes).
    let mut dup_key = vec![0u8; WIRE_HEADER_BYTES + 30 + WIRE_TRAILER_BYTES];
    dup_key[0..4].copy_from_slice(b"GRL1");
    dup_key[4..6].copy_from_slice(&1u16.to_le_bytes());
    dup_key[16..18].copy_from_slice(&64u16.to_le_bytes());
    dup_key[18..20].copy_from_slice(&64u16.to_le_bytes());
    dup_key[20..24].copy_from_slice(&2u32.to_le_bytes());
    // Record 0: key (0,0,0), tag 0 (Clear)
    // Record 1: key (0,0,0), tag 0 (Clear) -> duplicate SortKey!
    reseal_wire(&mut dup_key);
    assert_eq!(
        decode(&dup_key, &mut dst),
        Err(RenderError::NonCanonicalOrder)
    );
    assert_eq!(dst, sentinel);

    // Oversized command count for small dst capacity (dst has max_commands=16, wire has 17).
    let mut big_list = RenderList::new(32, 4).unwrap();
    big_list.begin_frame(1, 64, 64).unwrap();
    for _ in 0..17 {
        big_list.submit_clear(0, 0, 0).unwrap();
    }
    let big_frame = big_list.finalize().unwrap();
    let mut big_wire = vec![0u8; big_frame.wire_len()];
    encode(&big_frame, &mut big_wire).unwrap();
    assert_eq!(
        decode(&big_wire, &mut dst),
        Err(RenderError::CommandCapacityExceeded)
    );
    assert_eq!(dst, sentinel);
}

#[test]
fn cwe190_extreme_i32_coordinates_dimension_overflow_and_u32_order_boundaries() {
    // 1. Checked right/bottom overflow detection on IntRect and DrawCommand.
    let overflow_x = IntRect::new(i32::MAX, 0, 1, 1);
    assert_eq!(
        overflow_x.checked_right(),
        Err(RenderError::ArithmeticOverflow)
    );
    assert_eq!(overflow_x.right_i64(), i64::from(i32::MAX) + 1);

    let overflow_y = IntRect::new(0, i32::MAX - 5, 1, 10);
    assert_eq!(
        overflow_y.checked_bottom(),
        Err(RenderError::ArithmeticOverflow)
    );
    assert_eq!(overflow_y.bottom_i64(), i64::from(i32::MAX) + 5);

    let max_rect = IntRect::new(i32::MIN, i32::MIN, u16::MAX, u16::MAX);
    assert_eq!(max_rect.checked_right(), Ok(i32::MIN + u16::MAX as i32));
    assert_eq!(max_rect.checked_bottom(), Ok(i32::MIN + u16::MAX as i32));
    assert_eq!(
        max_rect.clip_to_viewport(MAX_VIEWPORT_DIM, MAX_VIEWPORT_DIM),
        Ok(None)
    );

    // Near-overflow intersection stays exact and never panics.
    let edge_rect = IntRect::new(i32::MAX - 10, i32::MAX - 10, u16::MAX, u16::MAX);
    assert_eq!(
        edge_rect.intersect(IntRect::new(i32::MAX - 5, i32::MAX - 5, 100, 100)),
        Some(IntRect::new(i32::MAX - 5, i32::MAX - 5, 100, 100))
    );
    assert_eq!(
        DrawCommand::FillRect {
            rect: overflow_x,
            color_rgba: 0,
        }
        .checked_bounds(),
        Err(RenderError::ArithmeticOverflow)
    );
    assert_eq!(
        DrawCommand::Sprite {
            sheet_id: 1,
            frame_index: 2,
            dst_x: i32::MAX,
            dst_y: i32::MIN,
            width: u16::MAX,
            height: u16::MAX,
            flip_flags: 0,
            palette_bank: 0,
            tint_rgba: 0,
        }
        .checked_bounds(),
        Err(RenderError::ArithmeticOverflow)
    );

    // 2. Extreme i32::MIN / i32::MAX coordinates round-trip cleanly through RenderList & GRL1.
    let mut list = RenderList::new(16, 4).unwrap();
    list.begin_frame(u64::MAX, MAX_VIEWPORT_DIM, MAX_VIEWPORT_DIM)
        .unwrap();
    list.fill_rect(i16::MIN, i32::MIN, overflow_x, u32::MAX)
        .unwrap();
    let line_cmd = DrawCommand::Line {
        x0: i32::MIN,
        y0: i32::MIN,
        x1: i32::MAX,
        y1: i32::MAX,
        color_rgba: 0xFFFF_FFFF,
    };
    assert_eq!(line_cmd.line_abs_span(), Some((u32::MAX, u32::MAX)));
    list.submit(i16::MAX, i32::MAX, line_cmd).unwrap();
    let frame = list.finalize().unwrap();
    let mut wire = vec![0u8; frame.wire_len()];
    encode(&frame, &mut wire).unwrap();

    let mut dst = RenderList::new(16, 4).unwrap();
    let decoded = decode(&wire, &mut dst).unwrap();
    assert_eq!(decoded.digest(), frame.digest());
    assert_eq!(decoded.items(), frame.items());

    // 3. u32::MAX order boundary never wraps.
    assert_eq!(SortKey::checked_next_order(u32::MAX - 1), Ok(u32::MAX));
    assert_eq!(
        SortKey::checked_next_order(u32::MAX),
        Err(RenderError::OrderOverflow)
    );
}

#[test]
fn cwe400_cwe835_capacities_clips_viewports_and_atomic_encode_buffers() {
    assert_eq!(
        RenderList::new(0, 1),
        Err(RenderError::InvalidCommandCapacity)
    );
    assert_eq!(
        RenderList::new(MAX_COMMANDS + 1, 1),
        Err(RenderError::CommandCapacityExceeded)
    );
    assert_eq!(
        RenderList::new(1, 0),
        Err(RenderError::InvalidClipDepthCapacity)
    );
    assert_eq!(
        RenderList::new(1, MAX_CLIP_DEPTH + 1),
        Err(RenderError::ClipStackOverflow)
    );

    let mut list = RenderList::new(4, 2).unwrap();
    // Submit before begin_frame fails atomically.
    assert_eq!(list.submit_clear(0, 0, 0), Err(RenderError::FrameNotActive));
    assert_eq!(list.finalize(), Err(RenderError::FrameNotActive));

    list.begin_frame(1, 100, 100).unwrap();
    // Invalid begin_frame preserves active frame atomically.
    assert_eq!(
        list.begin_frame(2, 0, 100),
        Err(RenderError::InvalidViewport)
    );
    assert_eq!(
        list.begin_frame(2, 100, MAX_VIEWPORT_DIM + 1),
        Err(RenderError::InvalidViewport)
    );
    assert_eq!(list.frame_id(), 1);

    // Clip underflow rejected atomically.
    assert_eq!(list.pop_clip(0, 0), Err(RenderError::UnbalancedClipStack));
    assert_eq!(list.len(), 0);

    // Clip overflow (> max_clip_depth = 2) rejected atomically.
    let r = IntRect::new(0, 0, 10, 10);
    list.push_clip(0, 0, r).unwrap();
    list.push_clip(0, 1, r).unwrap();
    assert_eq!(list.push_clip(0, 2, r), Err(RenderError::ClipStackOverflow));
    assert_eq!(list.open_clip_depth(), 2);
    assert_eq!(list.len(), 2);

    // Unclosed PushClip rejected by finalize.
    assert_eq!(list.finalize(), Err(RenderError::UnbalancedClipStack));

    // Close both clips -> 4 commands now full.
    list.pop_clip(0, 3).unwrap();
    list.pop_clip(0, 4).unwrap();
    assert_eq!(
        list.submit_clear(0, 5, 0),
        Err(RenderError::CommandCapacityExceeded)
    );
    let _ = list.finalize().unwrap();
    assert_eq!(
        list.submit_clear(0, 6, 0),
        Err(RenderError::FrameAlreadyFinalized)
    );

    // Undersized encode buffer remains byte-for-byte untouched.
    let frame = list.finalized_frame().unwrap();
    let mut small = [0xA5u8; MIN_WIRE_BYTES - 1];
    assert_eq!(encode(&frame, &mut small), Err(RenderError::BufferTooSmall));
    assert!(small.iter().all(|&b| b == 0xA5));

    // Oversized wire (> MAX_WIRE_BYTES) rejected immediately.
    let oversized = vec![0u8; MAX_WIRE_BYTES + 1];
    let mut dst = RenderList::new(16, 4).unwrap();
    assert_eq!(
        decode(&oversized, &mut dst),
        Err(RenderError::CommandCapacityExceeded)
    );

    // Mismatched (layer, y_sort) reordering PopClip before PushClip caught at finalize().
    let mut reordered = RenderList::new(8, 2).unwrap();
    reordered.begin_frame(1, 64, 64).unwrap();
    reordered.push_clip(5, 0, r).unwrap();
    reordered.pop_clip(1, 0).unwrap();
    assert_eq!(reordered.finalize(), Err(RenderError::UnbalancedClipStack));
}

#[test]
fn deterministic_hostile_fuzz_campaign_2500_cases() {
    let mut rng = SplitMix64(0x2026_1217_0000_0057);
    let valid_wire = build_sample_wire();
    let sentinel = build_sentinel_list();
    let mut dst = sentinel.clone();
    let mut roundtrip_dst = RenderList::new(64, 8).unwrap();
    let mut scratch_list = RenderList::new(64, 8).unwrap();
    let mut wire_buf = vec![0u8; MAX_WIRE_BYTES];

    for case_idx in 0..2_500usize {
        if case_idx % 2 == 0 {
            // Wire fuzzing: random lengths, mutations, and half SHA-256-re-sealed hostile frames.
            let target_len = (rng.next_u16() as usize) % (valid_wire.len() + 64);
            let mut buf = vec![0u8; target_len];
            for (i, b) in buf.iter_mut().enumerate() {
                *b = if i < valid_wire.len() && (rng.next_u8() & 3) != 0 {
                    valid_wire[i]
                } else {
                    rng.next_u8()
                };
            }
            if buf.len() >= MIN_WIRE_BYTES && (case_idx % 4 == 0) {
                buf[0..4].copy_from_slice(b"GRL1");
                buf[4..6].copy_from_slice(&1u16.to_le_bytes());
                reseal_wire(&mut buf);
            }
            let before = dst.clone();
            if decode(&buf, &mut dst).is_err() {
                assert_eq!(dst, before, "fuzz wire case {case_idx} broke atomicity");
            } else {
                // Any accepted wire must re-encode cleanly without error.
                let frame = dst.finalized_frame().unwrap();
                let n = encode(&frame, &mut wire_buf).unwrap();
                assert!(n >= MIN_WIRE_BYTES);
            }
        } else {
            // API sequence fuzzing: random viewport, random DrawCommands, clips, and finalize.
            let vw = rng.next_u16();
            let vh = rng.next_u16();
            let before = scratch_list.clone();
            if scratch_list.begin_frame(case_idx as u64, vw, vh).is_err() {
                assert_eq!(scratch_list, before);
                continue;
            }
            let ops = (rng.next_u8() as usize) % 72;
            for _ in 0..ops {
                let layer = rng.next_u16() as i16;
                let y_sort = rng.next_i32_hostile();
                let cmd = match rng.next_u8() % 7 {
                    0 => DrawCommand::Clear {
                        color_rgba: rng.next_u32(),
                    },
                    1 => DrawCommand::PushClip {
                        rect: IntRect::new(
                            rng.next_i32_hostile(),
                            rng.next_i32_hostile(),
                            rng.next_u16(),
                            rng.next_u16(),
                        ),
                    },
                    2 => DrawCommand::PopClip,
                    3 => DrawCommand::FillRect {
                        rect: IntRect::new(
                            rng.next_i32_hostile(),
                            rng.next_i32_hostile(),
                            rng.next_u16(),
                            rng.next_u16(),
                        ),
                        color_rgba: rng.next_u32(),
                    },
                    4 => DrawCommand::TileSpan {
                        tileset_id: rng.next_u16(),
                        tile_index: rng.next_u16(),
                        dst_x: rng.next_i32_hostile(),
                        dst_y: rng.next_i32_hostile(),
                        width: rng.next_u16(),
                        height: rng.next_u16(),
                        flip_flags: rng.next_u8(),
                        palette_bank: rng.next_u8(),
                    },
                    5 => DrawCommand::Sprite {
                        sheet_id: rng.next_u16(),
                        frame_index: rng.next_u16(),
                        dst_x: rng.next_i32_hostile(),
                        dst_y: rng.next_i32_hostile(),
                        width: rng.next_u16(),
                        height: rng.next_u16(),
                        flip_flags: rng.next_u8(),
                        palette_bank: rng.next_u8(),
                        tint_rgba: rng.next_u32(),
                    },
                    _ => DrawCommand::Line {
                        x0: rng.next_i32_hostile(),
                        y0: rng.next_i32_hostile(),
                        x1: rng.next_i32_hostile(),
                        y1: rng.next_i32_hostile(),
                        color_rgba: rng.next_u32(),
                    },
                };
                let prev_len = scratch_list.len();
                let prev_clips = scratch_list.open_clip_depth();
                if scratch_list.submit(layer, y_sort, cmd).is_err() {
                    assert_eq!(scratch_list.len(), prev_len);
                    assert_eq!(scratch_list.open_clip_depth(), prev_clips);
                }
            }
            let max_clips = scratch_list.max_clip_depth();
            if let Ok(frame) = scratch_list.finalize() {
                assert!(frame.max_clip_depth_seen() as usize <= max_clips);
                let n = encode(&frame, &mut wire_buf).unwrap();
                let decoded = decode(&wire_buf[..n], &mut roundtrip_dst).unwrap();
                assert_eq!(decoded.digest(), frame.digest());
            }
        }
    }
}
