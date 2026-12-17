//! Conformance and end-to-end integration tests for `game-replay-checkpoint` (`GBL-051`).

#![forbid(unsafe_code)]

use game_clock::{new_clock, GameClockConfig, DEFAULT_60HZ_DT_NS};
use game_input_frame::{
    reduce_frame, ActionChange, AxisActionId, ButtonActionId, InputState, PlayerId,
};
use game_replay_checkpoint::{
    decode_replay_into, encode_replay_into, hash_bytes_sha256, validate_axis_level,
    validate_checkpoint_config, validate_checkpoint_payload, validate_header_params,
    validate_log_capacity, validate_wire_size, verify_desync, CheckpointStore, ReplayError,
    ReplayFrame, ReplayHeader, ReplayLog, AXIS_COUNT, FORMAT_VERSION, MAX_CHECKPOINTS,
    MAX_CHECKPOINT_BYTES, MAX_FIXED_DT_NS, MAX_PLAYERS, MAX_REPLAY_FRAMES, MAX_WIRE_BYTES,
    MIN_AXIS_VALUE, MIN_WIRE_BYTES, REPLAY_MAGIC,
};

fn sample_header(max_players: u8) -> ReplayHeader {
    let init_sha = hash_bytes_sha256(b"initial-world-state-v1").unwrap();
    ReplayHeader::new(
        0x4742_4C35,
        0xDEAD_BEEF_CAFE_BABE,
        DEFAULT_60HZ_DT_NS,
        max_players,
        init_sha,
    )
    .unwrap()
}

#[test]
fn warrant_validators_match_boundary_contracts() {
    assert_eq!(validate_header_params(FORMAT_VERSION, 1, 1), Ok(()));
    assert_eq!(
        validate_header_params(FORMAT_VERSION, MAX_FIXED_DT_NS, MAX_PLAYERS),
        Ok(())
    );
    assert_eq!(
        validate_header_params(2, DEFAULT_60HZ_DT_NS, 1),
        Err(ReplayError::UnsupportedVersion)
    );
    assert_eq!(
        validate_header_params(1, 0, 1),
        Err(ReplayError::InvalidFixedTimestep)
    );
    assert_eq!(
        validate_header_params(1, MAX_FIXED_DT_NS + 1, 1),
        Err(ReplayError::InvalidFixedTimestep)
    );
    assert_eq!(
        validate_header_params(1, DEFAULT_60HZ_DT_NS, 0),
        Err(ReplayError::InvalidMaxPlayers)
    );
    assert_eq!(
        validate_header_params(1, DEFAULT_60HZ_DT_NS, MAX_PLAYERS + 1),
        Err(ReplayError::InvalidMaxPlayers)
    );

    assert_eq!(validate_log_capacity(1), Ok(()));
    assert_eq!(validate_log_capacity(MAX_REPLAY_FRAMES), Ok(()));
    assert_eq!(validate_log_capacity(0), Err(ReplayError::InvalidCapacity));
    assert_eq!(
        validate_log_capacity(MAX_REPLAY_FRAMES + 1),
        Err(ReplayError::InvalidCapacity)
    );

    assert_eq!(validate_axis_level(MIN_AXIS_VALUE), Ok(()));
    assert_eq!(validate_axis_level(i16::MAX), Ok(()));
    assert_eq!(
        validate_axis_level(i16::MIN),
        Err(ReplayError::InvalidAxisValue)
    );

    assert_eq!(validate_wire_size(MIN_WIRE_BYTES), Ok(()));
    assert_eq!(validate_wire_size(MAX_WIRE_BYTES), Ok(()));
    assert_eq!(
        validate_wire_size(MIN_WIRE_BYTES - 1),
        Err(ReplayError::TruncatedInput)
    );
    assert_eq!(
        validate_wire_size(MAX_WIRE_BYTES + 1),
        Err(ReplayError::PayloadTooLarge)
    );

    assert_eq!(validate_checkpoint_config(1, 1), Ok(()));
    assert_eq!(
        validate_checkpoint_config(MAX_CHECKPOINTS, MAX_CHECKPOINT_BYTES),
        Ok(())
    );
    assert_eq!(
        validate_checkpoint_config(0, 64),
        Err(ReplayError::InvalidCapacity)
    );
    assert_eq!(
        validate_checkpoint_config(MAX_CHECKPOINTS + 1, 64),
        Err(ReplayError::InvalidCapacity)
    );
    assert_eq!(
        validate_checkpoint_config(4, 0),
        Err(ReplayError::InvalidCapacity)
    );
    assert_eq!(
        validate_checkpoint_config(4, MAX_CHECKPOINT_BYTES + 1),
        Err(ReplayError::InvalidCapacity)
    );

    assert_eq!(validate_checkpoint_payload(64, 64), Ok(()));
    assert_eq!(
        validate_checkpoint_payload(65, 64),
        Err(ReplayError::CheckpointTooLarge)
    );
}

#[test]
fn empty_and_multiplayer_replay_encode_decode_roundtrip_bit_exact() {
    let header = sample_header(4);
    assert_eq!(header.magic, REPLAY_MAGIC);
    assert_eq!(header.format_version, FORMAT_VERSION);

    // Empty log round-trip
    let empty_log = ReplayLog::new(header, 16).unwrap();
    let empty_len = empty_log.encoded_size().unwrap();
    assert_eq!(empty_len, MIN_WIRE_BYTES);
    let mut wire = vec![0_u8; 4096];
    let written_empty = encode_replay_into(&empty_log, &mut wire).unwrap();
    assert_eq!(written_empty, MIN_WIRE_BYTES);

    let mut decoded = ReplayLog::new(sample_header(1), 16).unwrap();
    decoded
        .push_frame(ReplayFrame::new(99, 7, 1, [0; AXIS_COUNT], None).unwrap())
        .unwrap();
    decode_replay_into(&wire[..written_empty], &mut decoded).unwrap();
    assert_eq!(decoded.header(), empty_log.header());
    assert!(decoded.is_empty());

    // Multi-player frames with mixed Some/None state digests
    let mut log = ReplayLog::new(header, 32).unwrap();
    let mut axes0 = [0_i16; AXIS_COUNT];
    axes0[0] = -32_767;
    axes0[15] = 32_767;
    let digest0 = hash_bytes_sha256(b"tick-0-state").unwrap();
    let f0 = ReplayFrame::new(0, 10, 0xFFFF_0001_0000_0001, axes0, Some(digest0)).unwrap();
    let f1 = ReplayFrame::new(0, 20, 1_u64 << 63, [42; AXIS_COUNT], None).unwrap();
    let f2 = ReplayFrame::new(1, 10, 0, [-100; AXIS_COUNT], None).unwrap();
    let digest3 = hash_bytes_sha256(b"tick-u64-max-state").unwrap();
    let f3 = ReplayFrame::new(
        u64::MAX,
        u32::MAX,
        0x1234_5678,
        [7; AXIS_COUNT],
        Some(digest3),
    )
    .unwrap();

    log.push_frame(f0).unwrap();
    log.push_frame(f1).unwrap();
    log.push_frame(f2).unwrap();
    log.push_frame(f3).unwrap();

    assert_eq!(log.len(), 4);
    assert_eq!(log.get_frame(0), Some(&f0));
    assert_eq!(log.get_frame(3), Some(&f3));
    assert_eq!(log.get_frame(4), None);

    // Multi-player lookup via frames_for_tick
    assert_eq!(log.frames_for_tick(0), &[f0, f1]);
    assert_eq!(log.frames_for_tick(1), &[f2]);
    assert_eq!(log.frames_for_tick(2), &[]);
    assert_eq!(log.frames_for_tick(u64::MAX), &[f3]);

    // Encode -> decode -> re-encode must be bit-for-bit identical
    let needed = log.encoded_size().unwrap();
    let written = log.encode_replay_into(&mut wire).unwrap();
    assert_eq!(written, needed);

    decode_replay_into(&wire[..written], &mut decoded).unwrap();
    assert_eq!(decoded.header(), log.header());
    assert_eq!(decoded.frames(), log.frames());

    let mut re_wire = vec![0_u8; written];
    let re_written = decoded.encode_replay_into(&mut re_wire).unwrap();
    assert_eq!(re_written, written);
    assert_eq!(&re_wire[..], &wire[..written]);

    // Clear & reset preserves capacity
    decoded.clear_reset();
    assert!(decoded.is_empty());
    assert_eq!(decoded.capacity(), 16);
}

#[test]
fn desync_verification_detects_exact_and_divergent_digests() {
    let expected = hash_bytes_sha256(b"world-tick-100").unwrap();
    let same = hash_bytes_sha256(b"world-tick-100").unwrap();
    let mut diverged = same;
    diverged[31] ^= 0x80;

    assert_eq!(verify_desync(&expected, &same), Ok(()));
    assert_eq!(
        verify_desync(&expected, &diverged),
        Err(ReplayError::DesyncDetected)
    );

    let frame_with = ReplayFrame::new(100, 0, 1, [0; AXIS_COUNT], Some(expected)).unwrap();
    assert_eq!(frame_with.verify_state_digest(&same), Ok(()));
    assert_eq!(
        frame_with.verify_state_digest(&diverged),
        Err(ReplayError::DesyncDetected)
    );

    let frame_without = ReplayFrame::new(100, 0, 1, [0; AXIS_COUNT], None).unwrap();
    assert_eq!(
        frame_without.verify_state_digest(&same),
        Err(ReplayError::MissingStateDigest)
    );
}

#[test]
fn checkpoint_ring_wraparound_seek_truncate_and_clear_reset() {
    let mut store = CheckpointStore::new(4, 128).unwrap();
    assert!(store.is_empty());
    assert_eq!(store.max_slots(), 4);
    assert_eq!(store.max_payload_bytes(), 128);
    assert_eq!(store.latest_at_or_before(100), None);

    // Save 10 checkpoints into a 4-slot ring: ticks 10, 20, ..., 100
    for i in 1_u64..=10 {
        let tick = i * 10;
        let payload = format!("state-at-tick-{tick}");
        let slot = store.save_checkpoint(tick, payload.as_bytes()).unwrap();
        assert_eq!(slot, ((i - 1) as usize) % 4);
    }
    assert_eq!(store.len(), 4);

    // Only ticks 70, 80, 90, 100 remain
    assert_eq!(store.latest_at_or_before(69), None);
    assert_eq!(store.latest_at_or_before(70).unwrap().tick, 70);
    assert_eq!(store.latest_at_or_before(79).unwrap().tick, 70);
    assert_eq!(store.latest_at_or_before(85).unwrap().tick, 80);
    assert_eq!(store.latest_at_or_before(100).unwrap().tick, 100);
    assert_eq!(store.latest_at_or_before(u64::MAX).unwrap().tick, 100);

    // Load latest at or before tick 85 -> tick 80
    let mut out = [0_u8; 128];
    let info = store.load_latest_at_or_before_into(85, &mut out).unwrap();
    assert_eq!(info.tick, 80);
    assert_eq!(&out[..info.payload_len], b"state-at-tick-80");

    // Checked import & load
    let custom_payload = b"rollback-resim-tick-85";
    let custom_sha = hash_bytes_sha256(custom_payload).unwrap();
    let custom_slot = store
        .import_checkpoint_checked(85, &custom_sha, custom_payload)
        .unwrap();
    let loaded = store
        .load_checkpoint_checked_into(custom_slot, &custom_sha, &mut out)
        .unwrap();
    assert_eq!(loaded.tick, 85);
    assert_eq!(&out[..loaded.payload_len], custom_payload);

    // Truncate after tick 80 discards ticks > 80 (90, 100, 85)
    store.truncate_after(80);
    assert_eq!(store.latest_at_or_before(100).unwrap().tick, 80);

    // Clear reset empties ring without reallocating
    store.clear_reset();
    assert!(store.is_empty());
    assert_eq!(store.latest_at_or_before(u64::MAX), None);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct DeterministicSimState {
    pos_x: i64,
    pos_y: i64,
    vel_x: i64,
    vel_y: i64,
    tick: u64,
}

impl DeterministicSimState {
    fn to_bytes(self) -> [u8; 40] {
        let mut buf = [0_u8; 40];
        buf[0..8].copy_from_slice(&self.pos_x.to_le_bytes());
        buf[8..16].copy_from_slice(&self.pos_y.to_le_bytes());
        buf[16..24].copy_from_slice(&self.vel_x.to_le_bytes());
        buf[24..32].copy_from_slice(&self.vel_y.to_le_bytes());
        buf[32..40].copy_from_slice(&self.tick.to_le_bytes());
        buf
    }

    fn from_bytes(bytes: &[u8]) -> Self {
        Self {
            pos_x: i64::from_le_bytes(bytes[0..8].try_into().unwrap()),
            pos_y: i64::from_le_bytes(bytes[8..16].try_into().unwrap()),
            vel_x: i64::from_le_bytes(bytes[16..24].try_into().unwrap()),
            vel_y: i64::from_le_bytes(bytes[24..32].try_into().unwrap()),
            tick: u64::from_le_bytes(bytes[32..40].try_into().unwrap()),
        }
    }

    fn step(&mut self, frame: &ReplayFrame) {
        let accel_x = i64::from(frame.axes[0]);
        let jump_boost = if (frame.buttons_mask & 1) != 0 {
            100
        } else {
            0
        };
        self.vel_x = self.vel_x.saturating_add(accel_x);
        self.vel_y = self.vel_y.saturating_add(jump_boost);
        self.pos_x = self.pos_x.saturating_add(self.vel_x);
        self.pos_y = self.pos_y.saturating_add(self.vel_y);
        self.tick = frame.tick + 1;
    }

    fn sha256(self) -> [u8; 32] {
        hash_bytes_sha256(&self.to_bytes()).unwrap()
    }
}

#[test]
fn end_to_end_integration_with_game_clock_and_game_input_frame() {
    let clock_cfg = GameClockConfig::standard_60hz();
    let mut clock = new_clock(clock_cfg).unwrap();
    let mut sim = DeterministicSimState {
        pos_x: 0,
        pos_y: 0,
        vel_x: 0,
        vel_y: 0,
        tick: 0,
    };

    let header = ReplayHeader::from_clock_config(1, 0x1234, &clock_cfg, 1, sim.sha256()).unwrap();
    let mut log = ReplayLog::new(header, 64).unwrap();
    let mut checkpoints = CheckpointStore::new(8, 64).unwrap();

    let mut input_state = InputState {
        player_id: PlayerId::new(1),
        held_buttons: 0,
        axes: [0; AXIS_COUNT],
    };

    // Simulate 10 render frames (~16.67ms each -> 10 fixed ticks)
    for frame_idx in 0..10_u64 {
        let step_res = clock.advance(DEFAULT_60HZ_DT_NS).unwrap();
        assert_eq!(step_res.steps_to_run, 1);
        let tick = clock.tick_count - 1;

        let changes = [
            ActionChange::Button {
                action_id: ButtonActionId::new(0),
                down: frame_idx.is_multiple_of(2),
            },
            ActionChange::Axis {
                action_id: AxisActionId::new(0),
                value: (frame_idx as i16 + 1) * 50,
            },
        ];
        let action_frame = reduce_frame(&input_state, tick, &changes).unwrap();
        let mut rframe = ReplayFrame::from_action_frame(&action_frame, None).unwrap();
        sim.step(&rframe);
        let digest = sim.sha256();
        rframe.state_digest_sha256 = Some(digest);

        log.push_frame(rframe).unwrap();
        input_state = rframe.to_input_state().unwrap();

        if tick.is_multiple_of(4) {
            checkpoints.save_checkpoint(tick, &sim.to_bytes()).unwrap();
        }
    }

    // Encode replay log, decode into fresh log, replay from checkpoint at tick 4
    let mut wire = vec![0_u8; log.encoded_size().unwrap()];
    let wire_len = encode_replay_into(&log, &mut wire).unwrap();

    let mut replay_log = ReplayLog::new(header, 64).unwrap();
    decode_replay_into(&wire[..wire_len], &mut replay_log).unwrap();

    // Seek checkpoint at or before tick 6 -> tick 4 (state after tick 4 step, so resume from tick 5)
    let mut ckpt_buf = [0_u8; 64];
    let ckpt_info = checkpoints
        .load_latest_at_or_before_into(6, &mut ckpt_buf)
        .unwrap();
    assert_eq!(ckpt_info.tick, 4);
    let mut resumed_sim = DeterministicSimState::from_bytes(&ckpt_buf[..ckpt_info.payload_len]);

    for t in 5..10_u64 {
        let frames = replay_log.frames_for_tick(t);
        assert_eq!(frames.len(), 1);
        resumed_sim.step(&frames[0]);
        let actual_digest = resumed_sim.sha256();
        frames[0].verify_state_digest(&actual_digest).unwrap();
    }

    assert_eq!(resumed_sim, sim);
    verify_desync(&sim.sha256(), &resumed_sim.sha256()).unwrap();
}
