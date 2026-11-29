# DAW04 — DAW Timeline, Piano-Roll Sequencer, Quantize/Swing, Tala Transport & Sample-Accurate Block Scheduler

**Status**: V1 specification (`daw-timeline` Rust crate).

**Scope**: Pure, deterministic, `#![forbid(unsafe_code)]`, zero-dependency DAW arrangement timeline, piano-roll MIDI/MPE clip model, deterministic quantize/swing engine, bar/beat/Indian-*Tala* transport with piecewise-constant and linear-ramp tempo map, and zero-allocation sample-accurate block scheduler:

1. **Non-Destructive Arrangement & Piano-Roll (`src/clip.rs`, `src/timeline.rs`)**:
   - `Timeline` bounded to `MAX_TRACKS = 128` tracks (`Audio`, `Midi`, `Instrument`, `Automation`) and `MAX_CLIPS = 8192` clip placements.
   - Track `mute` / `solo` (solo-in-place audibility) and per-track `PlacementPolicy` (`NonOverlapping` or `Layered`).
   - Immutable source clip pool (`ClipSource`: `MidiClip`, `AudioClip`, `AutomationClip`) referenced by non-destructive `ClipInstance` placements (`timeline_start_tick`, `timeline_duration_ticks`, `source_offset_ticks`, clip-level `loop_enabled` / `loop_start_tick` / `loop_length_ticks`).
   - Non-destructive arrangement edits (`split_clip`, `trim_clip`, `slip_clip`, `set_clip_loop`) operate exclusively on placement metadata and never mutate source clip buffers.
   - Piano-roll MIDI/MPE `NoteEvent { start_tick, duration_ticks, channel, note, velocity, pitch_bend_cents, timbre, pressure }` enforcing `duration_ticks >= 1`, valid 7-bit/4-bit MIDI ranges, bounded MPE bend (`±9600.0` cents), unit expression (`[0.0, 1.0]`), `MAX_EVENTS_PER_CLIP = 65_536`, and same-`(channel, note)` non-overlap invariants.
2. **Quantize & Swing Engine (`src/quantize.rs`)**:
   - Deterministic grid quantization across `1/1`, `1/2`, `1/4`, `1/8`, `1/16`, `1/32`, `1/64` with `Straight`, `Triplet`, and `Dotted` modifiers.
   - Quantize `strength in [0.0, 1.0]` and MPC-style `swing in [0.0, 0.75]`.
   - Exact overflow-safe integer tick math (`quantize_tick_swung_checked`) snapping monotonically and idempotently to the swung grid, plus non-destructive `quantize_midi_clip`.
3. **Bar / Beat / Tala Transport & Tempo Map (`src/transport.rs`)**:
   - `TransportState` (`Stopped`, `Playing`, `Paused`, `Recording`), cycle/loop region (`loop_start_tick < loop_end_tick`), and time signature (`numerator in 1..=64`, power-of-two `denominator in {1, 2, 4, 8, 16, 32}`).
   - **Indian *Tala* Beat-Cycle Grid**: Built-in presets (`Teental` 16, `Jhaptaal` 10, `Rupak` 7, `Adi` 8, `Ektaal` 12, `Dadra` 6, `Keherwa` 8) and validated `Custom` vibhag structures, computing *Avartan* (cycle), *Matra* (beat), *Vibhag* (subdivision), and *Sam* / *Tali* / *Khali* markers (`tala_position_at_tick`).
   - **Piecewise-Constant / Ramp Tempo Map**: `TempoMap` up to `MAX_TEMPO_POINTS = 65_536` supporting `Constant` and `LinearRamp` segments with `tempo_bpm in [20.0, 400.0]`, `sample_rate in [8000.0, 384000.0]`, and exact integer `ticks_to_sample_count`.
4. **Sample-Accurate Block Scheduler (`src/timeline.rs`)**:
   - `schedule_block(&mut self, block_frames, out_events)` and `advance_block` emit sample-accurate `[0, block_frames)` events (`NoteOn`, `NoteOff`, `AutomationValue`, `AudioSlice`, `LoopWrap`, `TalaMarker`) across tempo-map transitions and loop wrap boundaries with **zero heap allocation** and strict transactional atomicity.
5. **VER01 / VER04h / VER15 Control-Plane Adoption**:
   - Pure computation (`capabilities: []` in `required_capabilities.json`, verified `effect_certificate.json`, `tests/runtime_capability.rs`).
   - Warrant v1 formal spec (`code/specs/daw-timeline.warrant`, mirrored byte-identically at `code/packages/rust/daw-timeline/daw-timeline.warrant`), `evidence.bindings`, committed Warrant v2 fixture (`code/specs/fixtures/daw-timeline-warrant-v2/`), negative-control gates (`warrant_negctl.py`), and `assurance_report.json`.

## 1. Relationship to Existing Specs

`DAW04` sits alongside `DAW01` (`daw-envelope-lfo`), `DAW02` (`daw-mixer`), and `DAW03` (`midi-core`) without depending on any sibling DAW crate or touching `code/packages/{rust,python,typescript}/dsp-filters/` (`AF-04a`) or legacy `code/packages/rust/audio-mixer-realtime/`.

## 2. Hardening & Zero-CVE Guarantees

| Constant | Value | Purpose / CWE |
|---|---|---|
| `MAX_TRACKS` | `128` | Maximum tracks in a `Timeline` (**CWE-400**) |
| `MAX_CLIPS` | `8192` | Maximum source clips and clip placements (**CWE-400**) |
| `MAX_EVENTS_PER_CLIP` | `65536` | Maximum note or automation events per clip (**CWE-400**) |
| `MAX_BLOCK_FRAMES` | `65536` | Maximum audio frames per `schedule_block` call (**CWE-400**) |
| `MAX_TEMPO_POINTS` | `65536` | Maximum points in a `TempoMap` (**CWE-400**) |
| `MIN_SAMPLE_RATE_HZ` / `MAX_SAMPLE_RATE_HZ` | `8000.0` / `384000.0` | Valid sample rate range (**CWE-20 / CWE-369 / CWE-400**) |
| `MIN_TEMPO_BPM` / `MAX_TEMPO_BPM` | `20.0` / `400.0` | Valid tempo BPM range (**CWE-20 / CWE-369**) |
| `MIN_PPQN` / `MAX_PPQN` | `1` / `32767` | Valid positive PPQN timing resolution (**CWE-369**) |
| `MAX_TIME_SIG_NUM` | `64` | Maximum time-signature numerator (**CWE-20**) |
| `MAX_SWING` | `0.75` | Maximum MPC-style swing (`[0.0, 0.75]`) (**CWE-20**) |
| `MAX_TALA_MATRAS` | `128` | Maximum matras in a custom Tala cycle (**CWE-400**) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | Subnormal rejection threshold for positive validators and FTZ canonicalization (**CWE-20**) |

### CWE Hardening Summary

- **CWE-20 (Improper Input Validation)**: Every float input checks `.is_finite()`. Positive validators reject `x < SUBNORMAL_THRESHOLD` (`1.0e-30`). All stored float config/event fields canonicalize `-0.0` and `|x| < SUBNORMAL_THRESHOLD` to `+0.0`. Time-signature denominators are restricted to `{1, 2, 4, 8, 16, 32}`. Zero-duration notes/clips, overlapping same-`(channel, note)` events, and inverted loop bounds (`loop_start_tick >= loop_end_tick`) fail closed with `TimelineError`.
- **CWE-190 / CWE-369 (Integer Overflow / Divide-by-Zero)**: All tick, sample, beat, bar, avartan, and offset arithmetic uses `checked_add`, `checked_sub`, `checked_mul`, `u128` intermediates, and `u64::try_from` / `usize::try_from`. Zero divisors (`ppqn == 0`, `grid_ticks == 0`, `matra_ticks == 0`, `ticks_per_beat == 0`, `sample_rate <= 0`, `bpm <= 0`) are rejected before division.
- **CWE-400 (Resource Exhaustion)**: Track, clip, event, tempo-point, and block-frame counts are bounded upfront before allocating.
- **CWE-674 / CWE-835 / CWE-1333**: Zero recursion, zero regular expressions, and strictly monotonic bounded loops across all timeline, tempo, quantize, and scheduling paths.
- **Transactional Atomicity**: Every `&mut self` mutating method validates all inputs and capacity invariants into locals before mutating `self`. On any `Err`, `self` remains byte-for-byte unchanged.
- **Zero Real-Time Heap Allocation**: `schedule_block` writes exclusively into caller-provided `&mut [ScheduledEvent]` without performing any heap allocations (`Vec`, `Box`, `String`, etc.).

## 3. Formal Warrant Contract (`daw-timeline.warrant`)

Five pure deterministic core operations are formalized in `code/specs/daw-timeline.warrant` and verified against `daw_timeline`'s public exports via `evidence.bindings`, `warrant-corpus-gen --check`, `warrant-oracle verify-v2`, `gen_evidence --check`, `warrant_negctl.py`, and `ca-assurance-report --check`:

1. `ticks_to_sample_count(delta_ticks, ppqn, tempo_bpm_x100, sample_rate_hz) -> Result<SampleCount, TimelineError>`
2. `tick_to_bar_beat_tick(tick, ppqn, numerator, denominator) -> Result<BarBeatTick, TimelineError>`
3. `tala_position_at_tick(tick, matra_ticks, tala_matras) -> Result<TalaStep, TimelineError>`
4. `quantize_tick_swung_checked(tick, grid_ticks, strength_milli, swing_milli) -> Result<(U64, U64), TimelineError>`
5. `split_clip_bounds(clip_start, clip_duration, source_offset, split_tick) -> Result<(U64, U64), TimelineError>`
