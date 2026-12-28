//! Conformance and determinism suite for `game-render-list` (`GBL-057` / `ITEM-32`).

#![forbid(unsafe_code)]

use game_render_list::{
    decode, encode, validate_command_tag, validate_max_clip_depth, validate_max_commands,
    validate_viewport_dim, validate_wire_len, validate_wire_version, DrawCommand, IntRect,
    PureCapabilities, RenderError, RenderList, SortKey, MAX_CLIP_DEPTH, MAX_COMMANDS,
    MAX_VIEWPORT_DIM, MAX_WIRE_BYTES, MIN_WIRE_BYTES, WIRE_MAGIC, WIRE_VERSION,
};

#[test]
fn warrant_validators_match_exact_boundaries() {
    assert_eq!(validate_max_commands(1), Ok(true));
    assert_eq!(validate_max_commands(MAX_COMMANDS), Ok(true));
    assert_eq!(
        validate_max_commands(0),
        Err(RenderError::InvalidCommandCapacity)
    );
    assert_eq!(
        validate_max_commands(MAX_COMMANDS + 1),
        Err(RenderError::CommandCapacityExceeded)
    );

    assert_eq!(validate_max_clip_depth(1), Ok(true));
    assert_eq!(validate_max_clip_depth(MAX_CLIP_DEPTH), Ok(true));
    assert_eq!(
        validate_max_clip_depth(0),
        Err(RenderError::InvalidClipDepthCapacity)
    );
    assert_eq!(
        validate_max_clip_depth(MAX_CLIP_DEPTH + 1),
        Err(RenderError::ClipStackOverflow)
    );

    assert_eq!(validate_viewport_dim(1), Ok(true));
    assert_eq!(validate_viewport_dim(MAX_VIEWPORT_DIM), Ok(true));
    assert_eq!(validate_viewport_dim(0), Err(RenderError::InvalidViewport));
    assert_eq!(
        validate_viewport_dim(MAX_VIEWPORT_DIM + 1),
        Err(RenderError::InvalidViewport)
    );

    assert_eq!(validate_wire_version(WIRE_VERSION), Ok(true));
    assert_eq!(
        validate_wire_version(0),
        Err(RenderError::UnsupportedVersion)
    );
    assert_eq!(
        validate_wire_version(2),
        Err(RenderError::UnsupportedVersion)
    );

    for tag in 0..=6 {
        assert_eq!(validate_command_tag(tag), Ok(true));
    }
    assert_eq!(validate_command_tag(7), Err(RenderError::InvalidCommandTag));

    assert_eq!(validate_wire_len(MIN_WIRE_BYTES), Ok(true));
    assert_eq!(validate_wire_len(MAX_WIRE_BYTES), Ok(true));
    assert_eq!(
        validate_wire_len(MIN_WIRE_BYTES - 1),
        Err(RenderError::TruncatedWire)
    );
    assert_eq!(
        validate_wire_len(MAX_WIRE_BYTES + 1),
        Err(RenderError::CommandCapacityExceeded)
    );
}

#[test]
fn sort_key_ordering_and_monotonic_tie_breaking() {
    let mut list = RenderList::new(32, 8).unwrap();
    list.begin_frame(42, 320, 240).unwrap();

    // Submit out-of-order across layers, negative y_sort, and equal (layer, y_sort) ties.
    let k0 = list.submit_clear(-10, 0, 0x1020_30FF).unwrap();
    let k1 = list
        .fill_rect(0, 100, IntRect::new(10, 20, 30, 40), 0xAA00_00FF)
        .unwrap();
    let k2 = list
        .fill_rect(0, 100, IntRect::new(12, 22, 10, 10), 0xBB00_00FF)
        .unwrap();
    let k3 = list
        .submit(
            0,
            -5,
            DrawCommand::Sprite {
                sheet_id: 2,
                frame_index: 7,
                dst_x: -4,
                dst_y: 8,
                width: 16,
                height: 16,
                flip_flags: 1,
                palette_bank: 3,
                tint_rgba: 0xFFFF_FFFF,
            },
        )
        .unwrap();
    let k4 = list.line(5, 0, -10, 20, 300, 200, 0x00FF_00FF).unwrap();

    assert_eq!(
        k0,
        SortKey {
            layer: -10,
            y_sort: 0,
            order: 0
        }
    );
    assert_eq!(k1.order, 1);
    assert_eq!(k2.order, 2);
    assert_eq!(k3.order, 3);
    assert_eq!(k4.order, 4);

    let frame = list.finalize().unwrap();
    assert_eq!(frame.frame_id(), 42);
    assert_eq!(frame.viewport_w(), 320);
    assert_eq!(frame.viewport_h(), 240);
    assert_eq!(frame.len(), 5);
    assert!(!frame.is_empty());

    let orders: Vec<u32> = frame.items().iter().map(|it| it.key.order).collect();
    // Expected: Clear(order 0, layer -10), Sprite(order 3, layer 0, y=-5),
    // FillRect1(order 1, layer 0, y=100), FillRect2(order 2, layer 0, y=100), Line(order 4, layer 5)
    assert_eq!(orders, vec![0, 3, 1, 2, 4]);

    // Calling finalize() again is idempotent and returns the same digest.
    let digest_a = frame.digest();
    let frame_again = list.finalize().unwrap();
    assert_eq!(frame_again.digest(), digest_a);
    let view = list.finalized_frame().unwrap();
    assert_eq!(view.digest(), digest_a);
}

#[test]
fn all_draw_commands_nested_clips_and_grl1_round_trip() {
    let mut src = RenderList::new(128, MAX_CLIP_DEPTH).unwrap();
    src.begin_frame(999_001, 1920, 1080).unwrap();

    src.submit(
        0,
        0,
        DrawCommand::Clear {
            color_rgba: 0x0810_18FF,
        },
    )
    .unwrap();

    // Push nested clips up to MAX_CLIP_DEPTH = 32, emit commands inside, and unwind.
    for depth in 0..MAX_CLIP_DEPTH {
        let d = depth as i32;
        src.push_clip(
            1,
            d,
            IntRect::new(
                d * 2,
                d * 2,
                500 - (depth as u16) * 4,
                400 - (depth as u16) * 4,
            ),
        )
        .unwrap();
    }
    assert_eq!(src.open_clip_depth(), MAX_CLIP_DEPTH);

    src.submit(
        1,
        100,
        DrawCommand::TileSpan {
            tileset_id: 4,
            tile_index: 255,
            dst_x: 64,
            dst_y: 128,
            width: 32,
            height: 32,
            flip_flags: 0x03,
            palette_bank: 7,
        },
    )
    .unwrap();
    src.submit(
        1,
        101,
        DrawCommand::Sprite {
            sheet_id: 9,
            frame_index: 12,
            dst_x: -8,
            dst_y: 44,
            width: 24,
            height: 32,
            flip_flags: 0x01,
            palette_bank: 2,
            tint_rgba: 0xFF80_40FF,
        },
    )
    .unwrap();
    src.fill_rect(1, 102, IntRect::new(10, 10, 50, 20), 0x1122_3344)
        .unwrap();
    src.line(1, 103, 0, 0, 1919, 1079, 0xFFFF_00FF).unwrap();

    for depth in 0..MAX_CLIP_DEPTH {
        src.pop_clip(1, 200 + depth as i32).unwrap();
    }
    assert_eq!(src.open_clip_depth(), 0);

    let frame = src.finalize().unwrap();
    assert_eq!(frame.max_clip_depth_seen(), MAX_CLIP_DEPTH as u16);

    let mut wire = vec![0u8; frame.wire_len()];
    assert_eq!(&WIRE_MAGIC, b"GRL1");
    let written = encode(&frame, &mut wire).unwrap();
    assert_eq!(written, wire.len());
    assert_eq!(&wire[0..4], b"GRL1");

    let mut dst = RenderList::new(128, MAX_CLIP_DEPTH).unwrap();
    let decoded = decode(&wire, &mut dst).unwrap();
    assert_eq!(decoded.frame_id(), frame.frame_id());
    assert_eq!(decoded.viewport_w(), frame.viewport_w());
    assert_eq!(decoded.viewport_h(), frame.viewport_h());
    assert_eq!(decoded.max_clip_depth_seen(), frame.max_clip_depth_seen());
    assert_eq!(decoded.digest(), frame.digest());
    assert_eq!(decoded.items(), frame.items());

    // Re-encoding decoded frame must produce byte-for-byte identical wire bytes.
    let mut wire2 = vec![0u8; decoded.wire_len()];
    let written2 = encode(&decoded, &mut wire2).unwrap();
    assert_eq!(written2, written);
    assert_eq!(wire2, wire);
}

#[test]
fn golden_frame_digest_distinguishes_every_field_and_is_reproducible() {
    let build_digest = |color: u32, y_b: i32| -> [u8; 32] {
        let mut list = RenderList::new(16, 4).unwrap();
        list.begin_frame(7, 640, 360).unwrap();
        list.fill_rect(0, 10, IntRect::new(1, 2, 3, 4), color)
            .unwrap();
        list.fill_rect(0, y_b, IntRect::new(5, 6, 7, 8), 0xDEAD_BEEF)
            .unwrap();
        list.finalize().unwrap().digest()
    };

    let d1 = build_digest(0x1111_1111, 20);
    let d2 = build_digest(0x1111_1111, 20);
    let d3 = build_digest(0x1111_1112, 20);
    let d4 = build_digest(0x1111_1111, 5);
    assert_eq!(d1, d2);
    assert_ne!(d1, d3);
    assert_ne!(d1, d4);
}

#[test]
fn max_commands_capacity_round_trip_and_multi_frame_reuse() {
    let mut list = RenderList::new(MAX_COMMANDS, 1).unwrap();
    list.begin_frame(1, MAX_VIEWPORT_DIM, MAX_VIEWPORT_DIM)
        .unwrap();
    for i in 0..MAX_COMMANDS {
        list.submit(
            (i % 4) as i16,
            (MAX_COMMANDS - i) as i32,
            DrawCommand::Clear {
                color_rgba: i as u32,
            },
        )
        .unwrap();
    }
    let frame = list.finalize().unwrap();
    assert_eq!(frame.len(), MAX_COMMANDS);

    let mut wire = vec![0u8; frame.wire_len()];
    let written = encode(&frame, &mut wire).unwrap();
    assert!(written <= MAX_WIRE_BYTES);

    let mut dst = RenderList::new(MAX_COMMANDS, 1).unwrap();
    let decoded = decode(&wire, &mut dst).unwrap();
    assert_eq!(decoded.digest(), frame.digest());
    assert_eq!(decoded.len(), MAX_COMMANDS);

    // Multi-frame reuse resets cleanly to smaller frame.
    list.begin_frame(2, 320, 180).unwrap();
    assert_eq!(list.len(), 0);
    assert!(list.is_empty());
    assert!(!list.is_finalized());
    let empty_frame = list.finalize().unwrap();
    assert_eq!(empty_frame.wire_len(), MIN_WIRE_BYTES);
}

#[test]
fn int_rect_geometry_helpers_and_display_impls() {
    let a = IntRect::new(-10, -5, 30, 20);
    let b = IntRect::new(0, 0, 100, 100);
    assert_eq!(a.intersect(b), Some(IntRect::new(0, 0, 20, 15)));
    assert_eq!(
        a.clip_to_viewport(64, 64),
        Ok(Some(IntRect::new(0, 0, 20, 15)))
    );
    assert_eq!(
        IntRect::new(100, 100, 10, 10).clip_to_viewport(64, 64),
        Ok(None)
    );
    assert_eq!(IntRect::new(0, 0, 0, 10).intersect(b), None);

    let _witness = PureCapabilities;
    let err_msg = RenderError::UnbalancedClipStack.to_string();
    assert!(!err_msg.is_empty());
}
