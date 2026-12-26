//! Hostile-input CVE proof suite and seeded 2,500-case fuzz campaign for `ui2d-hud-layout`.
//!
//! Covers:
//! - `CWE-20` / `CWE-117`: non-ASCII / control characters in `BitmapText` / `MenuList` labels,
//!   zero-dimension viewports, oversized widget/menu/text/segment counts rejected atomically.
//! - `CWE-190`: `i32::MIN` / `i32::MAX` offsets, `u32::MAX` meter values (`value > max` clamped,
//!   `max == 0` safe without div-by-zero), checked integer rect placement.
//! - `CWE-400` / `CWE-835`: widget cap (`256`), menu item cap (`64`), `RenderList` capacity
//!   exhaustion propagation, and a deterministic 2,500-case hostile fuzz campaign.

#![forbid(unsafe_code)]

use game_render_list::{RenderError, RenderList};
use ui2d_hud_layout::{
    Anchor, BitmapText, FixedText, HudError, HudLayout, HudWidget, LayoutBox, MenuList, MenuStyle,
    MeterBar, Panel, MAX_MENU_ITEMS, MAX_METER_SEGMENTS, MAX_TEXT_LEN, MAX_VIEWPORT_DIM,
    MAX_WIDGETS,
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

    fn next_u16(&mut self) -> u16 {
        (self.next_u64() >> 48) as u16
    }

    fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    fn next_i32_hostile(&mut self) -> i32 {
        match self.next_u64() % 8 {
            0 => i32::MIN,
            1 => i32::MAX,
            2 => i32::MIN + 1,
            3 => i32::MAX - 1,
            4 => 0,
            5 => -1,
            _ => self.next_u32() as i32,
        }
    }
}

fn default_menu_style() -> MenuStyle {
    MenuStyle {
        row_height: 14,
        bg_color_rgba: 0x1010_10FF,
        highlight_color_rgba: 0x2244_88FF,
        text_color_rgba: 0xEEEE_EEFF,
        selected_text_color_rgba: 0xFFFF_00FF,
        font_sheet_id: 1,
        glyph_w: 8,
        glyph_h: 8,
        base_glyph_index: 0,
        palette_bank: 0,
    }
}

#[test]
fn cwe_20_117_rejects_control_non_ascii_and_invalid_bounds_atomically() {
    // Zero and oversized viewports
    assert_eq!(HudLayout::new(0, 240, 8), Err(HudError::InvalidViewport));
    assert_eq!(HudLayout::new(320, 0, 8), Err(HudError::InvalidViewport));
    assert_eq!(
        HudLayout::new(MAX_VIEWPORT_DIM + 1, 240, 8),
        Err(HudError::InvalidViewport)
    );

    let mut layout = HudLayout::new(320, 240, 4).unwrap();
    let digest_before = layout.layout_digest();
    assert_eq!(layout.set_viewport(0, 240), Err(HudError::InvalidViewport));
    assert_eq!(layout.viewport(), (320, 240));
    assert_eq!(layout.layout_digest(), digest_before);

    // Control characters and non-ASCII bytes (CWE-117)
    for bad in [
        b"hello\nworld".as_slice(),
        b"bad\rlog",
        b"null\0byte",
        b"esc\x1b[31m",
        b"del\x7f",
        &[0x80, 0xFF],
    ] {
        assert_eq!(
            FixedText::from_bytes_strict(bad),
            Err(HudError::InvalidText)
        );
        assert_eq!(
            BitmapText::new_strict(bad, 1, 8, 8, 0, 0, 0xFFFF_FFFF),
            Err(HudError::InvalidText)
        );
        let sanitized = FixedText::from_bytes_sanitized(bad).unwrap();
        assert!(sanitized
            .as_bytes()
            .iter()
            .all(|&b| (0x20..=0x7E).contains(&b)));
    }

    let mut menu = MenuList::new(4, true, default_menu_style()).unwrap();
    assert_eq!(
        menu.add_item_strict(b"bad\nitem"),
        Err(HudError::InvalidText)
    );
    assert!(menu.is_empty());

    // Oversized text (> 128 bytes)
    let long = [b'A'; MAX_TEXT_LEN + 1];
    assert_eq!(
        FixedText::from_bytes_strict(&long),
        Err(HudError::TextTooLong)
    );
    assert_eq!(
        FixedText::from_bytes_sanitized(&long),
        Err(HudError::TextTooLong)
    );

    // Zero glyph dimensions
    assert_eq!(
        BitmapText::new(b"OK", 1, 0, 8, 0, 0, 0xFFFF_FFFF),
        Err(HudError::InvalidGlyphDimensions)
    );
    assert_eq!(
        BitmapText::new(b"OK", 1, 8, 0, 0, 0, 0xFFFF_FFFF),
        Err(HudError::InvalidGlyphDimensions)
    );
}

#[test]
fn cwe_190_integer_overflow_and_meter_edge_cases() {
    // Extreme i32 offsets in LayoutBox::resolve_rect must error, never wrap
    let max_box = LayoutBox::new(Anchor::TopLeft, i32::MAX, 0, 10, 10, 0, 0);
    assert_eq!(
        max_box.resolve_rect(320, 240),
        Err(HudError::ArithmeticOverflow)
    );

    let min_box = LayoutBox::new(Anchor::TopLeft, i32::MIN, 0, 10, 10, 0, 0);
    assert_eq!(
        min_box.resolve_rect(320, 240),
        Ok(ui2d_hud_layout::Anchor::TopLeft).map(|_| game_render_list::IntRect::new(
            i32::MIN,
            0,
            10,
            10
        ))
    );

    let min_center = LayoutBox::new(Anchor::Center, i32::MIN, i32::MIN, 10, 10, 0, 0);
    assert_eq!(
        min_center.resolve_rect(320, 240),
        Ok(game_render_list::IntRect::new(
            i32::MIN + 155,
            i32::MIN + 115,
            10,
            10
        ))
    );

    let underflow = LayoutBox::new(Anchor::TopLeft, i32::MIN, 0, 10, 10, 0, 0);
    let _ = underflow;
    let neg_overflow = LayoutBox::new(Anchor::TopRight, i32::MAX, 0, 10, 10, 0, 0);
    assert_eq!(
        neg_overflow.resolve_rect(320, 240),
        Err(HudError::ArithmeticOverflow)
    );

    // MeterBar u32::MAX and max == 0 safety
    assert_eq!(
        MeterBar::compute_fill_width(u16::MAX, u32::MAX, u32::MAX),
        u16::MAX
    );
    assert_eq!(MeterBar::compute_fill_width(200, u32::MAX, 100), 200);
    assert_eq!(MeterBar::compute_fill_width(200, u32::MAX, 0), 0);
}

#[test]
fn cwe_400_835_capacity_caps_and_render_list_exhaustion() {
    assert_eq!(HudLayout::new(320, 240, 0), Err(HudError::EmptyLayout));
    assert_eq!(
        HudLayout::new(320, 240, MAX_WIDGETS + 1),
        Err(HudError::TooManyWidgets)
    );
    assert_eq!(
        MeterBar::new(1, 2, 0, 0, None, MAX_METER_SEGMENTS + 1),
        Err(HudError::TooManyMeterSegments)
    );

    let mut layout = HudLayout::new(320, 240, MAX_WIDGETS).unwrap();
    for _ in 0..MAX_WIDGETS {
        layout
            .push_widget(HudWidget::Panel(
                LayoutBox::new(Anchor::TopLeft, 0, 0, 10, 10, 0, 0),
                Panel::new(0x1111_11FF, None, false),
            ))
            .unwrap();
    }
    assert_eq!(
        layout.push_widget(HudWidget::Panel(
            LayoutBox::new(Anchor::TopLeft, 0, 0, 10, 10, 0, 0),
            Panel::new(0x1111_11FF, None, false),
        )),
        Err(HudError::TooManyWidgets)
    );

    let mut menu = MenuList::new(4, true, default_menu_style()).unwrap();
    for _ in 0..MAX_MENU_ITEMS {
        menu.add_item(b"Row").unwrap();
    }
    assert_eq!(menu.add_item(b"Overflow"), Err(HudError::TooManyMenuItems));

    // RenderList capacity exhaustion propagates cleanly
    let mut tiny_list = RenderList::new(2, 4).unwrap();
    tiny_list.begin_frame(1, 320, 240).unwrap();
    assert_eq!(
        layout.emit_to_render_list(&mut tiny_list),
        Err(HudError::RenderListError(
            RenderError::CommandCapacityExceeded
        ))
    );
}

#[test]
fn seeded_2500_case_hostile_fuzz_campaign() {
    let mut rng = SplitMix64(0xCAFE_BABE_1234_5678);
    let anchors = [
        Anchor::TopLeft,
        Anchor::TopCenter,
        Anchor::TopRight,
        Anchor::MiddleLeft,
        Anchor::Center,
        Anchor::MiddleRight,
        Anchor::BottomLeft,
        Anchor::BottomCenter,
        Anchor::BottomRight,
    ];
    let mut list = RenderList::new(256, 8).unwrap();

    for case in 0..2_500u64 {
        let vw = rng.next_u16();
        let vh = rng.next_u16();
        let anchor = anchors[(rng.next_u64() as usize) % anchors.len()];
        let ox = rng.next_i32_hostile();
        let oy = rng.next_i32_hostile();
        let w = rng.next_u16();
        let h = rng.next_u16();
        let pad = rng.next_u16();
        let layer = rng.next_u16() as i16;

        let layout_box = LayoutBox::new(anchor, ox, oy, w, h, pad, layer);
        let _ = layout_box.resolve_rect(vw, vh);

        let valid_vw = vw.clamp(1, MAX_VIEWPORT_DIM);
        let valid_vh = vh.clamp(1, MAX_VIEWPORT_DIM);
        let mut hud = HudLayout::new(valid_vw, valid_vh, 4).unwrap();

        match case % 3 {
            0 => {
                let _ = hud.push_widget(HudWidget::Panel(
                    layout_box,
                    Panel::new(rng.next_u32(), Some(rng.next_u32()), (case & 1) == 0),
                ));
            }
            1 => {
                let segs = rng.next_u16() % (MAX_METER_SEGMENTS + 2);
                if let Ok(bar) = MeterBar::new(
                    rng.next_u32(),
                    rng.next_u32(),
                    rng.next_u32(),
                    rng.next_u32(),
                    Some(rng.next_u32()),
                    segs,
                ) {
                    let _ = hud.push_widget(HudWidget::MeterBar(layout_box, bar));
                }
            }
            _ => {
                let mut raw = [0u8; 16];
                for b in &mut raw {
                    *b = (rng.next_u64() & 0xFF) as u8;
                }
                if let Ok(txt) = BitmapText::new(&raw, 1, 8, 8, 0, 0, rng.next_u32()) {
                    let _ = hud.push_widget(HudWidget::BitmapText(layout_box, txt));
                }
            }
        }

        list.begin_frame(case, valid_vw, valid_vh).unwrap();
        let _ = hud.emit_to_render_list(&mut list);
        let _ = hud.layout_digest();
    }
}
