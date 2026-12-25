//! Conformance and end-to-end deterministic rollback tests for `game-rollback-net` (`GBL-052`).

#![forbid(unsafe_code)]

use game_input_frame::{
    reduce_frame, ActionChange, AxisActionId, ButtonActionId, InputState, PlayerId,
};
use game_replay_checkpoint::hash_bytes_sha256;
use game_rollback_net::{
    decode_sync_checksum, encode_sync_checksum, validate_input_delay, validate_player_count,
    validate_player_mask, validate_receive_tick, validate_resim_limit, validate_rollback_window,
    validate_state_size, validate_sync_packet_len, verify_peer_checksum, InputFrame,
    ReceiveOutcome, RollbackAction, RollbackConfig, RollbackError, RollbackSession, RollbackSim,
    AXIS_COUNT, MAX_FUTURE_SLACK, MAX_INPUT_DELAY, MAX_PLAYERS, MAX_ROLLBACK_WINDOW,
    MAX_STATE_BYTES, MIN_AXIS_VALUE, SYNC_PACKET_WIRE_BYTES,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TwoPlayerArenaSim {
    tick: u64,
    pos_x: [i64; 2],
    vel_x: [i64; 2],
    score: [u64; 2],
}

impl TwoPlayerArenaSim {
    fn new() -> Self {
        Self {
            tick: 0,
            pos_x: [0, 100],
            vel_x: [0, 0],
            score: [0, 0],
        }
    }

    fn digest(&self) -> [u8; 32] {
        let mut buf = [0_u8; 56];
        let _ = self.save_state(&mut buf).unwrap();
        hash_bytes_sha256(&buf).unwrap()
    }
}

impl RollbackSim for TwoPlayerArenaSim {
    fn save_state(&self, out: &mut [u8]) -> Result<usize, RollbackError> {
        if out.len() < 56 {
            return Err(RollbackError::BufferTooSmall);
        }
        out[0..8].copy_from_slice(&self.tick.to_le_bytes());
        out[8..16].copy_from_slice(&self.pos_x[0].to_le_bytes());
        out[16..24].copy_from_slice(&self.pos_x[1].to_le_bytes());
        out[24..32].copy_from_slice(&self.vel_x[0].to_le_bytes());
        out[32..40].copy_from_slice(&self.vel_x[1].to_le_bytes());
        out[40..48].copy_from_slice(&self.score[0].to_le_bytes());
        out[48..56].copy_from_slice(&self.score[1].to_le_bytes());
        Ok(56)
    }

    fn load_state(&mut self, bytes: &[u8]) -> Result<(), RollbackError> {
        if bytes.len() != 56 {
            return Err(RollbackError::MissingCheckpoint);
        }
        self.tick = u64::from_le_bytes(bytes[0..8].try_into().unwrap());
        self.pos_x[0] = i64::from_le_bytes(bytes[8..16].try_into().unwrap());
        self.pos_x[1] = i64::from_le_bytes(bytes[16..24].try_into().unwrap());
        self.vel_x[0] = i64::from_le_bytes(bytes[24..32].try_into().unwrap());
        self.vel_x[1] = i64::from_le_bytes(bytes[32..40].try_into().unwrap());
        self.score[0] = u64::from_le_bytes(bytes[40..48].try_into().unwrap());
        self.score[1] = u64::from_le_bytes(bytes[48..56].try_into().unwrap());
        Ok(())
    }

    fn step_tick(&mut self, tick: u64, inputs: &[InputFrame]) -> Result<(), RollbackError> {
        assert_eq!(self.tick, tick);
        for (p, input) in inputs.iter().enumerate() {
            let accel = i64::from(input.axes[0]);
            self.vel_x[p] = self.vel_x[p].saturating_add(accel);
            self.pos_x[p] = self.pos_x[p].saturating_add(self.vel_x[p]);
            if (input.buttons_mask & 1) != 0 {
                self.score[p] = self.score[p].saturating_add(1);
            }
        }
        self.tick = tick + 1;
        Ok(())
    }
}

fn input_with(buttons: u64, axis0: i16) -> InputFrame {
    let mut axes = [0_i16; AXIS_COUNT];
    axes[0] = axis0;
    InputFrame::new(buttons, axes).unwrap()
}

#[test]
fn warrant_validators_match_boundary_contracts() {
    assert_eq!(validate_player_count(1), Ok(()));
    assert_eq!(validate_player_count(MAX_PLAYERS), Ok(()));
    assert_eq!(
        validate_player_count(0),
        Err(RollbackError::InvalidPlayerCount)
    );
    assert_eq!(
        validate_player_count(MAX_PLAYERS + 1),
        Err(RollbackError::InvalidPlayerCount)
    );

    assert_eq!(validate_rollback_window(1), Ok(()));
    assert_eq!(validate_rollback_window(MAX_ROLLBACK_WINDOW), Ok(()));
    assert_eq!(
        validate_rollback_window(0),
        Err(RollbackError::InvalidRollbackWindow)
    );
    assert_eq!(
        validate_rollback_window(MAX_ROLLBACK_WINDOW + 1),
        Err(RollbackError::InvalidRollbackWindow)
    );

    assert_eq!(validate_input_delay(0), Ok(()));
    assert_eq!(validate_input_delay(MAX_INPUT_DELAY), Ok(()));
    assert_eq!(
        validate_input_delay(MAX_INPUT_DELAY + 1),
        Err(RollbackError::InvalidInputDelay)
    );

    assert_eq!(validate_state_size(1), Ok(()));
    assert_eq!(validate_state_size(MAX_STATE_BYTES), Ok(()));
    assert_eq!(validate_state_size(0), Err(RollbackError::InvalidStateSize));
    assert_eq!(
        validate_state_size(MAX_STATE_BYTES + 1),
        Err(RollbackError::InvalidStateSize)
    );

    assert_eq!(validate_resim_limit(1, 1), Ok(()));
    assert_eq!(validate_resim_limit(8, 16), Ok(()));
    assert_eq!(
        validate_resim_limit(0, 8),
        Err(RollbackError::InvalidResimLimit)
    );
    assert_eq!(
        validate_resim_limit(9, 8),
        Err(RollbackError::InvalidResimLimit)
    );

    assert_eq!(validate_receive_tick(0, 5, 16), Ok(()));
    assert_eq!(validate_receive_tick(4, 20, 16), Ok(()));
    assert_eq!(
        validate_receive_tick(3, 20, 16),
        Err(RollbackError::FrameTooOld)
    );
    assert_eq!(
        validate_receive_tick(20 + 16 + MAX_FUTURE_SLACK, 20, 16),
        Ok(())
    );
    assert_eq!(
        validate_receive_tick(20 + 16 + MAX_FUTURE_SLACK + 1, 20, 16),
        Err(RollbackError::FrameTooFarAhead)
    );

    assert_eq!(validate_player_mask(1), Ok(()));
    assert_eq!(validate_player_mask(0b1111), Ok(()));
    assert_eq!(
        validate_player_mask(0),
        Err(RollbackError::InvalidPlayerMask)
    );
    assert_eq!(
        validate_player_mask(0b1_0000),
        Err(RollbackError::InvalidPlayerMask)
    );

    assert_eq!(validate_sync_packet_len(SYNC_PACKET_WIRE_BYTES), Ok(()));
    assert_eq!(
        validate_sync_packet_len(SYNC_PACKET_WIRE_BYTES - 1),
        Err(RollbackError::TruncatedPacket)
    );
    assert_eq!(
        validate_sync_packet_len(SYNC_PACKET_WIRE_BYTES + 1),
        Err(RollbackError::TrailingBytes)
    );
}

#[test]
fn input_frame_integrates_with_game_input_frame_and_replay_checkpoint() {
    let state = InputState {
        player_id: PlayerId::new(1),
        held_buttons: 0,
        axes: [0; AXIS_COUNT],
    };
    let changes = [
        ActionChange::Button {
            action_id: ButtonActionId::new(2),
            down: true,
        },
        ActionChange::Axis {
            action_id: AxisActionId::new(0),
            value: MIN_AXIS_VALUE,
        },
    ];
    let action_frame = reduce_frame(&state, 12, &changes).unwrap();
    let input_frame = InputFrame::from_action_frame(&action_frame).unwrap();
    assert_eq!(input_frame.buttons_mask, 1_u64 << 2);
    assert_eq!(input_frame.axes[0], MIN_AXIS_VALUE);

    let digest = hash_bytes_sha256(b"tick-12").unwrap();
    let replay_frame = input_frame.to_replay_frame(12, 1, Some(digest)).unwrap();
    let back = InputFrame::from_replay_frame(&replay_frame).unwrap();
    assert_eq!(back, input_frame);

    let restored_action = back
        .to_action_frame(
            PlayerId::new(1),
            12,
            action_frame.pressed_buttons,
            action_frame.released_buttons,
        )
        .unwrap();
    assert_eq!(restored_action, action_frame);
}

#[test]
fn repeat_last_confirmed_prediction_across_window_and_eviction() {
    let cfg = RollbackConfig::new(2, 4, 0, 256, 4).unwrap();
    let mut session = RollbackSession::new(cfg).unwrap();
    let mut sim = TwoPlayerArenaSim::new();

    // Before any confirmation, prediction is neutral.
    assert_eq!(session.predict_input(1, 0).unwrap(), InputFrame::neutral());

    let f0 = input_with(0x1, 25);
    assert_eq!(
        session.receive_remote_input(1, 0, f0).unwrap(),
        ReceiveOutcome::Confirmed
    );
    // Unconfirmed ticks 1..5 predict f0, and future tick 3 confirmed doesn't pollute tick 1.
    let f3 = input_with(0x2, -10);
    assert_eq!(
        session.receive_remote_input(1, 3, f3).unwrap(),
        ReceiveOutcome::Confirmed
    );
    assert_eq!(session.predict_input(1, 1).unwrap(), f0);
    assert_eq!(session.predict_input(1, 2).unwrap(), f0);
    assert_eq!(session.predict_input(1, 3).unwrap(), f3);
    assert_eq!(session.predict_input(1, 4).unwrap(), f3);

    // Confirm ticks 1, 2 with f0 and advance past window so tick 0 evicts into last_confirmed_before_ring.
    for t in 0..8_u64 {
        let _ = session
            .submit_local_input(0, InputFrame::neutral())
            .unwrap();
        if t != 0 && t != 3 {
            let _ = session.receive_remote_input(1, t, f3).unwrap();
        }
        session.step_with_sim(&mut sim).unwrap();
    }
    // Tick 8 is unconfirmed -> still predicts f3.
    assert_eq!(session.predict_input(1, 8).unwrap(), f3);

    // Advance 6 more ticks without any new remote input -> all in-ring remote slots evict,
    // yet prediction still repeats the last evicted confirmed frame.
    for _ in 8..14_u64 {
        let _ = session
            .submit_local_input(0, InputFrame::neutral())
            .unwrap();
        session.step_with_sim(&mut sim).unwrap();
    }
    assert_eq!(session.predict_input(1, 14).unwrap(), f3);
}

#[test]
fn delayed_and_out_of_order_rollback_converges_bit_for_bit_with_ground_truth() {
    let cfg = RollbackConfig::new(2, 16, 0, 256, 16).unwrap();

    let mut truth_session = RollbackSession::new(cfg).unwrap();
    let mut truth_sim = TwoPlayerArenaSim::new();

    let mut net_session = RollbackSession::new(cfg).unwrap();
    let mut net_sim = TwoPlayerArenaSim::new();

    // Pre-generate deterministic input streams for 40 ticks.
    let mut p0_inputs = Vec::new();
    let mut p1_inputs = Vec::new();
    for t in 0..40_u64 {
        p0_inputs.push(input_with(t & 1, ((t as i16) % 7) - 3));
        // Player 1 changes behavior every 5 ticks to induce real mispredictions!
        let btn = if (t / 5).is_multiple_of(2) { 1 } else { 0 };
        let axis = (((t / 5) * 11) % 31) as i16 - 15;
        p1_inputs.push(input_with(btn, axis));
    }

    // Run ground-truth simulation with immediate inputs.
    for t in 0..40_u64 {
        assert_eq!(
            truth_session
                .submit_local_input(0, p0_inputs[t as usize])
                .unwrap(),
            t
        );
        assert_eq!(
            truth_session
                .receive_remote_input(1, t, p1_inputs[t as usize])
                .unwrap(),
            ReceiveOutcome::Confirmed
        );
        truth_session.step_with_sim(&mut truth_sim).unwrap();
    }
    assert_eq!(truth_session.confirmed_tick(), Some(39));

    // Run net_session where player 1's inputs arrive delayed by 4 ticks (and out-of-order).
    let mut next_deliver = 0_usize;
    for t in 0..40_u64 {
        let _ = net_session
            .submit_local_input(0, p0_inputs[t as usize])
            .unwrap();

        // Deliver packets in bursts every 4 ticks, in reverse order within the burst!
        if t >= 4 && t.is_multiple_of(4) {
            let end = (t as usize) - 1;
            for idx in (next_deliver..=end).rev() {
                let _ = net_session
                    .receive_remote_input(1, idx as u64, p1_inputs[idx])
                    .unwrap();
            }
            next_deliver = end + 1;
        }

        let outcome = net_session.step_with_sim(&mut net_sim).unwrap();
        assert!(outcome.resimulated_steps <= cfg.max_rollback_frames);
    }

    // Flush remaining delayed inputs (ticks 35..40) and step one final catch-up if needed.
    for (idx, &inp) in p1_inputs.iter().enumerate().skip(next_deliver) {
        let _ = net_session
            .receive_remote_input(1, idx as u64, inp)
            .unwrap();
    }
    if matches!(
        net_session.plan_resimulation(),
        RollbackAction::RollbackAndResimulate { .. }
    ) {
        // Run tick 40 with neutral inputs on both sessions so both advance to 41 identically.
        let _ = truth_session
            .submit_local_input(0, InputFrame::neutral())
            .unwrap();
        let _ = truth_session
            .receive_remote_input(1, 40, InputFrame::neutral())
            .unwrap();
        truth_session.step_with_sim(&mut truth_sim).unwrap();

        let _ = net_session
            .submit_local_input(0, InputFrame::neutral())
            .unwrap();
        let _ = net_session
            .receive_remote_input(1, 40, InputFrame::neutral())
            .unwrap();
        net_session.step_with_sim(&mut net_sim).unwrap();
    }

    assert_eq!(net_sim, truth_sim);
    assert!(net_session.telemetry().rollback_count > 0);
    assert!(net_session.telemetry().resimulated_frames_total > 0);
    assert!(net_session.telemetry().max_rollback_depth_seen <= 16);

    // Cross-check GRB1 sync checksum packet round-trip and verification.
    let truth_pkt = truth_session.build_sync_checksum().unwrap();
    let net_pkt = net_session.build_sync_checksum().unwrap();
    assert_eq!(truth_pkt, net_pkt);

    let mut wire = [0_u8; SYNC_PACKET_WIRE_BYTES];
    let n = encode_sync_checksum(&truth_pkt, &mut wire).unwrap();
    assert_eq!(n, SYNC_PACKET_WIRE_BYTES);
    let decoded = decode_sync_checksum(&wire).unwrap();
    assert_eq!(decoded, truth_pkt);

    let verified = verify_peer_checksum(&net_sim.digest(), &wire).unwrap();
    assert_eq!(verified, truth_pkt);
    assert_eq!(
        net_session.verify_session_peer_checksum(&wire).unwrap(),
        truth_pkt
    );
}

#[test]
fn budgeted_multi_step_rollback_splits_resimulation_within_per_tick_limit() {
    // Allow 12-frame rollback window, but cap resimulation to 4 steps per tick!
    let cfg = RollbackConfig::new(2, 12, 0, 256, 4).unwrap();
    let mut session = RollbackSession::new(cfg).unwrap();
    let mut sim = TwoPlayerArenaSim::new();

    // Advance 10 ticks with player 1 predicted neutral.
    for _ in 0..10_u64 {
        let _ = session.submit_local_input(0, input_with(1, 5)).unwrap();
        session.step_with_sim(&mut sim).unwrap();
    }
    assert_eq!(session.current_tick(), 10);

    // Remote input arrives for tick 0 differing from neutral -> dirty_tick = 0 (depth = 10).
    let outcome = session
        .receive_remote_input(1, 0, input_with(1, 20))
        .unwrap();
    assert_eq!(
        outcome,
        ReceiveOutcome::Mispredicted {
            earliest_dirty_tick: 0
        }
    );

    // Step 1: resimulates 0..4 (4 steps), does NOT advance current_tick yet.
    assert_eq!(
        session.plan_resimulation(),
        RollbackAction::RollbackAndResimulate {
            restore_tick: 0,
            resim_steps: 4,
            will_catch_up: false,
        }
    );
    let s1 = session.step_with_sim(&mut sim).unwrap();
    assert_eq!(s1.resimulated_steps, 4);
    assert!(!s1.advanced);
    assert_eq!(session.current_tick(), 10);
    assert_eq!(session.pending_rollback_tick(), Some(4));

    // Step 2: resimulates 4..8 (4 steps), still catching up.
    let s2 = session.step_with_sim(&mut sim).unwrap();
    assert_eq!(s2.resimulated_steps, 4);
    assert!(!s2.advanced);
    assert_eq!(session.current_tick(), 10);
    assert_eq!(session.pending_rollback_tick(), Some(8));

    // Step 3: resimulates 8..10 (2 steps), catches up and advances tick 10 -> 11!
    let _ = session.submit_local_input(0, input_with(1, 5)).unwrap();
    let s3 = session.step_with_sim(&mut sim).unwrap();
    assert_eq!(s3.resimulated_steps, 2);
    assert!(s3.advanced);
    assert_eq!(s3.simulated_tick, Some(10));
    assert_eq!(session.current_tick(), 11);
    assert_eq!(session.pending_rollback_tick(), None);

    // Verify result matches an un-delayed reference simulation.
    let mut ref_session = RollbackSession::new(cfg).unwrap();
    let mut ref_sim = TwoPlayerArenaSim::new();
    let _ = ref_session
        .receive_remote_input(1, 0, input_with(1, 20))
        .unwrap();
    for _ in 0..11_u64 {
        let _ = ref_session.submit_local_input(0, input_with(1, 5)).unwrap();
        ref_session.step_with_sim(&mut ref_sim).unwrap();
    }
    assert_eq!(sim, ref_sim);
}

#[test]
fn local_input_delay_and_manual_state_machine_loop() {
    let cfg = RollbackConfig::new(2, 8, 2, 256, 8).unwrap();
    let mut session = RollbackSession::new(cfg).unwrap();
    let mut sim = TwoPlayerArenaSim::new();
    let mut state_buf = [0_u8; 256];
    let n = sim.save_state(&mut state_buf).unwrap();
    session.seed_initial_state(&state_buf[..n]).unwrap();

    // At current_tick = 0 with delay = 2, submit_local_input targets tick 2.
    let inp_p0 = input_with(1, 100);
    assert_eq!(session.submit_local_input(0, inp_p0).unwrap(), 2);
    assert_eq!(session.predict_input(0, 0).unwrap(), InputFrame::neutral());
    assert_eq!(session.predict_input(0, 2).unwrap(), inp_p0);

    // Manual Advance loop for ticks 0, 1, 2.
    let mut tick_inputs = [InputFrame::neutral(); 2];
    for expected_tick in 0..3_u64 {
        assert_eq!(
            session.plan_resimulation(),
            RollbackAction::Advance {
                tick: expected_tick
            }
        );
        session
            .resolve_inputs_for_tick(expected_tick, &mut tick_inputs)
            .unwrap();
        sim.step_tick(expected_tick, &tick_inputs).unwrap();
        let bytes_written = sim.save_state(&mut state_buf).unwrap();
        assert_eq!(
            session.advance_frame(&state_buf[..bytes_written]).unwrap(),
            expected_tick + 1
        );
    }

    // Trigger manual rollback at tick 1 -> advance_frame must refuse with PendingRollback!
    let late_p1 = input_with(1, -50);
    assert_eq!(
        session.receive_remote_input(1, 1, late_p1).unwrap(),
        ReceiveOutcome::Mispredicted {
            earliest_dirty_tick: 1
        }
    );
    assert_eq!(
        session.advance_frame(&state_buf[..n]),
        Err(RollbackError::PendingRollback)
    );

    // Manual rollback resolution via load_checkpoint_into + commit_resim_step.
    let action = session.plan_resimulation();
    assert_eq!(
        action,
        RollbackAction::RollbackAndResimulate {
            restore_tick: 1,
            resim_steps: 2,
            will_catch_up: true,
        }
    );
    let (ckpt_len, _) = session.load_checkpoint_into(1, &mut state_buf).unwrap();
    sim.load_state(&state_buf[..ckpt_len]).unwrap();

    for t in 1..3_u64 {
        session
            .resolve_inputs_for_tick(t, &mut tick_inputs)
            .unwrap();
        sim.step_tick(t, &tick_inputs).unwrap();
        let len = sim.save_state(&mut state_buf).unwrap();
        let _ = session.commit_resim_step(t, &state_buf[..len]).unwrap();
    }
    assert_eq!(
        session.plan_resimulation(),
        RollbackAction::Advance { tick: 3 }
    );
}
