//! Conformance and differential test suite for `window-cadence-input` (`UI11b`).

#![forbid(unsafe_code)]

use window_cadence_input::{
    decode_stream_from_bytes, decode_stream_into, encode_stream_into, replay_stream_verify,
    validate_axis_sym, validate_deadzone_milli, validate_max_catchup_ticks, validate_refresh_hz,
    validate_stream_blob_bytes, validate_stream_frame_count, CadenceConfig, CadenceInputError,
    CadenceScheduler, DeadzoneConfig, ElementState, GameInputFrame, GamepadAxisInput,
    InputNormalizer, InputStreamFrame, InputStreamHeader, InputStreamRecorder, ModifiersState,
    RawInputSample, RefreshRate, AXIS_GAMEPAD_LEFT_TRIGGER, AXIS_GAMEPAD_LEFT_X,
    AXIS_GAMEPAD_LEFT_Y, AXIS_GAMEPAD_RIGHT_TRIGGER, AXIS_POINTER_DELTA_X, AXIS_POINTER_POS_X,
    DEFAULT_60HZ_DT_NS, HARD_MAX_CATCHUP_TICKS, MAX_STREAM_FRAMES, NS_PER_SECOND,
    STREAM_FRAME_BYTES, STREAM_HEADER_BYTES, STREAM_TRAILER_BYTES,
};

#[test]
fn warrant_scalar_validators_match_domain_boundaries() {
    assert_eq!(validate_refresh_hz(1), Ok(true));
    assert_eq!(validate_refresh_hz(60), Ok(true));
    assert_eq!(validate_refresh_hz(144), Ok(true));
    assert_eq!(validate_refresh_hz(240), Ok(true));
    assert_eq!(validate_refresh_hz(1000), Ok(true));
    assert_eq!(
        validate_refresh_hz(0),
        Err(CadenceInputError::InvalidRefreshRate)
    );
    assert_eq!(
        validate_refresh_hz(1001),
        Err(CadenceInputError::InvalidRefreshRate)
    );

    assert_eq!(validate_max_catchup_ticks(1), Ok(true));
    assert_eq!(validate_max_catchup_ticks(8), Ok(true));
    assert_eq!(validate_max_catchup_ticks(HARD_MAX_CATCHUP_TICKS), Ok(true));
    assert_eq!(
        validate_max_catchup_ticks(0),
        Err(CadenceInputError::InvalidMaxCatchupTicks)
    );
    assert_eq!(
        validate_max_catchup_ticks(HARD_MAX_CATCHUP_TICKS + 1),
        Err(CadenceInputError::InvalidMaxCatchupTicks)
    );

    assert_eq!(validate_deadzone_milli(0), Ok(true));
    assert_eq!(validate_deadzone_milli(950), Ok(true));
    assert_eq!(
        validate_deadzone_milli(951),
        Err(CadenceInputError::InvalidDeadzone)
    );

    assert_eq!(validate_stream_frame_count(0), Ok(true));
    assert_eq!(validate_stream_frame_count(MAX_STREAM_FRAMES), Ok(true));
    assert_eq!(
        validate_stream_frame_count(MAX_STREAM_FRAMES + 1),
        Err(CadenceInputError::StreamFull)
    );

    assert_eq!(
        validate_stream_blob_bytes(STREAM_HEADER_BYTES + STREAM_TRAILER_BYTES, 0),
        Ok(true)
    );
    assert_eq!(
        validate_stream_blob_bytes(
            STREAM_HEADER_BYTES + 2 * STREAM_FRAME_BYTES + STREAM_TRAILER_BYTES,
            2
        ),
        Ok(true)
    );
    assert_eq!(
        validate_stream_blob_bytes(
            STREAM_HEADER_BYTES + 2 * STREAM_FRAME_BYTES + STREAM_TRAILER_BYTES - 1,
            2
        ),
        Err(CadenceInputError::StreamCorrupt)
    );

    assert_eq!(validate_axis_sym(-32767), Ok(true));
    assert_eq!(validate_axis_sym(32767), Ok(true));
    assert_eq!(
        validate_axis_sym(-32768),
        Err(CadenceInputError::ValueOutOfBounds)
    );
}

#[test]
fn cadence_scheduler_steady_60_120_240_and_144_hz() {
    for rate in [
        RefreshRate::Hz60,
        RefreshRate::Hz120,
        RefreshRate::Hz240,
        RefreshRate::CustomHz(144),
    ] {
        let interval = rate.refresh_interval_ns().unwrap();
        assert_eq!(interval, NS_PER_SECOND / u64::from(rate.refresh_hz()));

        let mut sched = CadenceScheduler::scheduler_new(rate).unwrap();
        let anchor = sched.scheduler_step(1_000_000_000).unwrap();
        assert!(anchor.should_present);
        assert_eq!(anchor.sim_ticks_to_run, 0);

        let mut now = 1_000_000_000_u64;
        for frame in 1..=120 {
            now += interval;
            let out = sched.scheduler_step(now).unwrap();
            assert_eq!(out.sim_ticks_to_run, 1, "frame {frame} at {:?}", rate);
            assert!(out.should_present);
            assert_eq!(out.jitter_ns, 0);
            assert_eq!(out.dropped_frames, 0);
            assert!(!out.spiral_clamped);
        }

        let stats = sched.scheduler_stats();
        assert_eq!(stats.sim_ticks, 120);
        assert_eq!(stats.rendered_frames, 121);
        assert_eq!(stats.dropped_frames, 0);
    }
}

#[test]
fn cadence_vsync_phase_lock_and_60hz_sim_on_240hz_display() {
    // 240 Hz display (4_166_666 ns) running a 60 Hz deterministic simulation (16_666_667 ns).
    let cfg = CadenceConfig::cadence_config_new(
        RefreshRate::Hz240,
        DEFAULT_60HZ_DT_NS,
        8,
        250_000_000,
        200_000,
    )
    .unwrap();
    let mut sched = CadenceScheduler::scheduler_from_config(cfg).unwrap();
    let interval_240 = RefreshRate::Hz240.refresh_interval_ns().unwrap();

    let mut now = 10_000_000_000_u64;
    let _ = sched.scheduler_step(now).unwrap();

    // Introduce small ±50 us OS scheduling jitter within 200 us vsync phase-lock tolerance.
    let mut total_ticks = 0_u32;
    for i in 0..8_u64 {
        let jitter = if i % 2 == 0 { 50_000 } else { 0 };
        now += interval_240 + jitter;
        let out = sched.scheduler_step(now).unwrap();
        assert_eq!(out.effective_delta_ns, interval_240);
        assert_eq!(out.jitter_ns, jitter);
        assert!(out.should_present);
        total_ticks += out.sim_ticks_to_run;
    }
    assert_eq!(total_ticks, 1);

    // Dynamic refresh switch from 240 Hz -> 120 Hz.
    sched.scheduler_set_refresh(RefreshRate::Hz120).unwrap();
    assert_eq!(sched.scheduler_config().refresh_rate, RefreshRate::Hz120);
    sched.scheduler_reset().unwrap();
    assert_eq!(sched.scheduler_stats().sim_ticks, 0);
    assert_eq!(sched.scheduler_last_timestamp_ns(), None);
}

#[test]
fn deadzone_normalization_axial_radial_and_curve() {
    let dz = DeadzoneConfig::deadzone_new(0.20, 0.10, 0.0).unwrap();
    // Inside axial deadzone.
    assert_eq!(dz.deadzone_apply_axis(0.05).unwrap(), 0.0);
    assert_eq!(dz.deadzone_apply_axis(-0.10).unwrap(), 0.0);
    // Full deflection preserves unit endpoints.
    assert_eq!(dz.deadzone_apply_axis(1.0).unwrap(), 1.0);
    assert_eq!(dz.deadzone_apply_axis(-1.0).unwrap(), -1.0);

    // Inside radial deadzone of 2D stick.
    assert_eq!(dz.deadzone_apply_stick(0.20, 0.20).unwrap(), (0.0, 0.0));
    // Diagonal corner (1.0, 1.0) gets normalized to unit circle magnitude ~ 1.0.
    let (dx, dy) = dz.deadzone_apply_stick(1.0, 1.0).unwrap();
    let mag_sq = dx * dx + dy * dy;
    assert!((mag_sq - 1.0).abs() < 1e-12);

    // Cubic response curve (sensitivity_curve = 1.0) stays monotonic and <= linear at midpoint.
    let linear = DeadzoneConfig::deadzone_new(0.0, 0.0, 0.0).unwrap();
    let cubic = DeadzoneConfig::deadzone_new(0.0, 0.0, 1.0).unwrap();
    let mid_lin = linear.deadzone_apply_axis(0.5).unwrap();
    let mid_cub = cubic.deadzone_apply_axis(0.5).unwrap();
    assert!((mid_lin - 0.5).abs() < 1e-12);
    assert!((mid_cub - 0.125).abs() < 1e-12);
}

#[test]
fn input_normalizer_sub_ms_tap_pointer_and_gamepad_integration() {
    let dz = DeadzoneConfig::deadzone_new(0.15, 0.05, 0.25).unwrap();
    let mut norm = InputNormalizer::normalizer_new(0, dz).unwrap();
    norm.normalizer_bind_scancode(0x39, 50).unwrap(); // Space -> slot 50
    norm.normalizer_set_pointer_scales(1000.0, 100.0).unwrap();

    let samples = [
        // Intra-tick press + release on slot 50 at sub-ms cadence!
        RawInputSample::sample_keyboard(
            100_000,
            0,
            0x39,
            ElementState::Pressed,
            ModifiersState::default(),
        ),
        RawInputSample::sample_keyboard(
            350_000,
            0,
            0x39,
            ElementState::Released,
            ModifiersState::default(),
        ),
        // Pointer motion + primary button (bit 0 -> slot 32).
        RawInputSample::sample_pointer(500_000, 0, 500.0, -250.0, 50.0, 0.0, 0b01),
        // Gamepad with i16::MIN (-32768) safely quantized to symmetric -32767.
        RawInputSample::sample_gamepad(
            750_000,
            0,
            0,
            true,
            0b101,
            GamepadAxisInput::I16 {
                left_x: i16::MIN,
                left_y: 0,
                right_x: 16384,
                right_y: -16384,
                left_trigger: 32767,
                right_trigger: i16::MIN,
            },
        ),
    ];

    let frame = norm.normalizer_process_batch(1, &samples).unwrap();
    assert_eq!(frame.tick, 1);
    assert_eq!(frame.player, 0);
    assert_eq!(frame.event_ns, 750_000);
    // Slot 50 tapped: both pressed and released edges set, held bit clear.
    assert_ne!(frame.pressed_buttons & (1_u64 << 50), 0);
    assert_ne!(frame.released_buttons & (1_u64 << 50), 0);
    assert_eq!(frame.held_buttons & (1_u64 << 50), 0);
    // Pointer button 0 (slot 32) and gamepad buttons 0 & 2 held.
    assert_ne!(frame.held_buttons & (1_u64 << 32), 0);
    assert_ne!(frame.held_buttons & 0b101, 0);
    // Symmetric quantized axes.
    assert_eq!(frame.axes[usize::from(AXIS_GAMEPAD_LEFT_X)], -32767);
    assert_eq!(frame.axes[usize::from(AXIS_GAMEPAD_LEFT_Y)], 0);
    assert_eq!(frame.axes[usize::from(AXIS_GAMEPAD_LEFT_TRIGGER)], 32767);
    assert_eq!(frame.axes[usize::from(AXIS_GAMEPAD_RIGHT_TRIGGER)], -32767);
    assert_eq!(frame.axes[usize::from(AXIS_POINTER_POS_X)], 16384);
    assert_eq!(frame.axes[usize::from(AXIS_POINTER_DELTA_X)], 16384);

    // Converts cleanly to game_input_frame::ActionFrame.
    let action = frame.game_frame_to_action();
    assert_eq!(action.player_id.get(), 0);
    assert_eq!(action.axes, frame.axes);

    // Gamepad disconnect clears pad buttons and axes cleanly.
    let disc = [RawInputSample::sample_gamepad(
        900_000,
        0,
        0,
        false,
        0xFFFF_FFFF,
        GamepadAxisInput::F64 {
            left_x: 1.0,
            left_y: 1.0,
            right_x: 1.0,
            right_y: 1.0,
            left_trigger: 1.0,
            right_trigger: 1.0,
        },
    )];
    let frame2 = norm.normalizer_process_batch(2, &disc).unwrap();
    assert_eq!(frame2.held_buttons & 0b101, 0);
    assert_ne!(frame2.released_buttons & 0b101, 0);
    assert_eq!(frame2.axes[usize::from(AXIS_GAMEPAD_LEFT_X)], 0);
    assert_eq!(frame2.axes[usize::from(AXIS_GAMEPAD_LEFT_TRIGGER)], 0);
    // Pointer button 32 persists across gamepad disconnect.
    assert_ne!(frame2.held_buttons & (1_u64 << 32), 0);
}

#[test]
fn stream_recorder_encode_decode_and_replay_bit_exact() {
    let cfg = CadenceConfig::cadence_config_from_refresh(RefreshRate::Hz120).unwrap();
    let dz = DeadzoneConfig::deadzone_default();
    let header = InputStreamHeader::stream_header_new(&cfg, dz, 1).unwrap();
    let mut rec = InputStreamRecorder::stream_recorder_with_capacity(header, 16).unwrap();

    let mut sched = CadenceScheduler::scheduler_from_config(cfg).unwrap();
    let mut norm = InputNormalizer::normalizer_new(1, dz).unwrap();
    norm.normalizer_bind_scancode(0x11, 0).unwrap();

    let interval = RefreshRate::Hz120.refresh_interval_ns().unwrap();
    let mut now = 1_000_000_000_u64;
    let _ = sched.scheduler_step(now).unwrap();

    for tick in 1..=8_u64 {
        now += interval;
        let cad = sched.scheduler_step(now).unwrap();
        let state = if tick % 2 == 1 {
            ElementState::Pressed
        } else {
            ElementState::Released
        };
        let gf = norm
            .normalizer_process_batch(
                tick,
                &[RawInputSample::sample_keyboard(
                    now,
                    1,
                    0x11,
                    state,
                    ModifiersState::default(),
                )],
            )
            .unwrap();
        let entry = InputStreamFrame::stream_frame_new(
            gf,
            cad.sim_ticks_to_run,
            cad.should_present,
            cad.spiral_clamped,
        )
        .unwrap();
        rec.stream_recorder_push(entry).unwrap();
    }

    let expected_bytes = rec.stream_recorder_encoded_len().unwrap();
    let mut buf = vec![0_u8; expected_bytes + 32];
    let written = encode_stream_into(&rec, &mut buf).unwrap();
    assert_eq!(written, expected_bytes);

    // Decode into fresh recorder via decode_stream_from_bytes.
    let decoded = decode_stream_from_bytes(&buf[..written]).unwrap();
    assert_eq!(decoded, rec);
    assert_eq!(
        decoded.stream_recorder_digest_fnv1a().unwrap(),
        rec.stream_recorder_digest_fnv1a().unwrap()
    );

    // Decode into pre-allocated recorder via decode_stream_into.
    let mut rec_pre = InputStreamRecorder::stream_recorder_with_capacity(header, 16).unwrap();
    let count = decode_stream_into(&buf[..written], &mut rec_pre).unwrap();
    assert_eq!(count, 8);
    assert_eq!(rec_pre, rec);

    let rep = replay_stream_verify(&decoded).unwrap();
    assert_eq!(rep.frames_verified, 8);
    assert_eq!(rep.final_tick, 8);
    assert_eq!(rep.final_event_ns, now);

    // Also verify empty stream round-trip.
    let empty = InputStreamRecorder::stream_recorder_with_capacity(header, 4).unwrap();
    let mut ebuf = vec![0_u8; empty.stream_recorder_encoded_len().unwrap()];
    let ew = encode_stream_into(&empty, &mut ebuf).unwrap();
    let edec = decode_stream_from_bytes(&ebuf[..ew]).unwrap();
    assert!(edec.stream_recorder_is_empty());
    let empty_frame = GameInputFrame {
        player: 1,
        tick: 0,
        event_ns: 0,
        held_buttons: 0,
        pressed_buttons: 0,
        released_buttons: 0,
        axes: [0; 16],
    };
    assert_eq!(empty_frame.game_frame_validate(), Ok(()));
}
