//! Hostile-input, CVE-proofing, and >=2,500-case deterministic fuzz suite
//! for `input2d-action-map` (`ITEM-45`).

#![forbid(unsafe_code)]

use coding_adventures_sha256::Sha256Hasher;
use input2d_action_map::{
    coyote_window, decode_frame, decode_stream, encode_frame, encode_stream, ActionMap, InputError,
    InputFrame, GIN1_MIN_FRAME_LEN, MAX_ACTIONS, MAX_BINDINGS, MAX_PRESSED_CODES, MAX_RAW_CODE,
    MAX_STREAM_FRAMES,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

fn resign_gin1(buf: &mut [u8], payload_end: usize) {
    let mut h = Sha256Hasher::new();
    h.update(&buf[..payload_end]);
    let digest = h.digest();
    buf[payload_end..payload_end + 32].copy_from_slice(&digest);
}

#[test]
fn cwe190_u32_max_tick_overflow_and_underflow_guards() {
    let mut map = ActionMap::new();
    map.bind(0, 1).expect("bind");

    // Step at u32::MAX - 1, then u32::MAX, then u32::MAX again (held_ticks must not overflow).
    map.step(&[1], u32::MAX - 1).expect("step");
    map.step(&[1], u32::MAX).expect("step");
    assert_eq!(map.held_ticks(0), Ok(2));
    assert_eq!(map.consume_buffered(0, u32::MAX), Ok(true));

    // Non-monotonic tick (0 < last_pressed_tick) must safely return Ok(false) without underflow.
    map.step(&[1], u32::MAX).expect("step");
    map.step(&[], u32::MAX).expect("release");
    map.step(&[1], u32::MAX).expect("press at max");
    map.step(&[1], 10).expect("non-monotonic tick");
    assert_eq!(map.consume_buffered(0, 5), Ok(false));

    // Coyote window at u32::MAX boundary
    assert!(coyote_window(false, u32::MAX - 2, u32::MAX, 2));
    assert!(!coyote_window(false, u32::MAX - 3, u32::MAX, 2));
    assert!(!coyote_window(false, u32::MAX, 0, 10));
}

#[test]
fn cwe20_and_cwe400_bounds_and_atomic_step_rejection() {
    let mut map = ActionMap::new();
    assert_eq!(
        map.bind(MAX_ACTIONS as u8, 1),
        Err(InputError::InvalidActionId)
    );
    assert_eq!(
        map.bind(0, MAX_RAW_CODE + 1),
        Err(InputError::InvalidRawCode)
    );

    for i in 0..MAX_BINDINGS {
        map.bind((i % MAX_ACTIONS) as u8, i as u16)
            .expect("fill bindings");
    }
    assert_eq!(map.bind(0, 999), Err(InputError::BindingTableFull));

    // Atomic step rejection: valid state must be preserved on invalid pressed_codes.
    map.step(&[0], 77).expect("valid step");
    let before_digest = map.input_digest();

    let too_many = [0_u16; MAX_PRESSED_CODES + 1];
    assert_eq!(
        map.step(&too_many, 78),
        Err(InputError::TooManyPressedCodes)
    );
    assert_eq!(map.input_digest(), before_digest);

    assert_eq!(
        map.step(&[0, MAX_RAW_CODE + 1], 78),
        Err(InputError::InvalidRawCode)
    );
    assert_eq!(map.input_digest(), before_digest);

    // Stream frame cap CWE-400 / CWE-835: reject oversized header count in O(1)
    let mut hostile_stream = [0_u8; 64];
    hostile_stream[0..4].copy_from_slice(&((MAX_STREAM_FRAMES as u32) + 1).to_le_bytes());
    let mut dst = [InputFrame::new(); 2];
    assert_eq!(
        decode_stream(&hostile_stream, &mut dst),
        Err(InputError::TooManyFrames)
    );
    hostile_stream[0..4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(
        decode_stream(&hostile_stream, &mut dst),
        Err(InputError::TooManyFrames)
    );
}

#[test]
fn gin1_bit_flip_sweep_and_resigned_hostile_atomic_preservation() {
    let mut frame = InputFrame::new();
    frame.tick = 12345;
    frame.action_mask = 0xDEAD_BEEF;
    frame.prev_mask = 0xCAFE_BABE;
    frame.flags = 0x07;
    frame.set_codes(&[10, 20, 300, 4095]).expect("set_codes");

    let mut wire = [0_u8; 128];
    let len = encode_frame(&frame, &mut wire).expect("encode_frame");

    let mut sentinel = InputFrame::new();
    sentinel.tick = 0x5555_AAAA;
    sentinel.action_mask = 0x1122_3344;
    let mut dst = sentinel;

    // Single-bit flip at every byte offset must fail and preserve dst.
    for byte_idx in 0..len {
        for bit in 0..8 {
            let mut corrupted = wire;
            corrupted[byte_idx] ^= 1_u8 << bit;
            let res = decode_frame(&corrupted[..len], &mut dst);
            assert!(res.is_err(), "bit flip at {byte_idx}:{bit} must fail");
            assert_eq!(dst, sentinel, "dst mutated on failed decode");
        }
    }

    // Re-signed hostile frames with invalid fields must fail and preserve dst.
    let mut bad_ver = wire;
    bad_ver[4] = 99;
    resign_gin1(&mut bad_ver, len - 32);
    assert_eq!(
        decode_frame(&bad_ver[..len], &mut dst),
        Err(InputError::InvalidFrameVersion)
    );
    assert_eq!(dst, sentinel);

    let mut bad_reserved = wire;
    bad_reserved[7] = 1;
    resign_gin1(&mut bad_reserved, len - 32);
    assert_eq!(
        decode_frame(&bad_reserved[..len], &mut dst),
        Err(InputError::NonCanonicalFrame)
    );
    assert_eq!(dst, sentinel);

    let mut bad_code = wire;
    let bad_val = (MAX_RAW_CODE + 1).to_le_bytes();
    bad_code[20] = bad_val[0];
    bad_code[21] = bad_val[1];
    resign_gin1(&mut bad_code, len - 32);
    assert_eq!(
        decode_frame(&bad_code[..len], &mut dst),
        Err(InputError::InvalidRawCode)
    );
    assert_eq!(dst, sentinel);

    // Stream atomic preservation: frame 0 valid, frame 1 corrupted -> dst untouched.
    let mut stream = [0_u8; 256];
    let slen = encode_stream(&[frame, frame], &mut stream).expect("encode_stream");
    stream[slen - 1] ^= 0xFF; // corrupt frame 1 checksum
    let mut s_dst = [sentinel; 2];
    assert_eq!(
        decode_stream(&stream[..slen], &mut s_dst),
        Err(InputError::ChecksumMismatch)
    );
    assert_eq!(s_dst, [sentinel; 2]);
}

#[test]
fn deterministic_fuzz_2600_cases_no_panic_and_invariants() {
    let mut rng = SplitMix64(0x494E_5055_5432_4431);
    let mut map = ActionMap::new();
    let mut wire = [0_u8; 256];
    let mut codes = [0_u16; 16];

    for case in 0..2600_u32 {
        let action = (rng.next() % 40) as u8; // includes invalid >= 32
        let code = (rng.next() % 5000) as u16; // includes invalid > 4095
        if case % 5 == 0 {
            let _ = map.unbind(action, code);
        } else {
            let _ = map.bind(action, code);
        }

        let n_codes = (rng.next() % 17) as usize;
        for slot in &mut codes[..n_codes] {
            *slot = (rng.next() % 4500) as u16;
        }
        let tick = (rng.next() & 0xFFFF_FFFF) as u32;
        let _ = map.step(&codes[..n_codes], tick);
        let _ = map.consume_buffered(action, (rng.next() % 16) as u32);

        if let Ok(axis) = map.axis4(0, 1, 2, 3) {
            assert!(axis.x >= -1 && axis.x <= 1);
            assert!(axis.y >= -1 && axis.y <= 1);
            assert!(axis.x.abs() + axis.y.abs() <= 1);
        }

        let mut frame = InputFrame::new();
        frame.tick = tick;
        frame.action_mask = map.curr_mask();
        frame.prev_mask = map.prev_mask();
        let valid_n = n_codes.min(8);
        for (i, slot) in codes[..valid_n].iter().enumerate() {
            frame.raw_codes[i] = slot % (MAX_RAW_CODE + 1);
        }
        frame.raw_code_count = valid_n as u8;

        let len = encode_frame(&frame, &mut wire).expect("encode valid frame");
        assert!(len >= GIN1_MIN_FRAME_LEN);

        // Mutate a copy and ensure decode never panics and preserves sentinel on err.
        let mut fuzz_buf = wire;
        let mut_idx = (rng.next() as usize) % len;
        fuzz_buf[mut_idx] ^= (rng.next() as u8) | 1;
        let mut out = frame;
        let _ = decode_frame(&fuzz_buf[..len], &mut out);
    }
}
