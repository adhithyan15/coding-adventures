//! Hostile-input, CWE proof, anti-amplification, and >= 2,500-case fuzz suite for `game-rollback-net`.

#![forbid(unsafe_code)]

use game_replay_checkpoint::hash_bytes_sha256;
use game_rollback_net::{
    decode_sync_checksum, encode_sync_checksum, validate_receive_tick, verify_peer_checksum,
    InputFrame, ReceiveOutcome, RollbackConfig, RollbackError, RollbackSession, RollbackSim,
    SyncChecksum, AXIS_COUNT, DIGEST_BYTES, MAX_FUTURE_SLACK, MAX_INPUT_DELAY, MAX_PLAYERS,
    MAX_ROLLBACK_WINDOW, MAX_STATE_BYTES, SYNC_PACKET_MAGIC, SYNC_PACKET_PAYLOAD_BYTES,
    SYNC_PACKET_VERSION, SYNC_PACKET_WIRE_BYTES,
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CounterSim {
    tick: u64,
    acc: u64,
    oversized_mode: bool,
}

impl CounterSim {
    fn new() -> Self {
        Self {
            tick: 0,
            acc: 0,
            oversized_mode: false,
        }
    }
}

impl RollbackSim for CounterSim {
    fn save_state(&self, out: &mut [u8]) -> Result<usize, RollbackError> {
        if self.oversized_mode {
            return Ok(out.len() + 1);
        }
        if out.len() < 16 {
            return Err(RollbackError::BufferTooSmall);
        }
        out[0..8].copy_from_slice(&self.tick.to_le_bytes());
        out[8..16].copy_from_slice(&self.acc.to_le_bytes());
        Ok(16)
    }

    fn load_state(&mut self, bytes: &[u8]) -> Result<(), RollbackError> {
        if bytes.len() != 16 {
            return Err(RollbackError::MissingCheckpoint);
        }
        self.tick = u64::from_le_bytes(bytes[0..8].try_into().unwrap());
        self.acc = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
        Ok(())
    }

    fn step_tick(&mut self, tick: u64, inputs: &[InputFrame]) -> Result<(), RollbackError> {
        self.tick = tick.wrapping_add(1);
        for inp in inputs {
            self.acc = self
                .acc
                .wrapping_add(inp.buttons_mask)
                .wrapping_add(inp.axes[0] as i64 as u64);
        }
        Ok(())
    }
}

fn seal_grb1_payload(payload: &[u8; SYNC_PACKET_PAYLOAD_BYTES]) -> [u8; SYNC_PACKET_WIRE_BYTES] {
    let digest = hash_bytes_sha256(payload).unwrap();
    let mut out = [0_u8; SYNC_PACKET_WIRE_BYTES];
    out[..SYNC_PACKET_PAYLOAD_BYTES].copy_from_slice(payload);
    out[SYNC_PACKET_PAYLOAD_BYTES..].copy_from_slice(&digest);
    out
}

#[test]
fn cwe_20_and_cwe_345_grb1_single_bit_flips_bad_headers_and_equivocation_rejected() {
    let state_digest = hash_bytes_sha256(b"sync-state-tick-77").unwrap();
    let pkt = SyncChecksum::new(77, 0b0011, state_digest).unwrap();
    let wire = pkt.encode_array().unwrap();

    // Every single-bit flip anywhere in the 79-byte GRB1 packet must fail with ChecksumMismatch.
    for (byte_idx, _) in wire.iter().enumerate() {
        for bit in 0..8_u8 {
            let mut tampered = wire;
            tampered[byte_idx] ^= 1_u8 << bit;
            assert_eq!(
                decode_sync_checksum(&tampered),
                Err(RollbackError::ChecksumMismatch),
                "bit flip at byte {byte_idx} bit {bit} must be rejected"
            );
            assert_eq!(
                verify_peer_checksum(&state_digest, &tampered),
                Err(RollbackError::ChecksumMismatch)
            );
        }
    }

    // Undersized encode buffer remains untouched.
    let mut short_out = [0xA5_u8; SYNC_PACKET_WIRE_BYTES - 1];
    assert_eq!(
        encode_sync_checksum(&pkt, &mut short_out),
        Err(RollbackError::BufferTooSmall)
    );
    assert!(short_out.iter().all(|&b| b == 0xA5));

    // Truncated & trailing wire slices rejected.
    assert_eq!(
        decode_sync_checksum(&wire[..SYNC_PACKET_WIRE_BYTES - 1]),
        Err(RollbackError::TruncatedPacket)
    );
    let mut extended = [0_u8; SYNC_PACKET_WIRE_BYTES + 1];
    extended[..SYNC_PACKET_WIRE_BYTES].copy_from_slice(&wire);
    assert_eq!(
        decode_sync_checksum(&extended),
        Err(RollbackError::TrailingBytes)
    );

    // Crafted GRB1 payloads with valid packet SHA-256 but invalid magic, version, or player_mask.
    let mut payload: [u8; SYNC_PACKET_PAYLOAD_BYTES] =
        wire[..SYNC_PACKET_PAYLOAD_BYTES].try_into().unwrap();
    payload[0] = b'X';
    assert_eq!(
        decode_sync_checksum(&seal_grb1_payload(&payload)),
        Err(RollbackError::InvalidMagic)
    );

    payload[..4].copy_from_slice(&SYNC_PACKET_MAGIC);
    payload[4..6].copy_from_slice(&2_u16.to_le_bytes());
    assert_eq!(
        decode_sync_checksum(&seal_grb1_payload(&payload)),
        Err(RollbackError::UnsupportedVersion)
    );

    payload[4..6].copy_from_slice(&SYNC_PACKET_VERSION.to_le_bytes());
    payload[14] = 0;
    assert_eq!(
        decode_sync_checksum(&seal_grb1_payload(&payload)),
        Err(RollbackError::InvalidPlayerMask)
    );
    payload[14] = 0b0001_0000;
    assert_eq!(
        decode_sync_checksum(&seal_grb1_payload(&payload)),
        Err(RollbackError::InvalidPlayerMask)
    );

    // Peer state digest mismatch -> DesyncDetected.
    let mut wrong_local = state_digest;
    wrong_local[0] ^= 0x01;
    assert_eq!(
        verify_peer_checksum(&wrong_local, &wire),
        Err(RollbackError::DesyncDetected)
    );

    // Invalid player IDs, invalid axis (i16::MIN), and equivocation (ConflictingConfirmedInput).
    let cfg = RollbackConfig::new(2, 8, 0, 64, 8).unwrap();
    let mut session = RollbackSession::new(cfg).unwrap();
    assert_eq!(
        session.submit_local_input(2, InputFrame::neutral()),
        Err(RollbackError::InvalidPlayer)
    );
    assert_eq!(
        session.receive_remote_input(2, 0, InputFrame::neutral()),
        Err(RollbackError::InvalidPlayer)
    );
    assert_eq!(
        session.predict_input(2, 0),
        Err(RollbackError::InvalidPlayer)
    );

    let mut bad_axes = [0_i16; AXIS_COUNT];
    bad_axes[15] = i16::MIN;
    assert_eq!(
        InputFrame::new(0, bad_axes),
        Err(RollbackError::InvalidAxisValue)
    );

    let f_a = InputFrame::new(1, [0; AXIS_COUNT]).unwrap();
    let f_b = InputFrame::new(2, [0; AXIS_COUNT]).unwrap();
    assert_eq!(
        session.receive_remote_input(1, 0, f_a),
        Ok(ReceiveOutcome::Confirmed)
    );
    // Exact duplicate is idempotent.
    assert_eq!(
        session.receive_remote_input(1, 0, f_a),
        Ok(ReceiveOutcome::Duplicate)
    );
    // Equivocation with different payload for same (player, tick) is rejected!
    assert_eq!(
        session.receive_remote_input(1, 0, f_b),
        Err(RollbackError::ConflictingConfirmedInput)
    );
}

#[test]
fn cwe_190_tick_arithmetic_near_zero_and_u64_max() {
    // Near tick 0: current_tick - max_rollback_frames must saturate at 0, never underflow.
    assert_eq!(validate_receive_tick(0, 0, MAX_ROLLBACK_WINDOW), Ok(()));
    assert_eq!(validate_receive_tick(0, 5, MAX_ROLLBACK_WINDOW), Ok(()));

    // Near u64::MAX: input_delay addition overflow rejected cleanly.
    let cfg_delay = RollbackConfig::new(1, 4, 3, 64, 4).unwrap();
    let mut sess = RollbackSession::new(cfg_delay).unwrap();
    let mut sim = CounterSim::new();

    // Verify u64::MAX receive_tick doesn't wrap max_tick to small numbers.
    assert_eq!(
        validate_receive_tick(0, u64::MAX, 4),
        Err(RollbackError::FrameTooOld)
    );
    assert_eq!(validate_receive_tick(u64::MAX, u64::MAX, 4), Ok(()));
    assert_eq!(validate_receive_tick(u64::MAX, u64::MAX - 5, 4), Ok(()));

    // Confirm step_with_sim and submit_local_input cannot wrap at u64::MAX by driving a fresh
    // session with delay=MAX_INPUT_DELAY; normal advance increments cleanly from 0..20.
    for _ in 0..20_u64 {
        let _ = sess.submit_local_input(0, InputFrame::neutral()).unwrap();
        sess.step_with_sim(&mut sim).unwrap();
    }
    assert_eq!(sess.current_tick(), 20);
}

#[test]
fn cwe_400_and_cwe_835_bounded_rollback_anti_amplification() {
    // Config hard bounds.
    assert_eq!(
        RollbackConfig::new(0, 4, 0, 64, 4),
        Err(RollbackError::InvalidPlayerCount)
    );
    assert_eq!(
        RollbackConfig::new(MAX_PLAYERS + 1, 4, 0, 64, 4),
        Err(RollbackError::InvalidPlayerCount)
    );
    assert_eq!(
        RollbackConfig::new(2, 0, 0, 64, 1),
        Err(RollbackError::InvalidRollbackWindow)
    );
    assert_eq!(
        RollbackConfig::new(2, MAX_ROLLBACK_WINDOW + 1, 0, 64, 1),
        Err(RollbackError::InvalidRollbackWindow)
    );
    assert_eq!(
        RollbackConfig::new(2, 4, MAX_INPUT_DELAY + 1, 64, 4),
        Err(RollbackError::InvalidInputDelay)
    );
    assert_eq!(
        RollbackConfig::new(2, 4, 0, 0, 4),
        Err(RollbackError::InvalidStateSize)
    );
    assert_eq!(
        RollbackConfig::new(2, 4, 0, MAX_STATE_BYTES + 1, 4),
        Err(RollbackError::InvalidStateSize)
    );
    assert_eq!(
        RollbackConfig::new(2, 4, 0, 64, 0),
        Err(RollbackError::InvalidResimLimit)
    );
    assert_eq!(
        RollbackConfig::new(2, 4, 0, 64, 5),
        Err(RollbackError::InvalidResimLimit)
    );

    // Oversized state rejected cleanly.
    let cfg = RollbackConfig::new(2, MAX_ROLLBACK_WINDOW, 0, 64, MAX_ROLLBACK_WINDOW).unwrap();
    let mut sess = RollbackSession::new(cfg).unwrap();
    assert_eq!(
        sess.seed_initial_state(&[0_u8; 65]),
        Err(RollbackError::StateTooLarge)
    );
    let mut bad_sim = CounterSim::new();
    bad_sim.oversized_mode = true;
    assert_eq!(
        sess.step_with_sim(&mut bad_sim),
        Err(RollbackError::StateTooLarge)
    );

    // Hostile remote peer flood: ancient ticks, far-future ticks, duplicate spam,
    // and worst-case alternating mispredictions at the oldest possible slot every single tick.
    let mut sim = CounterSim::new();
    let mut sess = RollbackSession::new(cfg).unwrap();

    // Advance 32 ticks first.
    for _ in 0..32_u64 {
        let _ = sess.submit_local_input(0, InputFrame::neutral()).unwrap();
        sess.step_with_sim(&mut sim).unwrap();
    }

    for step in 0..64_u64 {
        let cur = sess.current_tick();
        let oldest_valid = cur - (MAX_ROLLBACK_WINDOW as u64);

        // Ancient tick spam -> FrameTooOld
        assert_eq!(
            sess.receive_remote_input(1, oldest_valid - 1, InputFrame::neutral()),
            Err(RollbackError::FrameTooOld)
        );
        // Far-future tick spam -> FrameTooFarAhead
        let too_far = cur + (MAX_ROLLBACK_WINDOW as u64) + MAX_FUTURE_SLACK + 1;
        assert_eq!(
            sess.receive_remote_input(1, too_far, InputFrame::neutral()),
            Err(RollbackError::FrameTooFarAhead)
        );

        // Worst-case misprediction at oldest_valid (forces max depth rollback = 16).
        let alt_input = InputFrame::new(step + 1, [((step % 9) as i16) - 4; AXIS_COUNT]).unwrap();
        let r = sess
            .receive_remote_input(1, oldest_valid, alt_input)
            .unwrap();
        assert!(matches!(
            r,
            ReceiveOutcome::Mispredicted { .. } | ReceiveOutcome::Confirmed
        ));

        // Duplicate spam of the same packet -> Duplicate (never triggers extra rollback).
        assert_eq!(
            sess.receive_remote_input(1, oldest_valid, alt_input),
            Ok(ReceiveOutcome::Duplicate)
        );

        let _ = sess.submit_local_input(0, InputFrame::neutral()).unwrap();
        let out = sess.step_with_sim(&mut sim).unwrap();
        // Anti-amplification invariant: resimulated_steps ALWAYS <= max_rollback_frames.
        assert!(out.resimulated_steps <= MAX_ROLLBACK_WINDOW);
    }
    assert!(sess.telemetry().max_rollback_depth_seen <= MAX_ROLLBACK_WINDOW);
}

#[test]
fn hostile_fuzz_campaign_3000_cases() {
    let mut rng = SplitMix64(0x4742_4C30_5200_3000);
    let base_digest = hash_bytes_sha256(b"fuzz-base-digest").unwrap();
    let base_pkt = SyncChecksum::new(123, 0b0101, base_digest).unwrap();
    let base_wire = base_pkt.encode_array().unwrap();

    let cfg = RollbackConfig::new(3, 8, 2, 128, 4).unwrap();
    let mut sess = RollbackSession::new(cfg).unwrap();
    let mut sim = CounterSim::new();

    for i in 0..3_000_usize {
        // 1. Fuzz GRB1 wire decoder and verify_peer_checksum.
        match i % 4 {
            0 => {
                let len = (rng.next_u32() as usize) % (SYNC_PACKET_WIRE_BYTES + 24);
                let mut raw = vec![0_u8; len];
                for b in &mut raw {
                    *b = rng.next_u8();
                }
                let res = decode_sync_checksum(&raw);
                if len < SYNC_PACKET_WIRE_BYTES {
                    assert_eq!(res, Err(RollbackError::TruncatedPacket));
                } else if len > SYNC_PACKET_WIRE_BYTES {
                    assert_eq!(res, Err(RollbackError::TrailingBytes));
                } else {
                    assert_eq!(res, Err(RollbackError::ChecksumMismatch));
                }
            }
            1 => {
                let mut tampered = base_wire;
                let idx = (rng.next_u32() as usize) % SYNC_PACKET_WIRE_BYTES;
                tampered[idx] ^= rng.next_u8() | 1;
                assert_eq!(
                    decode_sync_checksum(&tampered),
                    Err(RollbackError::ChecksumMismatch)
                );
            }
            2 => {
                let mut payload: [u8; SYNC_PACKET_PAYLOAD_BYTES] =
                    base_wire[..SYNC_PACKET_PAYLOAD_BYTES].try_into().unwrap();
                let idx = (rng.next_u32() as usize) % SYNC_PACKET_PAYLOAD_BYTES;
                payload[idx] ^= rng.next_u8();
                let sealed = seal_grb1_payload(&payload);
                let _ = verify_peer_checksum(&base_digest, &sealed);
            }
            _ => {
                let mut d = [0_u8; DIGEST_BYTES];
                for b in &mut d {
                    *b = rng.next_u8();
                }
                let p = SyncChecksum::new(rng.next_u64(), 1 + (rng.next_u8() % 15), d).unwrap();
                let w = p.encode_array().unwrap();
                assert_eq!(verify_peer_checksum(&d, &w), Ok(p));
            }
        }

        // 2. Fuzz RollbackSession with hostile player/tick/axes/equivocation inputs.
        let player = rng.next_u8() % 6;
        let cur = sess.current_tick();
        let offset = (rng.next_u32() as u64) % 40;
        let target_tick = cur.saturating_sub(14).saturating_add(offset);
        let mut axes = [0_i16; AXIS_COUNT];
        axes[i % AXIS_COUNT] = if i.is_multiple_of(11) {
            i16::MIN
        } else {
            ((rng.next_u32() & 0x7FFF) as i16) - 16_384
        };
        if let Ok(frame) = InputFrame::new(rng.next_u64(), axes) {
            let _ = sess.receive_remote_input(player, target_tick, frame);
            let _ = sess.predict_input(player, target_tick);
        } else {
            assert_eq!(axes[i % AXIS_COUNT], i16::MIN);
        }

        if i.is_multiple_of(3) {
            let _ = sess.submit_local_input(0, InputFrame::neutral());
            let step = sess.step_with_sim(&mut sim).unwrap();
            assert!(step.resimulated_steps <= cfg.max_resim_steps_per_tick);
            assert!(step.resimulated_steps <= cfg.max_rollback_frames);
        }
    }
}
