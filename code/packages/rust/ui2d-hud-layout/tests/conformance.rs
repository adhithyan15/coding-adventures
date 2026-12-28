//! Conformance and determinism suite for `ui2d-hud-layout` (`ITEM-40`).

#![forbid(unsafe_code)]

use game_render_list::{DrawCommand, IntRect, RenderList};
use ui2d_hud_layout::{
    validate_menu_item_count, validate_meter_segments, validate_text_len, validate_viewport_dim,
    validate_widget_count, Anchor, BitmapText, FixedText, HudError, HudLayout, HudWidget,
    LayoutBox, MenuList, MenuStyle, MeterBar, Panel, PureCapabilities, MAX_MENU_ITEMS,
    MAX_METER_SEGMENTS, MAX_TEXT_LEN, MAX_VIEWPORT_DIM, MAX_WIDGETS,
};

fn sample_menu_style() -> MenuStyle {
    MenuStyle {
        row_height: 16,
        bg_color_rgba: 0x1010_20FF,
        highlight_color_rgba: 0x3366_99FF,
        text_color_rgba: 0xCCCC_CCFF,
        selected_text_color_rgba: 0xFFFF_FFFF,
        font_sheet_id: 2,
        glyph_w: 8,
        glyph_h: 12,
        base_glyph_index: 0,
        palette_bank: 0,
    }
}

#[test]
fn warrant_validators_match_exact_boundaries() {
    assert_eq!(validate_viewport_dim(1), Ok(true));
    assert_eq!(validate_viewport_dim(MAX_VIEWPORT_DIM), Ok(true));
    assert_eq!(validate_viewport_dim(0), Err(HudError::InvalidViewport));
    assert_eq!(
        validate_viewport_dim(MAX_VIEWPORT_DIM + 1),
        Err(HudError::InvalidViewport)
    );

    assert_eq!(validate_widget_count(1), Ok(true));
    assert_eq!(validate_widget_count(MAX_WIDGETS), Ok(true));
    assert_eq!(validate_widget_count(0), Err(HudError::EmptyLayout));
    assert_eq!(
        validate_widget_count(MAX_WIDGETS + 1),
        Err(HudError::TooManyWidgets)
    );

    assert_eq!(validate_menu_item_count(0), Ok(true));
    assert_eq!(validate_menu_item_count(MAX_MENU_ITEMS), Ok(true));
    assert_eq!(
        validate_menu_item_count(MAX_MENU_ITEMS + 1),
        Err(HudError::TooManyMenuItems)
    );

    assert_eq!(validate_text_len(0), Ok(true));
    assert_eq!(validate_text_len(MAX_TEXT_LEN), Ok(true));
    assert_eq!(
        validate_text_len(MAX_TEXT_LEN + 1),
        Err(HudError::TextTooLong)
    );

    assert_eq!(validate_meter_segments(0), Ok(true));
    assert_eq!(validate_meter_segments(MAX_METER_SEGMENTS), Ok(true));
    assert_eq!(
        validate_meter_segments(MAX_METER_SEGMENTS + 1),
        Err(HudError::TooManyMeterSegments)
    );
}

#[test]
fn nine_point_anchor_placement_is_exact() {
    let vw = 320u16;
    let vh = 240u16;
    let cases = [
        (Anchor::TopLeft, (0, 0)),
        (Anchor::TopCenter, (140, 0)),
        (Anchor::TopRight, (280, 0)),
        (Anchor::MiddleLeft, (0, 110)),
        (Anchor::Center, (140, 110)),
        (Anchor::MiddleRight, (280, 110)),
        (Anchor::BottomLeft, (0, 220)),
        (Anchor::BottomCenter, (140, 220)),
        (Anchor::BottomRight, (280, 220)),
    ];

    for (anchor, (ex, ey)) in cases {
        let box_ = LayoutBox::new(anchor, 0, 0, 40, 20, 2, 0);
        let rect = box_.resolve_rect(vw, vh).unwrap();
        assert_eq!(rect, IntRect::new(ex, ey, 40, 20));
        let inner = box_.inner_rect(rect).unwrap();
        assert_eq!(inner, IntRect::new(ex + 2, ey + 2, 36, 16));
    }

    let shifted = LayoutBox::new(Anchor::BottomRight, -10, -8, 40, 20, 0, 1);
    assert_eq!(
        shifted.resolve_rect(vw, vh).unwrap(),
        IntRect::new(270, 212, 40, 20)
    );
}

#[test]
fn panel_emits_background_border_and_balanced_clip() {
    let mut layout = HudLayout::new(320, 240, 8).unwrap();
    layout
        .push_widget(HudWidget::Panel(
            LayoutBox::new(Anchor::TopLeft, 10, 10, 100, 50, 4, 5),
            Panel::new(0x1122_33FF, Some(0xFFFF_FFFF), true),
        ))
        .unwrap();

    let mut list = RenderList::new(64, 8).unwrap();
    list.begin_frame(1, 320, 240).unwrap();
    let count = layout.emit_to_render_list(&mut list).unwrap();
    assert_eq!(count, 7); // 1 bg + 4 borders + PushClip + PopClip
    let frame = list.finalize().unwrap();
    assert_eq!(frame.len(), 7);
    assert_eq!(frame.max_clip_depth_seen(), 1);
}

#[test]
fn meter_bar_pure_integer_scaling_and_segments() {
    assert_eq!(MeterBar::compute_fill_width(100, 0, 100), 0);
    assert_eq!(MeterBar::compute_fill_width(100, 50, 100), 50);
    assert_eq!(MeterBar::compute_fill_width(100, 150, 100), 100);
    assert_eq!(MeterBar::compute_fill_width(100, 42, 0), 0);
    assert_eq!(MeterBar::compute_fill_width(0, 50, 100), 0);

    let mut layout = HudLayout::new(320, 240, 4).unwrap();
    layout
        .push_widget(HudWidget::MeterBar(
            LayoutBox::new(Anchor::TopLeft, 8, 8, 100, 12, 0, 1),
            MeterBar::new(75, 100, 0x2020_20FF, 0x00CC_44FF, Some(0x0000_00FF), 4).unwrap(),
        ))
        .unwrap();

    let mut list = RenderList::new(32, 4).unwrap();
    list.begin_frame(1, 320, 240).unwrap();
    let count = layout.emit_to_render_list(&mut list).unwrap();
    assert_eq!(count, 5); // 1 bg + 1 fill + 3 segment ticks
    let frame = list.finalize().unwrap();
    assert_eq!(
        frame.items()[1].command,
        DrawCommand::FillRect {
            rect: IntRect::new(8, 8, 75, 12),
            color_rgba: 0x00CC_44FF,
        }
    );
}

#[test]
fn bitmap_text_sanitizes_and_emits_sprites() {
    let text = BitmapText::new(b"HP: 99\n!", 3, 8, 8, 100, 1, 0xFFFF_00FF).unwrap();
    assert_eq!(text.text.as_bytes(), b"HP: 99?!");

    let mut layout = HudLayout::new(320, 240, 4).unwrap();
    layout
        .push_widget(HudWidget::BitmapText(
            LayoutBox::new(Anchor::TopLeft, 16, 20, 64, 8, 0, 2),
            text,
        ))
        .unwrap();

    let mut list = RenderList::new(32, 4).unwrap();
    list.begin_frame(1, 320, 240).unwrap();
    let count = layout.emit_to_render_list(&mut list).unwrap();
    assert_eq!(count, 8);
    let frame = list.finalize().unwrap();
    assert_eq!(
        frame.items()[0].command,
        DrawCommand::Sprite {
            sheet_id: 3,
            frame_index: 100 + (b'H' - 0x20) as u16,
            dst_x: 16,
            dst_y: 20,
            width: 8,
            height: 8,
            flip_flags: 0,
            palette_bank: 1,
            tint_rgba: 0xFFFF_00FF,
        }
    );
}

#[test]
fn menu_list_navigation_wrapping_clamping_and_scroll() {
    let mut menu = MenuList::new(2, true, sample_menu_style()).unwrap();
    menu.add_item(b"Start").unwrap();
    menu.add_item(b"Options").unwrap();
    menu.add_item(b"Quit").unwrap();

    assert_eq!(menu.activate(), Some(0));
    menu.move_up(); // wraps to 2
    assert_eq!(menu.selected_index(), 2);
    assert_eq!(menu.scroll_offset(), 1);
    assert_eq!(menu.activate(), Some(2));

    menu.move_down(); // wraps to 0
    assert_eq!(menu.selected_index(), 0);
    assert_eq!(menu.scroll_offset(), 0);

    // Non-wrapping clamping
    let mut clamped = MenuList::new(2, false, sample_menu_style()).unwrap();
    clamped.add_item(b"A").unwrap();
    clamped.add_item(b"B").unwrap();
    clamped.move_up();
    assert_eq!(clamped.selected_index(), 0);
    clamped.move_down();
    clamped.move_down();
    assert_eq!(clamped.selected_index(), 1);

    let mut layout = HudLayout::new(320, 240, 4).unwrap();
    layout
        .push_widget(HudWidget::MenuList(
            LayoutBox::new(Anchor::Center, 0, 0, 120, 40, 4, 10),
            menu,
        ))
        .unwrap();

    let mut list = RenderList::new(64, 4).unwrap();
    list.begin_frame(1, 320, 240).unwrap();
    let count = layout.emit_to_render_list(&mut list).unwrap();
    assert!(count > 0);
    let _ = list.finalize().unwrap();
}

#[test]
fn layout_digest_is_deterministic_and_pure_witness_exists() {
    let _ = PureCapabilities;
    let mut a = HudLayout::new(320, 240, 8).unwrap();
    let mut b = HudLayout::new(320, 240, 8).unwrap();
    let panel = HudWidget::Panel(
        LayoutBox::new(Anchor::TopLeft, 4, 4, 80, 24, 2, 0),
        Panel::new(0x1111_11FF, None, false),
    );
    a.push_widget(panel.clone()).unwrap();
    b.push_widget(panel).unwrap();
    assert_eq!(a.layout_digest(), b.layout_digest());

    b.set_viewport(640, 480).unwrap();
    assert_ne!(a.layout_digest(), b.layout_digest());

    let strict = FixedText::from_bytes_strict(b"OK 123").unwrap();
    assert_eq!(strict.len(), 6);
}
