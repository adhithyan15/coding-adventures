# game-render-list

Pure, deterministic, 100% integer (zero `f32`/`f64`/`libm`), zero-heap-allocation-hot-loop 2D render-command list, canonical SHA-256 frame digest, and `GRL1` binary wire codec (`GBL-057` / `ITEM-32`).

---

## Overview

1. **Deterministic 2D Draw Command List (`RenderList`, `DrawCommand`, `IntRect`, `SortKey`):**
   - Fixed caller-configured capacity capped at `MAX_COMMANDS = 16_384`, `MAX_CLIP_DEPTH = 32`, and bounded viewport `1..=MAX_VIEWPORT_DIM = 16_384`.
   - Pure-integer `DrawCommand` variants: `Clear`, `PushClip`, `PopClip`, `FillRect`, `TileSpan`, `Sprite`, and `Line`.
   - Auto-assigned monotonic `order: u32` inside `SortKey { layer, y_sort, order }` guarantees a strict total order so `slice::sort_unstable_by_key` runs **strictly in-place with 0 B heap allocation** and zero tie ambiguity.
   - `begin_frame(frame_id, viewport_w, viewport_h)` resets the list with **0 B heap allocation**.
   - `finalize()` enforces balanced `PushClip`/`PopClip` nesting (`RenderError::UnbalancedClipStack` on mismatch), sorts deterministically, computes a canonical `SHA-256` golden-frame digest via `coding_adventures_sha256`, and returns a read-only `FinalizedFrame`.
2. **Canonical `GRL1` Binary Wire Codec (`encode`, `decode`):**
   - Little-endian framing: `GRL1` magic (4B) + version `1` (2B) + flags `0` (2B) + `frame_id` (8B) + `viewport_w` (2B) + `viewport_h` (2B) + `command_count` (4B) + canonical records + trailing 32-byte `SHA-256` integrity digest.
   - Two-pass `decode` validates header, length, constant-time SHA-256 integrity, canonical `SortKey` ordering, and balanced clip stack before touching the destination `RenderList`, preserving the destination atomically on any error.

---

## Architectural Guarantees

- **`CAP001` (Zero Ambient Authority):** `"capabilities": []` in `required_capabilities.json`; zero filesystem, network, clock, process, environment, or thread access.
- **`CAP002` (Zero Unsafe):** `#![forbid(unsafe_code)]` and `#![deny(missing_docs)]`.
- **Zero-Allocation Hot Path (`VER07`):** Verified with `CountingAllocator` (`max_alloc_bytes: Some(0)`) in `tests/microbenchmarks.rs`.
- **26-CWE Weakness Closure (`VER15`):** `assurance-profile.json` and `assurance_report.json` record the full closure/exclusion matrix.

---

## Usage

```rust
use game_render_list::{decode, encode, DrawCommand, IntRect, RenderList};

let mut list = RenderList::new(256, 8)?;
list.begin_frame(1, 320, 240)?;
list.submit_clear(-10, 0, 0x1018_20FF)?;
list.push_clip(0, 0, IntRect::new(0, 0, 320, 240))?;
list.fill_rect(0, 10, IntRect::new(16, 16, 32, 32), 0xFF00_00FF)?;
list.submit(
    0,
    5,
    DrawCommand::Sprite {
        sheet_id: 1,
        frame_index: 0,
        dst_x: 20,
        dst_y: 24,
        width: 16,
        height: 16,
        flip_flags: 0,
        palette_bank: 0,
        tint_rgba: 0xFFFF_FFFF,
    },
)?;
list.pop_clip(0, 20)?;

let frame = list.finalize()?;
let mut wire = vec![0u8; frame.wire_len()];
let n = encode(&frame, &mut wire)?;

let mut dst = RenderList::new(256, 8)?;
let decoded = decode(&wire[..n], &mut dst)?;
assert_eq!(decoded.digest(), frame.digest());
# Ok::<(), game_render_list::RenderError>(())
```

---

## Testing

```text
cargo fmt -p game-render-list -- --check
cargo clippy --locked -p game-render-list --all-targets -- -D warnings
cargo test --locked -p game-render-list
cargo test --locked -p game-render-list --release
cargo test --locked -p coding_adventures_warrant_grammar --test v0_compat
```
