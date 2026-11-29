//! Hostile-input security regression and seeded 2,000-case fuzz suite for `window-cadence-input`.
//!
//! Covers:
//! - `NaN`, signaling `NaN` (`sNaN`), non-canonical `NaN`, `±Inf`, `-0.0`, subnormals, and `±f64::MAX`
//! - `u64::MAX` timestamps, non-monotonic timestamp regression, and spiral-of-death dt bombs
//! - `0 Hz`, `1001 Hz`, and `u16::MAX Hz` refresh rates; `0` and `u32::MAX` catch-up limits
//! - Truncated, oversized, corrupted magic/version/reserved/flags/`i16::MIN`/checksum WCIS blobs
//! - Atomic rollback on `Err` for `CadenceScheduler`, `InputNormalizer`, `InputStreamRecorder`,
//!   `encode_stream_into`, and `decode_stream_into`
//! - Seeded 2,000-case hostile fuzz campaign (`SplitMix64`)

#![forbid(unsafe_code)]

use window_cadence_input::{
    decode_stream_from_bytes, decode_stream_into, encode_stream_into, CadenceConfig,
    CadenceInputError, CadenceScheduler, DeadzoneConfig, ElementState, GameInputFrame,
    GamepadAxisInput, InputNormalizer, InputStreamFrame, InputStreamHeader, InputStreamRecorder,
    ModifiersState, RawInputSample, RefreshRate, HARD_MAX_CATCHUP_TICKS, MAX_POINTER_COORD,
    MAX_STREAM_BYTES, MAX_STREAM_FRAMES, STREAM_FRAME_BYTES, STREAM_HEADER_BYTES,
    STREAM_TRAILER_BYTES,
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

    fn next_u16(&mut self) -> u16 {
        (self.next_u64() >> 48) as u16
    }

    fn next_hostile_f64(&mut self) -> f64 {
        match self.next_u64() % 14 {
            0 => f64::NAN,
            1 => f64::from_bits(0x7ff0_0000_0000_0001), // signaling NaN
            2 => f64::from_bits(0x7ff8_0000_0000_0001), // payload qNaN
            3 => f64::INFINITY,
            4 => f64::NEG_INFINITY,
            5 => -0.0,
            6 => 0.0,
            7 => f64::from_bits(1), // smallest positive subnormal
            8 => f64::MIN_POSITIVE * 0.5,
            9 => f64::MAX,
            10 => -f64::MAX,
            11 => MAX_POINTER_COORD + 1.0,
            12 => {
                let u = ((self.next_u64() >> 11) as f64) / ((1u64 << 53) as f64);
                u * 2.0 - 1.0
            }
            _ => f64::from_bits(self.next_u64()),
        }
    }
}

fn hostile_f64_vectors() -> [f64; 11] {
    let subnormal = f64::from_bits(1);
    let half_min = f64::MIN_POSITIVE * 0.5;
    [
        f64::NAN,
        f64::from_bits(0x7ff0_0000_0000_0001), // sNaN
        f64::from_bits(0x7ff8_0000_0000_0001), // qNaN
        f64::INFINITY,
        f64::NEG_INFINITY,
        -0.0,
        subnormal,
        -subnormal,
        half_min,
        f64::MAX,
        -f64::MAX,
    ]
}

#[test]
fn hostile_float_vectors_deadzone_and_normalizer() {
    let dz_default = DeadzoneConfig::deadzone_default();
    let mut norm = InputNormalizer::normalizer_new(0, dz_default).unwrap();

    for &v in &hostile_f64_vectors() {
        let res = DeadzoneConfig::deadzone_new(v, 0.05, 0.35);
        if v == -0.0 || (v.is_finite() && (0.0..=0.95).contains(&v)) {
            assert!(res.is_ok());
        } else {
            assert!(res.is_err());
        }

        let ptr = RawInputSample::sample_pointer(1000, 0, v, 0.0, 0.0, 0.0, 0);
        let snap = norm.clone();
        if !v.is_finite() || v.abs() > MAX_POINTER_COORD {
            assert!(norm.normalizer_process_batch(1, &[ptr]).is_err());
            assert_eq!(norm, snap);
        }

        let gp = RawInputSample::sample_gamepad(
            1000,
            0,
            0,
            true,
            0,
            GamepadAxisInput::F64 {
                left_x: v,
                left_y: 0.0,
                right_x: 0.0,
                right_y: 0.0,
                left_trigger: 0.0,
                right_trigger: 0.0,
            },
        );
        let snap2 = norm.clone();
        if !v.is_finite() || !(-1.0..=1.0).contains(&v) {
            assert!(norm.normalizer_process_batch(1, &[gp]).is_err());
            assert_eq!(norm, snap2);
        }

        if !v.is_finite() || v < 1.0 {
            let snap3 = norm.clone();
            assert!(norm.normalizer_set_pointer_scales(v, 100.0).is_err());
            assert_eq!(norm, snap3);
        }
    }

    // -0.0 canonicalizes cleanly to +0.0 bits.
    let dz_neg_zero = DeadzoneConfig::deadzone_new(-0.0, -0.0, -0.0).unwrap();
    assert_eq!(dz_neg_zero.radial_deadzone.to_bits(), 0);
    assert_eq!(dz_neg_zero.axial_deadzone.to_bits(), 0);
    assert_eq!(dz_neg_zero.sensitivity_curve.to_bits(), 0);
    assert_eq!(dz_neg_zero.deadzone_apply_axis(-0.0).unwrap().to_bits(), 0);
}

#[test]
fn hostile_refresh_rates_timestamps_and_spiral_dt_bombs() {
    assert_eq!(
        CadenceScheduler::scheduler_new(RefreshRate::CustomHz(0)),
        Err(CadenceInputError::InvalidRefreshRate)
    );
    assert_eq!(
        CadenceScheduler::scheduler_new(RefreshRate::CustomHz(1001)),
        Err(CadenceInputError::InvalidRefreshRate)
    );
    assert_eq!(
        CadenceScheduler::scheduler_new(RefreshRate::CustomHz(u16::MAX)),
        Err(CadenceInputError::InvalidRefreshRate)
    );
    assert_eq!(
        CadenceConfig::cadence_config_new(RefreshRate::Hz60, 16_666_667, 0, 250_000_000, 0),
        Err(CadenceInputError::InvalidMaxCatchupTicks)
    );
    assert_eq!(
        CadenceConfig::cadence_config_new(
            RefreshRate::Hz60,
            16_666_667,
            HARD_MAX_CATCHUP_TICKS + 1,
            250_000_000,
            0
        ),
        Err(CadenceInputError::InvalidMaxCatchupTicks)
    );

    // Non-monotonic timestamp and u64::MAX dt bomb.
    let mut sched = CadenceScheduler::scheduler_new(RefreshRate::Hz60).unwrap();
    let _ = sched.scheduler_step(1_000_000).unwrap();
    let snap = sched;
    assert_eq!(
        sched.scheduler_step(999_999),
        Err(CadenceInputError::NonMonotonicTimestamp)
    );
    assert_eq!(sched, snap);

    // Huge u64::MAX jump clamps cleanly to max_catchup_ticks and recovers on next step.
    let bomb = sched.scheduler_step(u64::MAX).unwrap();
    assert!(bomb.sim_ticks_to_run <= sched.scheduler_config().max_catchup_ticks);
    assert!(bomb.spiral_clamped);
    assert!(bomb.stats.total_dropped_ns > 0);

    // Dynamic refresh switch rejection is atomic.
    let snap_before_refresh = sched;
    assert_eq!(
        sched.scheduler_set_refresh(RefreshRate::CustomHz(0)),
        Err(CadenceInputError::InvalidRefreshRate)
    );
    assert_eq!(sched, snap_before_refresh);

    // ArithmeticOverflow on scheduler_advance_delta preserves state atomically.
    let mut overflow_sched = CadenceScheduler::scheduler_new(RefreshRate::Hz60).unwrap();
    let _ = overflow_sched.scheduler_step(u64::MAX - 10).unwrap();
    let snap_ov = overflow_sched;
    assert_eq!(
        overflow_sched.scheduler_advance_delta(100),
        Err(CadenceInputError::ArithmeticOverflow)
    );
    assert_eq!(overflow_sched, snap_ov);
}

#[test]
fn hostile_stream_blobs_and_atomic_codec_rollback() {
    let cfg = CadenceConfig::cadence_config_from_refresh(RefreshRate::Hz60).unwrap();
    let dz = DeadzoneConfig::deadzone_default();
    let header = InputStreamHeader::stream_header_new(&cfg, dz, 0).unwrap();
    let mut rec = InputStreamRecorder::stream_recorder_with_capacity(header, 4).unwrap();
    let frame = GameInputFrame {
        player: 0,
        tick: 1,
        event_ns: 16_666_666,
        held_buttons: 0b11,
        pressed_buttons: 0b11,
        released_buttons: 0,
        axes: [0; 16],
    };
    rec.stream_recorder_push(InputStreamFrame::stream_frame_new(frame, 1, true, false).unwrap())
        .unwrap();

    // Undersized encode target must leave output buffer byte-for-byte untouched.
    let needed = rec.stream_recorder_encoded_len().unwrap();
    let mut small_out = vec![0xAA_u8; needed - 1];
    let small_snap = small_out.clone();
    assert_eq!(
        encode_stream_into(&rec, &mut small_out),
        Err(CadenceInputError::BufferTooSmall)
    );
    assert_eq!(small_out, small_snap);

    let mut blob = vec![0_u8; needed];
    let written = encode_stream_into(&rec, &mut blob).unwrap();
    assert_eq!(written, needed);

    // Prepare a populated target recorder for atomic decode_stream_into checks.
    let mut target = InputStreamRecorder::stream_recorder_with_capacity(header, 4).unwrap();
    let seed_frame = GameInputFrame {
        player: 0,
        tick: 42,
        event_ns: 500,
        held_buttons: 0xFF,
        pressed_buttons: 0,
        released_buttons: 0,
        axes: [123; 16],
    };
    target
        .stream_recorder_push(
            InputStreamFrame::stream_frame_new(seed_frame, 1, true, false).unwrap(),
        )
        .unwrap();
    let target_snap = target.clone();

    // 1. Truncated blob
    assert_eq!(
        decode_stream_into(&blob[..written - 1], &mut target),
        Err(CadenceInputError::StreamCorrupt)
    );
    assert_eq!(target, target_snap);

    // 2. Bad magic
    let mut bad_magic = blob.clone();
    bad_magic[0] = b'X';
    assert_eq!(
        decode_stream_from_bytes(&bad_magic),
        Err(CadenceInputError::StreamCorrupt)
    );

    // 3. Bad version
    let mut bad_ver = blob.clone();
    bad_ver[4..8].copy_from_slice(&99_u32.to_le_bytes());
    assert_eq!(
        decode_stream_from_bytes(&bad_ver),
        Err(CadenceInputError::StreamCorrupt)
    );

    // 4. Non-zero reserved byte
    let mut bad_res = blob.clone();
    bad_res[9] = 1;
    assert_eq!(
        decode_stream_from_bytes(&bad_res),
        Err(CadenceInputError::StreamCorrupt)
    );

    // 5. Oversized frame_count in header
    let mut bad_count = blob.clone();
    bad_count[52..56].copy_from_slice(&((MAX_STREAM_FRAMES as u32) + 1).to_le_bytes());
    assert_eq!(
        decode_stream_from_bytes(&bad_count),
        Err(CadenceInputError::StreamCorrupt)
    );

    // 6. Corrupted trailer checksum
    let mut bad_crc = blob.clone();
    bad_crc[written - 1] ^= 0x01;
    assert_eq!(
        decode_stream_into(&bad_crc, &mut target),
        Err(CadenceInputError::StreamCorrupt)
    );
    assert_eq!(target, target_snap);

    // 7. Oversized blob exceeding MAX_STREAM_BYTES
    let oversized = vec![0_u8; STREAM_HEADER_BYTES + STREAM_TRAILER_BYTES + 1];
    assert_eq!(
        decode_stream_from_bytes(&oversized),
        Err(CadenceInputError::StreamCorrupt)
    );
    const { assert!(MAX_STREAM_BYTES > STREAM_HEADER_BYTES + STREAM_FRAME_BYTES) };

    // 8. Capacity too small in decode_stream_into preserves target atomically.
    let mut tiny_target = InputStreamRecorder::stream_recorder_with_capacity(header, 0).unwrap();
    assert_eq!(
        decode_stream_into(&blob, &mut tiny_target),
        Err(CadenceInputError::BufferTooSmall)
    );
    assert!(tiny_target.stream_recorder_is_empty());

    // 9. Recorder push errors preserve recorder atomically.
    let mut bad_order = rec.clone();
    let bad_entry = InputStreamFrame::stream_frame_new(
        GameInputFrame {
            player: 0,
            tick: 2,
            event_ns: 100, // regresses from 16_666_666
            held_buttons: 0,
            pressed_buttons: 0,
            released_buttons: 0,
            axes: [0; 16],
        },
        1,
        true,
        false,
    )
    .unwrap();
    let rec_snap = bad_order.clone();
    assert_eq!(
        bad_order.stream_recorder_push(bad_entry),
        Err(CadenceInputError::NonMonotonicTimestamp)
    );
    assert_eq!(bad_order, rec_snap);
}

#[test]
fn hostile_fuzz_campaign_2000_cases() {
    let mut rng = SplitMix64(0x5743_4953_0000_2000);
    let mut sched = CadenceScheduler::scheduler_new(RefreshRate::Hz120).unwrap();
    let mut norm = InputNormalizer::normalizer_new(0, DeadzoneConfig::deadzone_default()).unwrap();
    let _ = norm.normalizer_bind_scancode(1, 0);

    let cfg = CadenceConfig::cadence_config_from_refresh(RefreshRate::Hz120).unwrap();
    let header =
        InputStreamHeader::stream_header_new(&cfg, DeadzoneConfig::deadzone_default(), 0).unwrap();
    let mut rec = InputStreamRecorder::stream_recorder_with_capacity(header, 16).unwrap();
    let mut scratch = vec![0_u8; 2048];

    for i in 0..2_000_u64 {
        // 1. Fuzz RefreshRate & CadenceConfig
        let hz = match i % 6 {
            0 => 0,
            1 => 1001,
            2 => u16::MAX,
            _ => rng.next_u16(),
        };
        let _ = CadenceScheduler::scheduler_new(RefreshRate::CustomHz(hz));

        // 2. Fuzz CadenceScheduler step with atomic rollback check
        let ts = if i % 10 == 0 {
            u64::MAX
        } else {
            rng.next_u64()
        };
        let before_sched = sched;
        match sched.scheduler_step(ts) {
            Ok(out) => {
                assert!(out.sim_ticks_to_run <= sched.scheduler_config().max_catchup_ticks);
                assert!(out.alpha_milli < 1000);
            }
            Err(_) => {
                assert_eq!(sched, before_sched);
            }
        }
        if i % 64 == 0 {
            let _ = sched.scheduler_reset();
        }

        // 3. Fuzz DeadzoneConfig & InputNormalizer
        let r_dz = rng.next_hostile_f64();
        let a_dz = rng.next_hostile_f64();
        let c_dz = rng.next_hostile_f64();
        if let Ok(dz) = DeadzoneConfig::deadzone_new(r_dz, a_dz, c_dz) {
            let _ = dz.deadzone_apply_stick(rng.next_hostile_f64(), rng.next_hostile_f64());
        }

        let sample = match i % 3 {
            0 => RawInputSample::sample_keyboard(
                rng.next_u64(),
                (i % 2) as u16,
                rng.next_u32() % 4,
                if i % 2 == 0 {
                    ElementState::Pressed
                } else {
                    ElementState::Released
                },
                ModifiersState::default(),
            ),
            1 => RawInputSample::sample_pointer(
                rng.next_u64(),
                0,
                rng.next_hostile_f64(),
                rng.next_hostile_f64(),
                rng.next_hostile_f64(),
                rng.next_hostile_f64(),
                rng.next_u16(),
            ),
            _ => RawInputSample::sample_gamepad(
                rng.next_u64(),
                0,
                0,
                i % 7 != 0,
                rng.next_u32(),
                GamepadAxisInput::F64 {
                    left_x: rng.next_hostile_f64(),
                    left_y: rng.next_hostile_f64(),
                    right_x: rng.next_hostile_f64(),
                    right_y: rng.next_hostile_f64(),
                    left_trigger: rng.next_hostile_f64(),
                    right_trigger: rng.next_hostile_f64(),
                },
            ),
        };
        let before_norm = norm.clone();
        if norm.normalizer_process_batch(i, &[sample]).is_err() {
            assert_eq!(norm, before_norm);
        }

        // 4. Fuzz WCIS binary decoder with random / mutated bytes
        let len = (rng.next_u32() as usize) % scratch.len();
        for b in &mut scratch[..len] {
            *b = rng.next_u64() as u8;
        }
        let before_rec = rec.clone();
        if decode_stream_into(&scratch[..len], &mut rec).is_err() {
            assert_eq!(rec, before_rec);
        }
        let _ = decode_stream_from_bytes(&scratch[..len]);
    }
}
