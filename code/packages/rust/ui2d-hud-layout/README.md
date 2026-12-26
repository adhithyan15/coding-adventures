# `ui2d-hud-layout` (`ITEM-40`)

Pure Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, 100% pure-integer (zero `f32`/`f64`/`libm`) deterministic 2D HUD, menu, progress-bar, bitmap-text, and panel layout brick that emits directly into [`game-render-list`](../game-render-list/README.md).

## Role in the Stack

```text
  [ Game State / HUD Model ]
           │
           │  HudLayout::new(viewport_w, viewport_h, max_widgets)
           │  push_widget(Panel | MeterBar | BitmapText | MenuList)
           ▼
  [ ui2d-hud-layout ]  (9-point Anchor + checked integer placement, 0 B hot-path alloc)
           │
           │  emit_to_render_list(&mut RenderList)
           ▼
  [ game-render-list ]  (SortKey + DrawCommand + SHA-256 frame digest)
```

## Features

- **Bounded Pure-Integer Layout**: Viewport `1..=16_384`, widgets `1..=256`, menu items `<= 64`, ASCII text `<= 128` bytes.
- **9-Point Anchoring**: `TopLeft`, `TopCenter`, `TopRight`, `MiddleLeft`, `Center`, `MiddleRight`, `BottomLeft`, `BottomCenter`, `BottomRight` with signed `offset_x`/`offset_y`, `width`, `height`, `padding`, and `layer: i16`.
- **Widget Primitives**:
  - `Panel`: solid background `FillRect`, optional 1px border, optional balanced `PushClip`/`PopClip` content scissor.
  - `MeterBar`: `u64` scaled fill width (`max == 0` safe, `value > max` clamped to 100%), optional segmented tick dividers.
  - `BitmapText`: fixed-width monospace ASCII `0x20..=0x7E` glyph `DrawCommand::Sprite` emission (`CWE-117` safe).
  - `MenuList`: deterministic d-pad/keyboard navigation (`move_up`, `move_down`, `activate`, wrapping/clamping, scroll offset).
- **Zero-Alloc Hot Path**: `emit_to_render_list`, `MenuList` navigation, and `layout_digest` perform **0 B** heap allocations.

## Usage

```rust
use game_render_list::RenderList;
use ui2d_hud_layout::{
    Anchor, HudLayout, HudWidget, LayoutBox, MeterBar, Panel,
};

let mut layout = HudLayout::new(320, 240, 16).unwrap();
layout.push_widget(HudWidget::Panel(
    LayoutBox::new(Anchor::TopLeft, 8, 8, 120, 32, 2, 10),
    Panel::new(0x1018_20FF, Some(0xFFFF_FFFF), false),
)).unwrap();
layout.push_widget(HudWidget::MeterBar(
    LayoutBox::new(Anchor::TopLeft, 12, 14, 112, 10, 1, 11),
    MeterBar::new(75, 100, 0x2020_20FF, 0x00CC_44FF, None, 4).unwrap(),
)).unwrap();

let mut list = RenderList::new(128, 8).unwrap();
list.begin_frame(1, 320, 240).unwrap();
layout.emit_to_render_list(&mut list).unwrap();
let frame = list.finalize().unwrap();
assert!(!frame.is_empty());
```
