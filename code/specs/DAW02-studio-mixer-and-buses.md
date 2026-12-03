# DAW02 — Studio Mixer, Acyclic Bus Routing, Automation & True-Peak Limiter

**Status**: V1 specification (`daw-mixer` Rust crate).

**Scope**: Pure, deterministic, real-time-safe multichannel mixing, routing,
automation, and master protection primitives for the DAW audio engine:

1. **Multichannel `AudioBlock`** — Planar channel-major `f64` audio block
   bounded by `MAX_CHANNELS = 16`, `MAX_BLOCK_FRAMES = 65_536`,
   `MIN_SAMPLE_RATE_HZ = 1.0`, and `MAX_SAMPLE_RATE_HZ = 384_000.0`, with safe
   `f32` and `i16` PCM conversion/clamping helpers (**CWE-681**) and checked
   `usize` sample-count sizing (**CWE-190**).
2. **Channel Strips** — Linear and dB gain (`[-144.0, +24.0]` dB / `[0.0, 16.0]`
   linear), Mute, Solo (`Exclusive` and `Multi` solo modes), Polarity invert,
   constant-power stereo/multichannel pan (`-1.0..=1.0`, `-3 dB` center law),
   and pre/post-fader Aux Sends.
3. **Aux / Submix Buses & Acyclic Routing Graph (`StudioMixer`)** — Bounded by
   `MAX_BUSES = 32`, `MAX_STRIPS = 128`, `MAX_SENDS = 256`; iterative Kahn
   topological sort and fail-closed cycle rejection (**CWE-674 / CWE-835**)
   across both bus parent-routing and bus-to-bus aux sends, with atomic error
   paths that never partially mutate output blocks.
4. **Sample-Accurate Automation Lanes (`AutomationLane`)** — Up to
   `MAX_AUTOMATION_POINTS = 65_536` breakpoints with monotonic finite
   timestamps (`>= 0.0`, finite), `Step` / `Linear` / `Exponential` segments,
   and sample-accurate `render_block` evaluation.
5. **True-Peak Safety Limiter & Metering (`MeterDetector`, `SafetyLimiter`)** —
   Sample Peak, RMS (overflow-safe scaled computation), and 4x oversampled
   polyphase True-Peak metering, paired with a lookahead / instantaneous
   brickwall ceiling limiter with Flush-to-Zero (FTZ) denormal flushing and
   safe `f32` / `i16` narrowing (**CWE-681**).

## 1. Relationship to Existing Specs

`DAW02` complements `DAW01` (`daw-envelope-lfo`) and sits alongside `MUS01` /
`MUS02` without touching `code/packages/rust/audio-mixer-realtime/` or
`code/packages/{rust,python,typescript}/dsp-filters/` (`AF-04a`).

## 2. Hardening & Zero-CVE Guarantees

Every public entry point enforces fail-closed security boundaries:

| Constant | Value | Purpose |
|---|---|---|
| `MAX_CHANNELS` | `16` | Maximum channels per `AudioBlock` (**CWE-400**) |
| `MAX_BLOCK_FRAMES` | `65_536` | Maximum frames per `AudioBlock` / render call (**CWE-400**) |
| `MAX_SAMPLE_RATE_HZ` | `384_000.0` | Upper sample-rate bound (**CWE-400**) |
| `MIN_SAMPLE_RATE_HZ` | `1.0` | Lower sample-rate bound preventing zero/subnormal division (**CWE-369**) |
| `MAX_BUSES` | `32` | Maximum submix/aux/master buses (**CWE-400**) |
| `MAX_STRIPS` | `128` | Maximum channel strips (**CWE-400**) |
| `MAX_SENDS` | `256` | Maximum total aux sends across strips and buses (**CWE-400**) |
| `MAX_AUTOMATION_POINTS` | `65_536` | Maximum breakpoints per `AutomationLane` (**CWE-400**) |
| `MIN_GAIN_DB` / `MAX_GAIN_DB` | `-144.0` / `24.0` | Finite dB gain domain (**CWE-20**) |
| `MAX_GAIN_LINEAR` | `16.0` | Upper linear gain bound (**CWE-20**) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ threshold flushing denormals and `-0.0` to `+0.0` (**CWE-20**) |

- **CWE-20 (Improper Input Validation)**: All floating-point inputs (samples,
  sample rate, gain, dB, pan, timestamps, limiter ceiling/lookahead/release) are
  checked with `.is_finite()`. `NaN`, `±Inf`, out-of-range parameters, and
  non-monotonic automation timestamps are rejected before mutating state or
  output buffers. Subnormals (`|x| < SUBNORMAL_THRESHOLD`) and `-0.0` are
  flushed to `+0.0`.
- **CWE-369 (Divide-by-Zero)**: Zero sample rate (`0.0`), zero channels (`0`),
  zero frames (`0`), zero linear gain in `linear_to_db`, and zero-delta
  automation intervals (`dt == 0.0`) are guarded against division by zero.
- **CWE-190 (Integer Overflow)**: Buffer sizing (`channels * frames`) and
  lookahead ring buffer sizing use `checked_mul` / `checked_add` (`usize`) and
  checked `f64 -> usize` bounds checks.
- **CWE-400 (Resource Exhaustion)**: Upfront bounds (`MAX_CHANNELS`,
  `MAX_BLOCK_FRAMES`, `MAX_BUSES`, `MAX_STRIPS`, `MAX_SENDS`,
  `MAX_AUTOMATION_POINTS`, `MAX_LOOKAHEAD_SECONDS = 0.02`) prevent unbounded
  allocation.
- **CWE-674 / CWE-835 (Unbounded Recursion / Infinite Loops)**: Zero recursion
  anywhere in the crate. Bus routing cycle detection and topological sorting use
  iterative Kahn's algorithm with explicit in-degree counts; any self-loop or
  multi-hop routing cycle returns `MixerError::CycleDetected` atomically without
  mutating the mixer graph.
- **CWE-681 (Incorrect Conversion between Numeric Types)**: Narrowing
  `f64 -> f32` and `f64 -> i16` explicitly reject `NaN`/`±Inf`, flush
  subnormals/`-0.0`, clamp to finite/audio range, and round+clamp before
  integer casting.
- **Atomic Error Paths**: Every mutating operation (`AudioBlock::from_*`,
  `to_interleaved_*`, `accumulate_from`, `StudioMixer::process`,
  `SafetyLimiter::process_block`, `AutomationLane::render_block`) validates all
  inputs and outputs before committing state or touching caller output slices.

## 3. Public API Summary

### 3.1 Errors (`MixerError`)
- `NonFiniteInput { field: &'static str }`
- `OutOfRange { field: &'static str, detail: String }`
- `ZeroDivision { field: &'static str }`
- `ZeroDimension { field: &'static str }`
- `LimitExceeded { limit: &'static str, actual: usize, max: usize }`
- `CheckedOverflow { context: &'static str }`
- `DimensionMismatch { expected: String, actual: String }`
- `NonMonotonicTime { index: usize }`
- `CycleDetected { source: usize, target: usize }`
- `InvalidRouting { detail: String }`
- `NonFiniteOutput`

### 3.2 `AudioBlock` (`src/block.rs`)
- Planar channel-major `f64` buffer (`channels`, `frames`, `sample_rate_hz`).
- `new`, `from_channels`, `from_interleaved_f64`, `from_interleaved_f32`,
  `to_interleaved_f64`, `to_interleaved_f32`, `to_interleaved_f32_finite`,
  `to_interleaved_i16`, `accumulate_from`, `copy_from`, `clear`, `channel`,
  `channel_mut`.

### 3.3 Channel Strips & Aux Sends (`src/strip.rs`)
- `SoloMode`: `Exclusive`, `Multi`
- `AuxSend`: `bus_index`, `level_linear`, `pre_fader`
- `ChannelStrip`: `gain_linear`, `mute`, `solo`, `polarity_invert`, `pan`,
  `target_bus`, `sends`.
- `constant_power_gains(pan: f64) -> Result<(f64, f64), MixerError>`
- Pre-fader aux sends tap post-polarity, pre-fader/pre-mute/pre-pan; post-fader
  aux sends and main bus output tap post-polarity, post-fader, post-mute/solo,
  post-pan.

### 3.4 Studio Mixer & Acyclic Bus Graph (`src/graph.rs`)
- `Bus` with gain, mute, polarity, unity-center pan, optional `parent_bus`,
  optional `sends`, and optional `SafetyLimiter`.
- `StudioMixer::new(channels, frames, sample_rate_hz, bus_count)`: creates
  `bus_count` buses (`1..=MAX_BUSES`), with bus `0` as the default Master root.
- `add_strip`, `strip`, `set_strip_gain_linear`, `set_strip_gain_db`,
  `set_strip_mute`, `set_strip_polarity_invert`, `set_strip_pan`,
  `set_strip_target_bus`, `add_strip_send`, `set_strip_solo(idx, solo, SoloMode)`,
  `set_bus_parent`, `add_bus_send`, `topo_order`, `process(&[AudioBlock], &mut AudioBlock)`.

### 3.5 Sample-Accurate Automation (`src/automation.rs`)
- `AutomationCurve`: `Step`, `Linear`, `Exponential`
- `AutomationPoint`: `time_seconds`, `value`, `curve`
- `AutomationLane`: sorted monotonic points up to `MAX_AUTOMATION_POINTS`,
  `value_at_time(t)` (clamped to first/last value outside breakpoint span), and
  `render_block(start_time_seconds, sample_rate_hz, out)`.

### 3.6 Metering & True-Peak Safety Limiter (`src/limiter.rs`)
- `MeterSnapshot`: `sample_peak`, `rms`, `true_peak`, `sample_peak_dbfs`,
  `true_peak_dbfs`.
- `MeterDetector`: computes sample peak, overflow-safe RMS, and 4x oversampled
  polyphase FIR True-Peak (`true_peak >= sample_peak` invariant).
- `SafetyLimiter`: lookahead (`0.0..=0.02` s) or instantaneous brickwall
  ceiling limiter (`ceiling_linear` in `(0.0, 1.0]`), smooth release envelope,
  strict output peak guarantee `|out[i]| <= ceiling_linear`, and FTZ flushing.
