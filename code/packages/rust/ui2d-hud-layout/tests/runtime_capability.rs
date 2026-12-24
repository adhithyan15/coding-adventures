//! Runtime capability conformance gate (`VER08b`) for `ui2d-hud-layout`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Pre-allocates compact `HudLayout` and `RenderList` instances (`< 1 MiB`)
//! during Phase A setup prior to arming `Rings::ALL` seccomp + Landlock sandboxing.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use game_render_list::RenderList;
use ui2d_hud_layout::{
    validate_menu_item_count, validate_meter_segments, validate_text_len, validate_viewport_dim,
    validate_widget_count, Anchor, BitmapText, FixedText, HudError, HudLayout, HudWidget,
    LayoutBox, MeterBar, Panel, MAX_MENU_ITEMS, MAX_METER_SEGMENTS, MAX_TEXT_LEN, MAX_VIEWPORT_DIM,
    MAX_WIDGETS,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    let mut layout = HudLayout::new(320, 240, 8).expect("layout");
    layout
        .push_widget(HudWidget::Panel(
            LayoutBox::new(Anchor::TopLeft, 4, 4, 120, 32, 2, 0),
            Panel::new(0x1018_20FF, Some(0xFFFF_FFFF), true),
        ))
        .expect("panel");
    layout
        .push_widget(HudWidget::MeterBar(
            LayoutBox::new(Anchor::TopLeft, 8, 10, 112, 8, 0, 1),
            MeterBar::new(50, 100, 0x2020_20FF, 0x00CC_44FF, None, 2).expect("meter"),
        ))
        .expect("meter");
    layout
        .push_widget(HudWidget::BitmapText(
            LayoutBox::new(Anchor::TopLeft, 8, 22, 96, 8, 0, 2),
            BitmapText::new(b"READY", 1, 8, 8, 0, 0, 0xFFFF_FFFF).expect("text"),
        ))
        .expect("text");

    let mut render_list = RenderList::new(64, 8).expect("render_list");

    Box::new(move || {
        let mut checks = Vec::with_capacity(3);

        let validators_ok = validate_viewport_dim(1).is_ok()
            && validate_viewport_dim(MAX_VIEWPORT_DIM).is_ok()
            && validate_viewport_dim(0) == Err(HudError::InvalidViewport)
            && validate_widget_count(1).is_ok()
            && validate_widget_count(MAX_WIDGETS).is_ok()
            && validate_widget_count(0) == Err(HudError::EmptyLayout)
            && validate_menu_item_count(MAX_MENU_ITEMS).is_ok()
            && validate_text_len(MAX_TEXT_LEN).is_ok()
            && validate_meter_segments(MAX_METER_SEGMENTS).is_ok();
        checks.push(check("warrant contract validators", validators_ok));

        let pipeline_ok = if render_list.begin_frame(1, 320, 240).is_ok() {
            match layout.emit_to_render_list(&mut render_list) {
                Ok(emitted) if emitted > 0 => match render_list.finalize() {
                    Ok(frame) => !frame.is_empty() && layout.layout_digest() != [0u8; 32],
                    Err(_) => false,
                },
                _ => false,
            }
        } else {
            false
        };
        checks.push(check("hud layout + render list pipeline", pipeline_ok));

        let hostile_ok = HudLayout::new(0, 240, 4) == Err(HudError::InvalidViewport)
            && FixedText::from_bytes_strict(b"bad\nlog") == Err(HudError::InvalidText);
        checks.push(check("hostile inputs rejected inside jail", hostile_ok));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/ui2d-hud-layout",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
