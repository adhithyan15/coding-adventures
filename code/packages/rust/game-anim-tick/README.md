# game-anim-tick

Pure, deterministic, 100% integer (zero `f32`/`f64`/`libm`), zero-heap-allocation-hot-loop 2D sprite animation clip bank, tick-based player, frame-event/hitbox emitter, and finite state machine (`GBL-056` / `ITEM-29b`).

---

## Overview

1. **Bounded Clip Bank (`AnimBank`, `AnimClip`, `AnimFrame`, `AnimBox`, `LoopMode`):**
   - Supports `LoopMode::{OnceHold, Loop, PingPong}`.
   - Each `AnimFrame` carries `sprite_tile`, `duration_ticks >= 1`, `offset_x_px`, `offset_y_px`, `flip_x`, `flip_y`, `event_tag` (`0` = none, `1..=65535` = fired on frame entry), and `hitbox: AnimBox { x, y, w, h }`.
   - Contiguous pre-allocated `AnimBank` capped at `MAX_CLIPS = 256`, `MAX_FRAMES_PER_CLIP = 256`, and `MAX_TOTAL_FRAMES = 16_384`, reusable across thousands of entities.
2. **Compact Zero-Alloc Player (`AnimPlayer`):**
   - `Copy`, `size_of::<AnimPlayer>() <= 64` bytes (24 bytes on 64-bit targets).
   - Pure-integer rational speed scaling `speed_num / speed_den` (`1..=16`) with an exact sub-tick accumulator so `step(a)` then `step(b)` is bit-for-bit identical to `step(a + b)`.
   - `step(bank, delta_ticks, out_events)` bounds `delta_ticks <= MAX_STEP_TICKS (10_000)` (`CWE-835`), emits frame-entry `AnimEvent`s in chronological order, handles 1-frame and 2-frame `PingPong` cleanly, and atomically rolls back both `self` and `out_events` on error.
3. **Deterministic State Machine (`AnimStateMachine`):**
   - Fixed-capacity inline storage (`<= MAX_STATES = 64`, `<= MAX_TRANSITIONS = 256`) with sorted `(from_state, trigger_id)` lookup and optional `on_finish_state` auto-transition for one-shot clips.
   - Zero heap allocations on `trigger` and `step_with_auto_transition`.

---

## Architectural Guarantees

- **`CAP001` (Zero Ambient Authority):** `"capabilities": []` in `required_capabilities.json`; zero filesystem, network, clock, process, environment, or thread access.
- **`CAP002` (Zero Unsafe):** `#![forbid(unsafe_code)]` and `#![deny(missing_docs)]`.
- **Zero-Allocation Hot Path (`VER07`):** Verified with `CountingAllocator` (`max_alloc_bytes: Some(0)`) in `tests/microbenchmarks.rs`.
- **26-CWE Weakness Closure (`VER15`):** `assurance-profile.json` and `assurance_report.json` record the full closure/exclusion matrix.

---

## Usage

```rust
use game_anim_tick::{
    AnimBank, AnimBox, AnimEvent, AnimFrame, AnimPlayer, AnimStateMachine, AnimStateSpec,
    LoopMode,
};

let mut bank = AnimBank::new();
let idle_clip = bank.add_clip(
    LoopMode::Loop,
    &[
        AnimFrame::new(0, 4, 0, 0, false, false, 0, AnimBox::new(-4, -8, 8, 16))?,
        AnimFrame::new(1, 4, 0, 0, false, false, 0, AnimBox::new(-4, -8, 8, 16))?,
    ],
)?;
let attack_clip = bank.add_clip(
    LoopMode::OnceHold,
    &[
        AnimFrame::new(10, 2, 2, 0, false, false, 101, AnimBox::new(4, -6, 12, 8))?,
        AnimFrame::new(11, 2, 4, 0, false, false, 102, AnimBox::new(6, -6, 14, 8))?,
    ],
)?;

let mut sm = AnimStateMachine::new(
    &bank,
    &[
        AnimStateSpec::new(idle_clip, None),
        AnimStateSpec::new(attack_clip, Some(0)),
    ],
    0,
)?;
sm.add_transition(&bank, 0, 1, 1, attack_clip, true)?;

let mut player = sm.sync_player(&bank)?;
let outcome = sm.trigger(&mut player, &bank, 1)?;
assert!(outcome.transitioned);

let mut events = [AnimEvent { clip_id: 0, frame_index: 0, event_tag: 0, tick_offset: 0 }; 8];
let summary = sm.step_with_auto_transition(&mut player, &bank, 4, &mut events)?;
assert_eq!(sm.current_state(), 0);
assert_eq!(summary.events_emitted, 1);
# Ok::<(), game_anim_tick::AnimError>(())
```

---

## Testing

```text
cargo fmt -p game-anim-tick -- --check
cargo clippy --locked -p game-anim-tick --all-targets -- -D warnings
cargo test --locked -p game-anim-tick
cargo test --locked -p game-anim-tick --release
cargo test --locked -p coding_adventures_warrant_grammar --test v0_compat
```
