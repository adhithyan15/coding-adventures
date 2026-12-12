# DAW01 — Envelope, LFO & Acyclic Modulation Matrix

**Status**: V1 specification (`daw-envelope-lfo` Rust crate).

**Scope**: Pure, deterministic, real-time-safe modulation primitives for DAW
synthesis and effects:

1. **DAHDSR Envelope** — 6-stage envelope generator (Delay, Attack, Hold, Decay,
   Sustain, Release) with Linear, Exponential, and Logarithmic curve shaping,
   Retrigger / Legato / Steal voice-trigger modes, and sample-accurate
   `next_sample` / `process_block` evaluation.
2. **Multi-Stage Breakpoint Envelope (MSEG)** — Piecewise breakpoint envelope up
   to `MAX_STAGES = 32` breakpoints with monotonic time validation, per-segment
   curve shaping, optional sustain point, and optional loop segment.
3. **LFO Engine** — Low-frequency oscillator supporting Sine, Triangle, SawUp,
   SawDown, Square, and deterministic SplitMix64 Sample-and-Hold waveforms,
   Hz or tempo-synced (`BPM` + beat division) rate control, normalized phase
   offset, Unipolar/Bipolar polarity, and phase reset.
4. **Zipper-Free Parameter Smoothers** — One-pole exponential smoother and
   sample-accurate linear ramp smoother with Flush-to-Zero (FTZ) subnormal
   flushing and zero-duration guards.
5. **Acyclic Modulation Matrix** — Directed modulation router up to
   `MAX_MOD_ROUTES = 128` routes with depth and polarity clamping and iterative
   Kahn topological sort / cycle detection rejecting any modulation feedback
   cycle fail-closed.

## 1. Relationship to Existing Specs

`DAW01` sits alongside `MUS01` (`oscillator`, `pcm-audio`) and `DSP03`/`DSP04`
without depending on `dsp-filters` (`AF-04a`). It provides the control-rate and
audio-rate modulation signals consumed by synthesizers, mixers, and effects.

## 2. Hardening & Zero-CVE Guarantees

Every public entry point enforces fail-closed security boundaries:

| Constant | Value | Purpose |
|---|---|---|
| `MAX_STAGES` | `32` | Maximum breakpoints in an MSEG envelope (**CWE-400**) |
| `MAX_MOD_ROUTES` | `128` | Maximum modulation routes in a matrix (**CWE-400**) |
| `MAX_MOD_NODES` | `128` | Maximum modulation node slots in a matrix (**CWE-400**) |
| `MAX_BLOCK_FRAMES` | `65_536` | Maximum frames in a single `process_block` call (**CWE-400**) |
| `MAX_SAMPLE_RATE_HZ` | `384_000.0` | Upper sample-rate bound (**CWE-400**) |
| `MIN_SAMPLE_RATE_HZ` | `1.0` | Lower sample-rate bound preventing zero/subnormal division (**CWE-369**) |
| `MAX_STAGE_SECONDS` | `3_600.0` | Upper duration bound per envelope stage (**CWE-190 / CWE-400**) |
| `MIN_BPM` / `MAX_BPM` | `1.0` / `999.0` | Tempo bounds preventing division by zero (**CWE-369**) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ threshold flushing denormals and `-0.0` to `+0.0` (**CWE-20**) |

- **CWE-20 (Improper Input Validation)**: All floating-point inputs (`sample_rate_hz`,
  durations, sustain levels, BPM, frequencies, phases, depths, ramp targets,
  base modulation values) are checked with `.is_finite()`. `NaN`, `+Inf`,
  `-Inf`, negative times, out-of-range sustain levels (`< 0.0` or `> 1.0`),
  non-monotonic MSEG times, and non-finite outputs are rejected with
  `EnvelopeLfoError`. Subnormal values (`|x| < SUBNORMAL_THRESHOLD`) and `-0.0`
  are flushed to `+0.0`.
- **CWE-190 / CWE-369 (Integer Overflow / Division by Zero)**: Stage durations
  are converted to discrete sample counts using bounded `f64` checks followed by
  `checked_mul` / `checked_add` (`u64` / `usize`). Sample rates (`>= 1.0`),
  tempos (`>= 1.0`), and zero-duration stages (`duration == 0.0`) are guarded
  against division by zero.
- **CWE-400 (Resource Exhaustion)**: All allocations are bounded upfront by
  `MAX_STAGES`, `MAX_MOD_ROUTES`, `MAX_MOD_NODES`, and `MAX_BLOCK_FRAMES`.
- **CWE-674 / CWE-835 (Unbounded Recursion / Infinite Loops)**: Zero recursion
  anywhere in the crate. Modulation matrix cycle detection and topological
  evaluation use iterative Kahn's algorithm with explicit in-degree counts and
  bounded iteration. Any self-loop or multi-node cycle returns
  `EnvelopeLfoError::CycleDetected`.

## 3. Public API Summary

### 3.1 Errors (`EnvelopeLfoError`)
- `NonFiniteInput { field: &'static str }`
- `OutOfRange { field: &'static str, detail: String }`
- `ZeroDivision { field: &'static str }`
- `NonMonotonicTime { index: usize }`
- `InvalidLoopOrSustain { detail: String }`
- `LimitExceeded { limit: &'static str, actual: usize, max: usize }`
- `CycleDetected { source: u16, target: u16 }`
- `NonFiniteOutput`

### 3.2 DAHDSR Envelope (`DahdsrEnvelope`, `DahdsrConfig`, `DahdsrStage`, `CurveShape`, `TriggerMode`)
- `DahdsrStage`: `Idle`, `Delay`, `Attack`, `Hold`, `Decay`, `Sustain`, `Release`
- `CurveShape`: `Linear`, `Exponential`, `Logarithmic`
- `TriggerMode`:
  - `Retrigger`: resets output level to `0.0` and starts from `Delay` (or `Attack` if delay is `0.0`).
  - `Legato`: when active (`Delay`..`Sustain`), keeps current level and stage progression without restarting Attack; when in `Release`, re-enters `Attack` starting from the current output level; when `Idle`, starts normally.
  - `Steal`: starts a fresh `Delay`/`Attack` cycle while capturing the current output level as the `Attack` starting anchor so voice stealing does not click.
- Methods: `new(sample_rate_hz, config)`, `note_on()`, `note_off()`, `reset()`,
  `stage()`, `level()`, `next_sample()`, `process_block(output)`.

### 3.3 Multi-Stage Breakpoint Envelope (`MsegEnvelope`, `MsegConfig`, `MsegPoint`)
- `MsegPoint { time_seconds: f64, level: f64, curve: CurveShape }`
- Requires `2 <= points.len() <= MAX_STAGES`, `points[0].time_seconds == 0.0`,
  finite monotonic `points[i].time_seconds >= points[i - 1].time_seconds`, and
  levels in `[0.0, 1.0]`.
- Optional `sustain_index: Option<usize>` and `loop_range: Option<(usize, usize)>`
  validated within `0..points.len()` with `loop_start < loop_end`.
- Methods: `new(sample_rate_hz, config)`, `note_on()`, `note_off()`, `reset()`,
  `level()`, `is_active()`, `next_sample()`, `process_block(output)`.

### 3.4 LFO Engine (`LfoEngine`, `LfoConfig`, `LfoWaveform`, `LfoRate`, `TempoDivision`, `LfoPolarity`)
- `LfoWaveform`: `Sine`, `Triangle`, `SawUp`, `SawDown`, `Square`, `SampleAndHold`
- `LfoRate`: `Hz(f64)` or `TempoSync { bpm: f64, division: TempoDivision }`
- `LfoPolarity`: `Bipolar` (`[-1.0, 1.0]`) or `Unipolar` (`[0.0, 1.0]`)
- `SampleAndHold` uses an embedded deterministic `SplitMix64` PRNG (no external
  entropy or `rand` dependency).
- Methods: `new(sample_rate_hz, config)`, `set_rate(rate)`, `reset_phase()`,
  `phase()`, `next_sample()`, `process_block(output)`.

### 3.5 Parameter Smoothers (`OnePoleSmoother`, `LinearRampSmoother`)
- `OnePoleSmoother::new(sample_rate_hz, time_seconds, initial_value)`
- `LinearRampSmoother::new(sample_rate_hz, time_seconds, initial_value)`
- Methods: `set_target(target)`, `set_time(time_seconds)`, `reset(value)`,
  `current()`, `target()`, `is_settled()`, `next_sample()`, `process_block(output)`.

### 3.6 Acyclic Modulation Matrix (`ModulationMatrix`, `ModRoute`)
- `ModRoute { source: u16, target: u16, depth: f64, bipolar: bool }`
- `ModulationMatrix::new(node_count: usize)` (`1..=MAX_MOD_NODES`)
- `add_route(route: ModRoute)`: validates node indices, finite depth (clamped to
  `[-1.0, 1.0]`), `routes.len() < MAX_MOD_ROUTES`, and runs iterative Kahn's
  algorithm to reject cycles before mutating state.
- `evaluate(base_values: &[f64], out_values: &mut [f64])`: evaluates nodes in
  topological order, clamping bipolar values to `[-1.0, 1.0]` and unipolar
  contributions to `[0.0, 1.0]`, flushing subnormals to `+0.0`.
