//! Functional conformance suite for `input2d-action-map` (`ITEM-45`).

#![forbid(unsafe_code)]

use input2d_action_map::{
    coyote_window, decode_frame, decode_stream, encode_frame, encode_stream, validate_action_id,
    validate_binding_count, validate_frame_len, validate_raw_code, validate_stream_count,
    ActionMap, Axis2D, InputError, InputFrame, GIN1_MIN_FRAME_LEN, MAX_ACTIONS, MAX_BINDINGS,
    MAX_FRAME_BYTES, MAX_RAW_CODE, MAX_STREAM_FRAMES,
};

#[test]
fn warrant_validators_match_exact_bounds() {
    assert_eq!(validate_action_id(0), Ok(true));
    assert_eq!(validate_action_id(31), Ok(true));
    assert_eq!(validate_action_id(32), Err(InputError::InvalidActionId));

    assert_eq!(validate_raw_code(0), Ok(true));
    assert_eq!(validate_raw_code(MAX_RAW_CODE), Ok(true));
    assert_eq!(
        validate_raw_code(MAX_RAW_CODE + 1),
        Err(InputError::InvalidRawCode)
    );

    assert_eq!(validate_binding_count(0), Ok(true));
    assert_eq!(validate_binding_count(MAX_BINDINGS), Ok(true));
    assert_eq!(
        validate_binding_count(MAX_BINDINGS + 1),
        Err(InputError::BindingTableFull)
    );

    assert_eq!(validate_frame_len(GIN1_MIN_FRAME_LEN), Ok(true));
    assert_eq!(validate_frame_len(MAX_FRAME_BYTES), Ok(true));
    assert_eq!(
        validate_frame_len(GIN1_MIN_FRAME_LEN - 1),
        Err(InputError::InvalidFrameLength)
    );
    assert_eq!(
        validate_frame_len(MAX_FRAME_BYTES + 1),
        Err(InputError::FrameTooLarge)
    );

    assert_eq!(validate_stream_count(0), Ok(true));
    assert_eq!(validate_stream_count(MAX_STREAM_FRAMES), Ok(true));
    assert_eq!(
        validate_stream_count(MAX_STREAM_FRAMES + 1),
        Err(InputError::TooManyFrames)
    );
}

#[test]
fn binding_table_multi_key_unbind_and_canonical_digest() {
    let mut a = ActionMap::new();
    let mut b = ActionMap::new();

    // Register in opposite orders; canonical sorting must yield identical bindings & digest.
    a.bind(0, 32).expect("bind space");
    a.bind(0, 87).expect("bind W");
    a.bind(1, 65).expect("bind A");
    a.bind(0, 32).expect("idempotent");

    b.bind(1, 65).expect("bind A");
    b.bind(0, 87).expect("bind W");
    b.bind(0, 32).expect("bind space");

    assert_eq!(a.binding_count(), 3);
    assert_eq!(a.bindings(), b.bindings());
    assert_eq!(a.input_digest(), b.input_digest());

    // Multi-key: either 32 or 87 triggers action 0.
    a.step(&[87], 1).expect("step");
    assert_eq!(a.is_down(0), Ok(true));
    assert_eq!(a.just_pressed(0), Ok(true));

    assert_eq!(a.unbind(0, 87), Ok(true));
    assert_eq!(a.unbind(0, 87), Ok(false));
    assert_eq!(a.binding_count(), 2);

    a.step(&[87], 2).expect("step after unbind");
    assert_eq!(a.is_down(0), Ok(false));
    assert_eq!(a.just_released(0), Ok(true));
}

#[test]
fn edge_buffer_and_coyote_semantics() {
    let mut map = ActionMap::new();
    map.bind(0, 10).expect("bind jump");

    // Tick 10: press jump
    map.step(&[10], 10).expect("step 10");
    assert_eq!(map.is_down(0), Ok(true));
    assert_eq!(map.just_pressed(0), Ok(true));
    assert_eq!(map.just_released(0), Ok(false));
    assert_eq!(map.held_ticks(0), Ok(1));

    // Tick 11: hold jump
    map.step(&[10], 11).expect("step 11");
    assert_eq!(map.is_down(0), Ok(true));
    assert_eq!(map.just_pressed(0), Ok(false));
    assert_eq!(map.held_ticks(0), Ok(2));

    // Tick 12: release jump, still within 4-tick buffer of press at tick 10
    map.step(&[], 12).expect("step 12");
    assert_eq!(map.is_down(0), Ok(false));
    assert_eq!(map.just_released(0), Ok(true));
    assert_eq!(map.held_ticks(0), Ok(0));
    assert_eq!(map.consume_buffered(0, 4), Ok(true));
    // One-shot consumption
    assert_eq!(map.consume_buffered(0, 4), Ok(false));

    // New press at tick 20 resets buffer
    map.step(&[10], 20).expect("step 20");
    // Outside 2-tick buffer at tick 23
    map.step(&[10], 23).expect("step 23");
    assert_eq!(map.consume_buffered(0, 2), Ok(false));
    assert_eq!(map.consume_buffered(0, 3), Ok(true));

    // Coyote window
    assert!(coyote_window(true, 100, 50, 4));
    assert!(coyote_window(false, 10, 14, 4));
    assert!(!coyote_window(false, 10, 15, 4));
    assert!(!coyote_window(false, 20, 10, 4));
}

#[test]
fn directional_axis_4way_and_8way_extraction() {
    const UP: u8 = 0;
    const DOWN: u8 = 1;
    const LEFT: u8 = 2;
    const RIGHT: u8 = 3;

    let mut map = ActionMap::new();
    map.bind(UP, 1).expect("up");
    map.bind(DOWN, 2).expect("down");
    map.bind(LEFT, 3).expect("left");
    map.bind(RIGHT, 4).expect("right");

    // Diagonal up-right
    map.step(&[1, 4], 1).expect("diag");
    assert_eq!(map.axis8(UP, DOWN, LEFT, RIGHT), Ok(Axis2D { x: 1, y: -1 }));
    // 4-way prioritizes horizontal when both axes active
    assert_eq!(map.axis4(UP, DOWN, LEFT, RIGHT), Ok(Axis2D { x: 1, y: 0 }));

    // Opposite cancellation: left + right + down => (0, +1)
    map.step(&[2, 3, 4], 2).expect("cancel x");
    assert_eq!(map.axis8(UP, DOWN, LEFT, RIGHT), Ok(Axis2D { x: 0, y: 1 }));
    assert_eq!(map.axis4(UP, DOWN, LEFT, RIGHT), Ok(Axis2D { x: 0, y: 1 }));

    // step_mask parity
    map.step_mask((1_u64 << 1) | (1_u64 << 3), 3);
    assert_eq!(
        map.axis8(UP, DOWN, LEFT, RIGHT),
        Ok(Axis2D { x: -1, y: -1 })
    );
}

#[test]
fn gin1_frame_and_stream_roundtrip() {
    let mut map = ActionMap::new();
    map.bind(0, 32).expect("bind");
    map.bind(5, 100).expect("bind");
    map.step(&[32, 100], 42).expect("step");

    let f1 = map.to_frame(&[32, 100]).expect("to_frame 1");
    map.step(&[100], 43).expect("step 2");
    let f2 = map.to_frame(&[100]).expect("to_frame 2");

    let mut wire = [0_u8; 512];
    let len1 = encode_frame(&f1, &mut wire).expect("encode_frame");
    assert_eq!(len1, GIN1_MIN_FRAME_LEN + 4);

    let mut decoded = InputFrame::new();
    let consumed = decode_frame(&wire[..len1], &mut decoded).expect("decode_frame");
    assert_eq!(consumed, len1);
    assert_eq!(decoded, f1);

    let mut stream_buf = [0_u8; 512];
    let slen = encode_stream(&[f1, f2], &mut stream_buf).expect("encode_stream");
    let mut out_frames = [InputFrame::new(); 4];
    let count = decode_stream(&stream_buf[..slen], &mut out_frames).expect("decode_stream");
    assert_eq!(count, 2);
    assert_eq!(out_frames[0], f1);
    assert_eq!(out_frames[1], f2);

    // Capacity sanity for MAX_ACTIONS
    assert_eq!(MAX_ACTIONS, 32);
}
