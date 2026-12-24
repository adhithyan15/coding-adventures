# input2d-action-map

Pure, deterministic, 100% integer (zero `f32`/`f64`/`libm`), zero-heap-allocation 2D action-binding table, frame-accurate edge/buffer/coyote tracker, and canonical `GIN1` binary codec (`ITEM-45`).

---

## Overview

1. **Fixed-Capacity Action-Binding Table (`ActionMap`):**
   - Supports up to `MAX_ACTIONS = 32` logical `ActionId`s (`u8` `< 32`) and `MAX_BINDINGS = 64` `(ActionId, RawCode)` bindings (`u16` `<= 4095`) with multi-key bindings and canonical `(action, code)` ordering.
   - Zero-allocation `step(&[RawCode], tick)` and `step_mask(u64, tick)` state updates.
   - Digital 4-way (`axis4`) and 8-way (`axis8`) directional axis extraction (`Axis2D` with `i8` in `-1..=1`), cancelling simultaneous opposite inputs cleanly to `0`.
2. **Frame-Accurate Edge, Buffer & Coyote Semantics:**
   - `is_down`, `just_pressed`, `just_released`, `held_ticks` (saturating at `u32::MAX`, `CWE-190` safe).
   - `consume_buffered(action, buffer_ticks)` for one-shot jump/action buffering using `checked_sub` (`CWE-190` safe at `u32::MAX` ticks).
   - `coyote_window(grounded, last_grounded_tick, current_tick, coyote_ticks)` pure-integer helper.
3. **Canonical Little-Endian `GIN1` Codec & `input_digest()`:**
   - `encode_frame` / `decode_frame` (`52..=MAX_FRAME_BYTES = 4096`) and bounded `encode_stream` / `decode_stream` (`<= MAX_STREAM_FRAMES = 4096`) with trailing FIPS 180-4 SHA-256 checksums.
   - Atomic destination preservation on decode error.
   - Deterministic `input_digest() -> [u8; 32]` via `coding_adventures_sha256`.

---

## Architectural Guarantees

- **`CAP001` (Zero Ambient Authority):** `"capabilities": []` in `required_capabilities.json`; no filesystem, network, clock, process, environment, or threading access.
- **`CAP002` (Zero Unsafe & Zero Floats):** `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, and 100% pure integer arithmetic.
- **Zero-Allocation (`VER07`):** Verified with `CountingAllocator` (`max_alloc_bytes: Some(0)`) in `tests/microbenchmarks.rs`.
- **26-CWE Weakness Closure (`VER15`):** `assurance-profile.json` and `assurance_report.json` record the full closure/exclusion matrix.

---

## Usage

```rust
use input2d_action_map::{
    coyote_window, decode_frame, encode_frame, ActionMap, InputFrame,
};

let mut map = ActionMap::new();
map.bind(0, 32)?; // Jump -> Space (32)
map.bind(1, 65)?; // Left -> A (65)
map.bind(2, 68)?; // Right -> D (68)

map.step(&[32, 68], 10)?;
assert!(map.just_pressed(0)?);
assert_eq!(map.held_ticks(0)?, 1);
assert_eq!(map.axis8(3, 4, 1, 2)?.x, 1);
assert!(map.consume_buffered(0, 4)?);
assert!(!map.consume_buffered(0, 4)?);
assert!(coyote_window(false, 8, 10, 4));

let frame = map.to_frame(&[32, 68])?;
let mut wire = [0_u8; 256];
let len = encode_frame(&frame, &mut wire)?;
let mut decoded = InputFrame::new();
decode_frame(&wire[..len], &mut decoded)?;
assert_eq!(decoded, frame);
# Ok::<(), input2d_action_map::InputError>(())
```

---

## Testing

```text
cargo fmt -p input2d-action-map -- --check
cargo clippy --locked -p input2d-action-map --all-targets -- -D warnings
cargo test --locked -p input2d-action-map --release
cargo test --locked -p coding_adventures_warrant_grammar --test v0_compat
```
