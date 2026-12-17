//! Hostile-input, CWE proof, atomicity, and 2,000-case fuzz suite for `game-replay-checkpoint`.

#![forbid(unsafe_code)]

use game_replay_checkpoint::{
    decode_replay_into, encode_replay_into, hash_bytes_sha256, verify_desync, CheckpointStore,
    ReplayError, ReplayFrame, ReplayHeader, ReplayLog, AXIS_COUNT, BASE_FRAME_WIRE_BYTES,
    DIGEST_BYTES, FORMAT_VERSION, HEADER_WIRE_BYTES, MAX_CHECKPOINTS, MAX_CHECKPOINT_BYTES,
    MAX_FIXED_DT_NS, MAX_PLAYERS, MAX_REPLAY_FRAMES, MAX_WIRE_BYTES, MIN_WIRE_BYTES, REPLAY_MAGIC,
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

    fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    fn next_u8(&mut self) -> u8 {
        (self.next_u64() >> 56) as u8
    }
}

fn baseline_log() -> ReplayLog {
    let init_sha = hash_bytes_sha256(b"hostile-seed-state").unwrap();
    let header = ReplayHeader::new(42, 999, 16_666_667, 2, init_sha).unwrap();
    let mut log = ReplayLog::new(header, 16).unwrap();
    let frame0 = ReplayFrame::new(
        0,
        1,
        0xDEAD_BEEF,
        [10; AXIS_COUNT],
        Some(hash_bytes_sha256(b"tick0").unwrap()),
    )
    .unwrap();
    let frame1 = ReplayFrame::new(1, 2, 0x0001, [-50; AXIS_COUNT], None).unwrap();
    log.push_frame(frame0).unwrap();
    log.push_frame(frame1).unwrap();
    log
}

fn seal_payload_with_sha256(payload: &[u8]) -> Vec<u8> {
    let digest = hash_bytes_sha256(payload).unwrap();
    let mut out = Vec::with_capacity(payload.len() + DIGEST_BYTES);
    out.extend_from_slice(payload);
    out.extend_from_slice(&digest);
    out
}

#[test]
fn cwe_345_single_bit_flip_anywhere_in_wire_rejected_atomically() {
    let src = baseline_log();
    let size = src.encoded_size().unwrap();
    let mut wire = vec![0_u8; size];
    let written = encode_replay_into(&src, &mut wire).unwrap();
    assert_eq!(written, size);

    // Pre-populate destination log with sentinel frame to prove atomic preservation on Err.
    let sentinel_header = ReplayHeader::new(777, 1, 8_333_333, 1, [0x55; 32]).unwrap();
    let mut dest = ReplayLog::new(sentinel_header, 16).unwrap();
    let sentinel_frame = ReplayFrame::new(10, 0, 99, [3; AXIS_COUNT], None).unwrap();
    dest.push_frame(sentinel_frame).unwrap();
    let dest_snapshot = dest.clone();

    for byte_idx in 0..written {
        for bit in 0..8_u8 {
            let mut tampered = wire.clone();
            tampered[byte_idx] ^= 1_u8 << bit;
            let err = decode_replay_into(&tampered, &mut dest);
            assert_eq!(
                err,
                Err(ReplayError::ChecksumMismatch),
                "bit flip at byte {byte_idx} bit {bit} must be rejected"
            );
            assert_eq!(dest, dest_snapshot);
        }
    }
}

#[test]
fn cwe_400_bounds_and_resource_exhaustion_rejected() {
    let init_sha = [0x11; 32];
    assert_eq!(
        ReplayHeader::new(1, 1, 0, 1, init_sha),
        Err(ReplayError::InvalidFixedTimestep)
    );
    assert_eq!(
        ReplayHeader::new(1, 1, MAX_FIXED_DT_NS + 1, 1, init_sha),
        Err(ReplayError::InvalidFixedTimestep)
    );
    assert_eq!(
        ReplayHeader::new(1, 1, 1, 0, init_sha),
        Err(ReplayError::InvalidMaxPlayers)
    );
    assert_eq!(
        ReplayHeader::new(1, 1, 1, MAX_PLAYERS + 1, init_sha),
        Err(ReplayError::InvalidMaxPlayers)
    );

    let hdr = ReplayHeader::new(1, 1, 16_666_667, 2, init_sha).unwrap();
    assert_eq!(ReplayLog::new(hdr, 0), Err(ReplayError::InvalidCapacity));
    assert_eq!(
        ReplayLog::new(hdr, MAX_REPLAY_FRAMES + 1),
        Err(ReplayError::InvalidCapacity)
    );

    // LogFull leaves log untouched
    let mut small_log = ReplayLog::new(hdr, 1).unwrap();
    let f0 = ReplayFrame::new(0, 0, 0, [0; AXIS_COUNT], None).unwrap();
    let f1 = ReplayFrame::new(1, 0, 0, [0; AXIS_COUNT], None).unwrap();
    small_log.push_frame(f0).unwrap();
    let snap = small_log.clone();
    assert_eq!(small_log.push_frame(f1), Err(ReplayError::LogFull));
    assert_eq!(small_log, snap);

    // Oversized wire > MAX_WIRE_BYTES rejected before hashing/decoding
    let oversized_wire = vec![0_u8; MAX_WIRE_BYTES + 1];
    assert_eq!(
        decode_replay_into(&oversized_wire, &mut small_log),
        Err(ReplayError::PayloadTooLarge)
    );
    assert_eq!(small_log, snap);

    // encode_replay_into when payload exceeds MAX_WIRE_BYTES (65_536 frames * 85 bytes > 4 MiB)
    let mut huge_log = ReplayLog::new(hdr, MAX_REPLAY_FRAMES).unwrap();
    for tick in 0..MAX_REPLAY_FRAMES as u64 {
        huge_log
            .push_frame(ReplayFrame::new(tick, 0, 0, [0; AXIS_COUNT], Some([0xAB; 32])).unwrap())
            .unwrap();
    }
    let mut dummy_out = [0xCC_u8; 128];
    assert_eq!(huge_log.encoded_size(), Err(ReplayError::PayloadTooLarge));
    assert_eq!(
        encode_replay_into(&huge_log, &mut dummy_out),
        Err(ReplayError::PayloadTooLarge)
    );
    assert!(dummy_out.iter().all(|&b| b == 0xCC));

    // Undersized output slice leaves out untouched
    let log = baseline_log();
    let mut tiny_out = [0x5A_u8; MIN_WIRE_BYTES];
    assert_eq!(
        encode_replay_into(&log, &mut tiny_out),
        Err(ReplayError::BufferTooSmall)
    );
    assert!(tiny_out.iter().all(|&b| b == 0x5A));

    // CheckpointStore CWE-400 bounds
    assert_eq!(
        CheckpointStore::new(0, 64),
        Err(ReplayError::InvalidCapacity)
    );
    assert_eq!(
        CheckpointStore::new(MAX_CHECKPOINTS + 1, 64),
        Err(ReplayError::InvalidCapacity)
    );
    assert_eq!(
        CheckpointStore::new(4, 0),
        Err(ReplayError::InvalidCapacity)
    );
    assert_eq!(
        CheckpointStore::new(4, MAX_CHECKPOINT_BYTES + 1),
        Err(ReplayError::InvalidCapacity)
    );

    let mut ckpt = CheckpointStore::new(2, 16).unwrap();
    assert_eq!(
        ckpt.save_checkpoint(1, &[0_u8; 17]),
        Err(ReplayError::CheckpointTooLarge)
    );
    assert!(ckpt.is_empty());
}

#[test]
fn cwe_20_authenticated_structural_failures_and_atomic_preservation() {
    let src = baseline_log();
    let size = src.encoded_size().unwrap();
    let mut wire = vec![0_u8; size];
    encode_replay_into(&src, &mut wire).unwrap();
    let payload = &wire[..size - DIGEST_BYTES];

    let sentinel_header = ReplayHeader::new(88, 2, 1000, 1, [0x22; 32]).unwrap();
    let mut dest = ReplayLog::new(sentinel_header, 16).unwrap();
    let dest_snap = dest.clone();

    // 1. Bad magic (with valid SHA-256)
    let mut bad_magic = payload.to_vec();
    bad_magic[0] = b'X';
    assert_eq!(
        decode_replay_into(&seal_payload_with_sha256(&bad_magic), &mut dest),
        Err(ReplayError::InvalidMagic)
    );
    assert_eq!(dest, dest_snap);

    // 2. Bad version
    let mut bad_ver = payload.to_vec();
    bad_ver[4..6].copy_from_slice(&2_u16.to_le_bytes());
    assert_eq!(
        decode_replay_into(&seal_payload_with_sha256(&bad_ver), &mut dest),
        Err(ReplayError::UnsupportedVersion)
    );
    assert_eq!(dest, dest_snap);

    // 3. Truncated wire (< MIN_WIRE_BYTES)
    assert_eq!(
        decode_replay_into(&wire[..MIN_WIRE_BYTES - 1], &mut dest),
        Err(ReplayError::TruncatedInput)
    );
    assert_eq!(dest, dest_snap);

    // 4. Truncated payload (with valid SHA-256 over truncated payload)
    let trunc_payload = &payload[..payload.len() - 5];
    assert_eq!(
        decode_replay_into(&seal_payload_with_sha256(trunc_payload), &mut dest),
        Err(ReplayError::TruncatedInput)
    );
    assert_eq!(dest, dest_snap);

    // 5. Trailing garbage (with valid SHA-256)
    let mut trailing = payload.to_vec();
    trailing.push(0x99);
    assert_eq!(
        decode_replay_into(&seal_payload_with_sha256(&trailing), &mut dest),
        Err(ReplayError::TrailingBytes)
    );
    assert_eq!(dest, dest_snap);

    // 6. Corrupt frame digest tag (2 instead of 0 or 1)
    let mut bad_tag = payload.to_vec();
    let frame0_tag_offset = HEADER_WIRE_BYTES + 20 + AXIS_COUNT * 2;
    bad_tag[frame0_tag_offset] = 2;
    assert_eq!(
        decode_replay_into(&seal_payload_with_sha256(&bad_tag), &mut dest),
        Err(ReplayError::CorruptFrameEncoding)
    );
    assert_eq!(dest, dest_snap);

    // 7. Invalid axis value (i16::MIN == -32768)
    let mut bad_axis = payload.to_vec();
    let frame0_axes_offset = HEADER_WIRE_BYTES + 20;
    bad_axis[frame0_axes_offset..frame0_axes_offset + 2].copy_from_slice(&i16::MIN.to_le_bytes());
    assert_eq!(
        decode_replay_into(&seal_payload_with_sha256(&bad_axis), &mut dest),
        Err(ReplayError::InvalidAxisValue)
    );
    assert_eq!(dest, dest_snap);

    // 8. Non-monotonic tick on wire (frame1 tick < frame0 tick)
    let mut non_mono = payload.to_vec();
    let frame0_tick_off = HEADER_WIRE_BYTES;
    non_mono[frame0_tick_off..frame0_tick_off + 8].copy_from_slice(&5_u64.to_le_bytes());
    assert_eq!(
        decode_replay_into(&seal_payload_with_sha256(&non_mono), &mut dest),
        Err(ReplayError::NonMonotonicTick)
    );
    assert_eq!(dest, dest_snap);

    // 9. Duplicate (tick, player_id) on wire and in push_frame
    let mut dup = payload.to_vec();
    let frame1_off = HEADER_WIRE_BYTES + BASE_FRAME_WIRE_BYTES + DIGEST_BYTES;
    dup[frame1_off..frame1_off + 8].copy_from_slice(&0_u64.to_le_bytes()); // tick = 0
    dup[frame1_off + 8..frame1_off + 12].copy_from_slice(&1_u32.to_le_bytes()); // player_id = 1
    assert_eq!(
        decode_replay_into(&seal_payload_with_sha256(&dup), &mut dest),
        Err(ReplayError::DuplicateTickPlayer)
    );
    assert_eq!(dest, dest_snap);

    // push_frame enforcement: non-monotonic, duplicate, too many players for tick
    let mut log2 =
        ReplayLog::new(ReplayHeader::new(1, 1, 16_666_667, 2, [0; 32]).unwrap(), 8).unwrap();
    log2.push_frame(ReplayFrame::new(10, 1, 0, [0; AXIS_COUNT], None).unwrap())
        .unwrap();
    assert_eq!(
        log2.push_frame(ReplayFrame::new(9, 1, 0, [0; AXIS_COUNT], None).unwrap()),
        Err(ReplayError::NonMonotonicTick)
    );
    assert_eq!(
        log2.push_frame(ReplayFrame::new(10, 1, 0, [0; AXIS_COUNT], None).unwrap()),
        Err(ReplayError::DuplicateTickPlayer)
    );
    log2.push_frame(ReplayFrame::new(10, 2, 0, [0; AXIS_COUNT], None).unwrap())
        .unwrap();
    assert_eq!(
        log2.push_frame(ReplayFrame::new(10, 3, 0, [0; AXIS_COUNT], None).unwrap()),
        Err(ReplayError::TooManyPlayersForTick)
    );

    // Destination log capacity < frame_count -> LogFull, untouched
    let mut tiny_dest = ReplayLog::new(sentinel_header, 1).unwrap();
    let tiny_snap = tiny_dest.clone();
    assert_eq!(
        decode_replay_into(&wire, &mut tiny_dest),
        Err(ReplayError::LogFull)
    );
    assert_eq!(tiny_dest, tiny_snap);

    // Undersized checkpoint out_buf leaves buffer untouched
    let mut ckpt = CheckpointStore::new(2, 64).unwrap();
    let slot = ckpt.save_checkpoint(5, b"hello-checkpoint").unwrap();
    let mut small_buf = [0xE7_u8; 4];
    assert_eq!(
        ckpt.load_checkpoint_into(slot, &mut small_buf),
        Err(ReplayError::BufferTooSmall)
    );
    assert!(small_buf.iter().all(|&b| b == 0xE7));

    // Checked import & load mismatch
    let bad_sha = [0xFF; 32];
    assert_eq!(
        ckpt.import_checkpoint_checked(6, &bad_sha, b"hello"),
        Err(ReplayError::CheckpointCorrupt)
    );
    assert_eq!(
        ckpt.load_checkpoint_checked_into(slot, &bad_sha, &mut [0_u8; 64]),
        Err(ReplayError::CheckpointCorrupt)
    );
}

#[test]
fn cwe_190_integer_overflow_and_max_boundaries() {
    let header =
        ReplayHeader::new(u32::MAX, u64::MAX, MAX_FIXED_DT_NS, MAX_PLAYERS, [0xAA; 32]).unwrap();
    let mut log = ReplayLog::new(header, 4).unwrap();
    let max_frame =
        ReplayFrame::new(u64::MAX, u32::MAX, u64::MAX, [32_767; AXIS_COUNT], None).unwrap();
    log.push_frame(max_frame).unwrap();

    let mut buf = vec![0_u8; log.encoded_size().unwrap()];
    let n = encode_replay_into(&log, &mut buf).unwrap();

    let mut out = ReplayLog::new(header, 4).unwrap();
    decode_replay_into(&buf[..n], &mut out).unwrap();
    assert_eq!(out.frames(), &[max_frame]);

    // Crafted header claiming u32::MAX frames (with valid SHA-256) must fail cleanly without overflow
    let mut crafted_payload = [0_u8; HEADER_WIRE_BYTES];
    crafted_payload[0..4].copy_from_slice(&REPLAY_MAGIC);
    crafted_payload[4..6].copy_from_slice(&FORMAT_VERSION.to_le_bytes());
    crafted_payload[18..26].copy_from_slice(&1_u64.to_le_bytes());
    crafted_payload[26] = 1;
    crafted_payload[59..63].copy_from_slice(&u32::MAX.to_le_bytes());
    let crafted_wire = seal_payload_with_sha256(&crafted_payload);
    let snap = out.clone();
    assert_eq!(
        decode_replay_into(&crafted_wire, &mut out),
        Err(ReplayError::InvalidCapacity)
    );
    assert_eq!(out, snap);

    // Crafted u64::MAX fixed_dt_ns in header
    let mut max_dt_payload = crafted_payload;
    max_dt_payload[18..26].copy_from_slice(&u64::MAX.to_le_bytes());
    max_dt_payload[59..63].copy_from_slice(&0_u32.to_le_bytes());
    assert_eq!(
        decode_replay_into(&seal_payload_with_sha256(&max_dt_payload), &mut out),
        Err(ReplayError::InvalidFixedTimestep)
    );
    assert_eq!(out, snap);
}

#[test]
fn hostile_fuzz_campaign_2000_cases() {
    let mut rng = SplitMix64(0x4742_4C30_5100_2000);
    let base = baseline_log();
    let base_len = base.encoded_size().unwrap();
    let mut base_wire = vec![0_u8; base_len];
    encode_replay_into(&base, &mut base_wire).unwrap();

    let sentinel_header = ReplayHeader::new(1, 2, 16_666_667, 4, [0x33; 32]).unwrap();
    let mut dest = ReplayLog::new(sentinel_header, 32).unwrap();
    dest.push_frame(ReplayFrame::new(7, 1, 5, [1; AXIS_COUNT], None).unwrap())
        .unwrap();

    let mut ckpt = CheckpointStore::new(8, 128).unwrap();

    for i in 0..2_000_usize {
        // A. Wire fuzzing: mutate valid wire or construct arbitrary checksummed blobs
        let snap = dest.clone();
        match i % 4 {
            0 => {
                // Random truncation or extension
                let mut blob = base_wire.clone();
                let new_len = (rng.next_u32() as usize) % (base_len + 64);
                blob.resize(new_len, rng.next_u8());
                let res = decode_replay_into(&blob, &mut dest);
                if res.is_err() {
                    assert_eq!(dest, snap);
                }
            }
            1 => {
                // Random byte flip without updating checksum -> must fail
                let mut blob = base_wire.clone();
                let idx = (rng.next_u32() as usize) % blob.len();
                let delta = rng.next_u8() | 1;
                blob[idx] ^= delta;
                assert_eq!(
                    decode_replay_into(&blob, &mut dest),
                    Err(ReplayError::ChecksumMismatch)
                );
                assert_eq!(dest, snap);
            }
            2 => {
                // Mutate payload bytes AND recompute SHA-256 -> tests structural validators
                let mut payload = base_wire[..base_len - DIGEST_BYTES].to_vec();
                let mut_count = 1 + (rng.next_u32() as usize) % 4;
                for _ in 0..mut_count {
                    let idx = (rng.next_u32() as usize) % payload.len();
                    payload[idx] ^= rng.next_u8();
                }
                let sealed = seal_payload_with_sha256(&payload);
                let res = decode_replay_into(&sealed, &mut dest);
                if res.is_err() {
                    assert_eq!(dest, snap);
                } else {
                    // Any accepted log must re-encode cleanly
                    let re_len = dest.encoded_size().unwrap();
                    let mut out_wire = vec![0_u8; re_len];
                    assert_eq!(encode_replay_into(&dest, &mut out_wire), Ok(re_len));
                }
            }
            _ => {
                // Completely random byte stream of bounded random length
                let len = (rng.next_u32() as usize) % 512;
                let mut raw = vec![0_u8; len];
                for b in &mut raw {
                    *b = rng.next_u8();
                }
                let res = decode_replay_into(&raw, &mut dest);
                if res.is_err() {
                    assert_eq!(dest, snap);
                }
            }
        }

        // B. Hostile API fuzzing on frames, checkpoints, and desync checks
        let tick = rng.next_u64();
        let pid = rng.next_u32();
        let mut axes = [0_i16; AXIS_COUNT];
        axes[i % AXIS_COUNT] = if i.is_multiple_of(7) {
            i16::MIN
        } else {
            (rng.next_u32() & 0xFFFF) as i16
        };
        let _ = ReplayFrame::new(tick, pid, rng.next_u64(), axes, None);

        let ckpt_len = (rng.next_u32() as usize) % 160;
        let ckpt_payload = vec![rng.next_u8(); ckpt_len];
        let ckpt_res = ckpt.save_checkpoint(tick, &ckpt_payload);
        if ckpt_len > 128 {
            assert_eq!(ckpt_res, Err(ReplayError::CheckpointTooLarge));
        } else {
            let slot = ckpt_res.unwrap();
            let mut small = [0x9E_u8; 8];
            let mut full = [0_u8; 128];
            if ckpt_len > 8 {
                assert_eq!(
                    ckpt.load_checkpoint_into(slot, &mut small),
                    Err(ReplayError::BufferTooSmall)
                );
                assert!(small.iter().all(|&b| b == 0x9E));
            }
            let info = ckpt.load_checkpoint_into(slot, &mut full).unwrap();
            assert_eq!(&full[..info.payload_len], &ckpt_payload[..]);
        }

        let d1 = [rng.next_u8(); 32];
        let mut d2 = d1;
        d2[i % 32] ^= 1;
        assert_eq!(verify_desync(&d1, &d2), Err(ReplayError::DesyncDetected));
    }
}
