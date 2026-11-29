# window-cadence-input

Pure, deterministic high-frequency frame cadence scheduler, sub-millisecond input polling normalizer, and hardened binary input stream recorder for Rust (`UI11b`).

Part of the **Coding Adventures** substrate expansion (`GAME00` §4.2 & §8), building directly on `window-core` (`UI11`), `game-clock` (`GAME10`), and `game-input-frame` (`GBL-050`).

---

## Overview

1. **High-Frequency Frame Cadence (`CadenceScheduler`):**
   - Supports `RefreshRate::{Hz60, Hz120, Hz240, CustomHz(u16)}` bounded to `1..=1000` Hz.
   - Integrates with `game-clock` (`GAME10`) using exact integer nanosecond `tick_ns` and `frame_interval_ns` (`1_000_000_000 / hz`) with vsync phase-lock jitter snapping.
   - Prevents spiral-of-death CPU exhaustion via bounded `max_catchup_ticks` (`1..=1024`, `CWE-400`/`CWE-835`) and records `FramePacingStats` (`rendered_frames`, `sim_ticks`, `dropped_frames`, `jitter_ns`, `max_jitter_ns`, `total_dropped_ns`, `spiral_clamped_frames`).
   - Takes caller-supplied monotonic timestamps (`now_ns: u64`) with zero `std::time::Instant` or wall-clock syscalls.
2. **Sub-Millisecond Input Polling & Gamepad Normalization (`InputNormalizer`, `DeadzoneConfig`):**
   - Accepts timestamped `RawInputSample` events (`Keyboard`, `Pointer`, `Gamepad` with `i16` or `f64` axes and 32-bit button bitmasks).
   - Applies axial + radial deadzones (`[0.0, 0.95]`) and deterministic pure-arithmetic cubic response curves (`[0.0, 1.0]`) with zero `std` `libm` calls.
   - Produces `GameInputFrame` and `game_input_frame::ActionFrame` (`u16` player, 64-bit `ActionMask`, symmetric `-32767..=32767` quantized axes) with zero heap allocations.
3. **Deterministic Input Stream Recording & Binary Codec (`InputStreamRecorder`):**
   - Pre-allocated `InputStreamRecorder` capped at `MAX_STREAM_FRAMES = 65_536`.
   - Hardened `WCIS` v1 binary codec (`encode_stream_into`, `decode_stream_into`, `decode_stream_from_bytes`) enforcing magic (`WCIS`), version, reserved zero bytes, frame count cap, exact byte length (`64 + count * 80`), monotonic `event_ns`, full scalar/axis validation, and FNV-1a 64-bit checksum (`CWE-20`/`CWE-125`/`CWE-400`/`CWE-502`).
   - Bit-exact replay verifier (`replay_stream_verify`).

---

## Architectural Guarantees

- **`CAP001` (Zero Ambient Authority):** `"capabilities": []` in `required_capabilities.json`; no filesystem, network, clock, process, environment, or thread access.
- **`CAP002` (Zero Unsafe):** `#![forbid(unsafe_code)]` and `#![deny(missing_docs)]`.
- **Zero-Allocation Hot Path (`VER07`):** Verified with `CountingAllocator` (`max_alloc_bytes: Some(0)`) in `tests/microbenchmarks.rs`.
- **Atomic Rollback on `Err`:** Scheduler, normalizer, recorder, and codec validate all inputs before mutating state or caller output buffers.
- **26-CWE Weakness Closure (`VER15`):** `assurance-profile.json` and `assurance_report.json` record the full closure/exclusion matrix.

---

## Usage

```rust
use window_cadence_input::{
    encode_stream_into, decode_stream_from_bytes, replay_stream_verify, CadenceConfig,
    CadenceScheduler, DeadzoneConfig, ElementState, InputNormalizer, InputStreamFrame,
    InputStreamHeader, InputStreamRecorder, ModifiersState, RawInputSample, RefreshRate,
};

let cfg = CadenceConfig::cadence_config_from_refresh(RefreshRate::Hz120)?;
let dz = DeadzoneConfig::deadzone_default();
let mut sched = CadenceScheduler::scheduler_from_config(cfg)?;
let mut norm = InputNormalizer::normalizer_new(0, dz)?;
norm.normalizer_bind_scancode(0x39, 0)?;

let header = InputStreamHeader::stream_header_new(&cfg, dz, 0)?;
let mut recorder = InputStreamRecorder::stream_recorder_with_capacity(header, 16)?;

let _ = sched.scheduler_step(1_000_000_000)?;
let step = sched.scheduler_step(1_008_333_333)?;
let frame = norm.normalizer_process_batch(
    1,
    &[RawInputSample::sample_keyboard(
        1_008_333_333,
        0,
        0x39,
        ElementState::Pressed,
        ModifiersState::default(),
    )],
)?;
recorder.stream_recorder_push(InputStreamFrame::stream_frame_new(
    frame,
    step.sim_ticks_to_run,
    step.should_present,
    step.spiral_clamped,
)?)?;

let mut buf = vec![0_u8; recorder.stream_recorder_encoded_len()?];
let n = encode_stream_into(&recorder, &mut buf)?;
let decoded = decode_stream_from_bytes(&buf[..n])?;
let report = replay_stream_verify(&decoded)?;
assert_eq!(report.frames_verified, 1);
# Ok::<(), window_cadence_input::CadenceInputError>(())
```

---

## Testing

```text
cargo test --locked -p window-cadence-input -- --nocapture
cargo test --locked -p window-cadence-input --release -- --nocapture
cargo clippy -p window-cadence-input --all-targets -- -D warnings
cargo test -p coding_adventures_warrant_grammar --test v0_compat
```
