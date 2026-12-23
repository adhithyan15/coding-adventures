# AUD09 — Headless Audio/MIDI Editing, Scale/Raga Snap, Curve Thinning & Transcription (`audio-midi-editing`)

**Status**: V1 specification (`audio-midi-editing` Rust crate).

**Scope**: Pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, strictly headless (`"capabilities": []`) MIDI/MPE piano-roll editing, rhythmic groove/quantize/humanize, chord/arpeggiator generation, Western & 22-Shruti/Raga scale snapping, iterative MPE/CC curve thinning & interpolation, and audio-to-MIDI transcription crate bridging `midi-core`, `indian-music-theory`, and `music-analysis`.

1. **Bounded Domain, `WorkBudget` & Memory Discipline (`src/error.rs`, `src/budget.rs`)**:
   - Upfront security caps against resource exhaustion, algorithmic complexity, stack overflow, and integer overflow (**CWE-20 / CWE-190 / CWE-369 / CWE-400 / CWE-407 / CWE-674 / CWE-835**):
     - `MAX_EVENTS = 500_000` (matching `midi-core::MAX_EVENTS`)
     - `MAX_TRACKS = 128` (matching `midi-core::MAX_TRACKS`)
     - `MAX_CHORD_VOICES = 16`
     - `MAX_GROOVE_STEPS = 1_024`
     - `MAX_CURVE_POINTS = 500_000`
     - `MAX_INTERP_POINTS = 500_000`
     - `MAX_AUDIO_SAMPLES = 16_777_216` (matching `music_analysis::MAX_SAMPLES`)
     - `MIN_PPQN = 1`, `MAX_PPQN = 32_767`
     - `MIN_BPM = 1.0`, `MAX_BPM = 1_000.0`
     - `MIN_SAMPLE_RATE_HZ = 1_000.0`, `MAX_SAMPLE_RATE_HZ = 192_000.0` (audio transcription bound matching `music_analysis`)
     - `MAX_TICK = 1_000_000_000_000`
     - `MAX_SWING_RATIO = 0.75`
     - `MAX_HUMANIZE_TIMING_TICKS = 131_068`, `MAX_HUMANIZE_VELOCITY = 127`, `MAX_HUMANIZE_DURATION_TICKS = 131_068`
     - `MAX_MPE_BEND_RANGE_SEMITONES = 96`, `DEFAULT_MPE_BEND_RANGE_SEMITONES = 48`
     - `MAX_WORK_BUDGET = 268_435_456` (`2^28` inner-loop work units)
     - `MAX_ALLOC_BYTES = 67_108_864` (64 MiB cumulative allocation cap)
     - `SUBNORMAL_THRESHOLD = 1.0e-30` (FTZ canonicalization for `-0.0` and subnormal floats)
   - **Direct `&mut WorkBudget` charging**: every processing routine validates inputs, checks `budget.check_available(...)` and `budget.check_alloc(...)` upfront before scanning or allocating, charges cumulative allocations and per-step loop work directly on `&mut WorkBudget`, and **never** rolls back spent work or allocation on `Err`.
   - **Numeric hygiene**: all `f64` inputs reject `NaN` / `±Inf` (`NonFiniteInput`, **CWE-20**) and flush `-0.0` and `|x| < SUBNORMAL_THRESHOLD` to `+0.0`. All tick and sample conversions use checked `u64`/`i64`/`u128`/`i128` arithmetic (**CWE-190 / CWE-369**). Zero `O(N^2)` full-buffer clones.

2. **Headless Piano-Roll & `midi-core` Bridge (`src/note.rs`)**:
   - `PianoRollNote`: `{ start_tick, duration_ticks >= 1, channel in 0..=15, note in 0..=127, velocity in 0..=127, pitch_bend_cents, timbre_cc74 in 0..=127, pressure in 0..=127 }`.
   - Checked `end_tick()` (`start_tick.checked_add(duration_ticks)` bounded `<= MAX_TICK`).
   - Bidirectional conversion to/from `midi_core::MidiTrack` / `midi_core::MidiFile` using `midi_core::semitones_to_pitch_bend_14`, `MpeConfiguration`, and `TempoMap` / `bpm_to_us_per_quarter`, enforcing `<= MAX_EVENTS` and deterministic `(tick, channel, order)` sorting.

3. **Groove Templates & Grid Quantization (`src/quantize.rs`)**:
   - `GridDivision` (`Whole`, `Half`, `Quarter`, `Eighth`, `Sixteenth`, `ThirtySecond`, `SixtyFourth`) with optional `TupletRatio { actual_notes, normal_notes }` (`1..=64`).
   - `grid_ticks_checked(ppqn, division, tuplet)` in exact `u128` arithmetic, rejecting zero-tick resolutions (**CWE-369**).
   - `quantize_tick_swung_checked(tick, grid_ticks, strength_milli, swing_milli)` in exact `u128` arithmetic: MPC-style swing (`swing_milli in 0..=750`, delaying odd steps by `round(grid_ticks * swing_milli / 1000)`) and pull strength (`0..=1000`). Strictly idempotent at `strength_milli == 1000` and bounded within `grid_ticks` of input.
   - `GrooveTemplate`: repeating `1..=MAX_GROOVE_STEPS` pattern of `(timing_offset_ticks, velocity_scale, duration_scale)` plus `swing_ratio in [0.0, 0.75]` and `strength in [0.0, 1.0]`.
   - `quantize_and_apply_groove(notes, grid_ticks, groove, quantize_duration, &mut budget)` applies quantization and groove offsets with checked tick/velocity/duration clamping.

4. **Deterministic SplitMix64 Humanizer (`src/rng.rs`, `src/humanize.rs`)**:
   - Self-contained `SplitMix64` PRNG (`0x9e3779b97f4a7c15`, `0xbf58476d1ce4e5b9`, `0x94d049bb133111eb`, unbiased rejection sampling) matching `test-bootstrap::prng::SplitMix64`.
   - `humanize_notes(notes, &HumanizeConfig, &mut budget)`: deterministic bounded jitter for `start_tick` (`±timing_jitter_ticks`, clamped `0..=MAX_TICK`), `velocity` (`±velocity_jitter`, preserving `>= 1` for non-zero velocities when configured), and `duration_ticks` (`±duration_jitter_ticks`, clamped `>= 1` and `<= MAX_TICK`).

5. **Chord Generator & Arpeggiator (`src/chord_arp.rs`)**:
   - `ChordQuality`: `Major`, `Minor`, `Diminished`, `Augmented`, `Sus2`, `Sus4`, `Dominant7`, `Major7`, `Minor7`, `Minor7Flat5`, `Diminished7`, `Add9`, `Power5`, and `Custom(Vec<i8>)` (`1..=MAX_CHORD_VOICES`, offsets in `-48..=48`).
   - `generate_chord(...)`: supports inversions (`0..=voices-1`), optional strum delay per voice, checked MIDI `0..=127` bounds, and `WorkBudget` accounting.
   - `ArpDirection`: `Up`, `Down`, `UpDown`, `DownUp`, `AsPlayed`, `Random(u64)` (deterministic `SplitMix64`).
   - `arpeggiate(notes, &ArpConfig, &mut budget)`: octave expansion `1..=8`, step rate `>= 1` tick, gate `(0.0, 2.0]`, strictly capped output `<= total_steps <= MAX_EVENTS`.

6. **Scale-Snap: Western & 22-Shruti / Raga Lock (`src/scale_snap.rs`)**:
   - `WesternScale`: 14 canonical scales/modes (`Major`, `NaturalMinor`, `HarmonicMinor`, `MelodicMinor`, `Dorian`, `Phrygian`, `Lydian`, `Mixolydian`, `Locrian`, `PentatonicMajor`, `PentatonicMinor`, `Blues`, `WholeTone`, `Chromatic`).
   - Indian Classical bridges to `indian-music-theory`:
     - `Thaat { tonic_sa_midi, thaat: indian_music_theory::Thaat }`
     - `Melakarta { tonic_sa_midi, melakarta_number: u8 }` (`1..=72`)
     - `Raga { tonic_sa_midi, raga_id: indian_music_theory::RagaId, direction: RagaDirection }`
     - `CustomShrutis { tonic_sa_midi, shruti_indices }` (`1..=22` indices in `0..22`)
   - `TuningOutputMode`:
     - `TwelveTetMidi`: snaps to nearest allowed 12-TET pitch in `0..=127` with `pitch_bend_cents = 0.0`.
     - `MpeShrutiMicrotonal { sa_hz, bend_range_semitones }`: resolves exact 22-Shruti rational ratios (`p/q` via `indian_music_theory::shruti_info`) to exact cent targets, emitting nearest MIDI base note `0..=127` and residual `pitch_bend_cents in [-50.0, 50.0]`. Strictly idempotent under repeated snapping.

7. **Iterative MPE/CC Curve Thinning (RDP) & Interpolation (`src/curve.rs`)**:
   - `thin_curve_rdp(points, epsilon, &mut budget)`: strictly **iterative** stack-based Ramer-Douglas-Peucker (**CWE-674** zero recursion, explicit `steps <= 2 * N` guard **CWE-835**), monotonic non-decreasing tick validation, collinear/coincident-endpoint safe (**CWE-369**), endpoint preservation, and `<= epsilon` perpendicular error bound for every dropped point; inner distance loop charges `&mut WorkBudget` so worst-case `O(N^2)` adversarial staircases fail closed deterministically.
   - `interpolate_curve(points, sample_ticks, kind, &mut budget)` & `resample_curve_uniform(points, step_ticks, kind, &mut budget)`: `Linear`, `Smoothstep`, and `CubicCatmullRom` interpolation in `O(N + M)` time, finite/FTZ checked outputs.

8. **Audio-to-MIDI Transcription (`src/transcribe.rs`)**:
   - `transcribe_audio_to_notes(samples, sample_rate_hz, &AudioTranscriptionConfig, &mut budget)`: validates sample buffer & parameters upfront, charges `WorkBudget`, calls `music_analysis::{detect_onsets, yin_pitch, hps_pitch, frequency_to_note, rms_energy}`, optionally snaps via `ScaleSnapMode`, and produces `Vec<PianoRollNote>` + `midi_core::MidiFile` (`<= MAX_EVENTS`).
   - `transcribe_frames_to_notes(frames, &FrameTranscriptionConfig, &mut budget)`: deterministic onset/pitch-Hz/RMS frame -> `PianoRollNote` converter.

9. **Exact-Domain Warrant Contract (`code/specs/audio-midi-editing.warrant`)**:
   Eight pure integer-domain invariants formalized in Warrant v1 using `Nat` domains (`Nat | x <= N`) and checked with `warrant-grammar --test v0_compat` and `warrant-oracle check`.

## CWE Hardening Summary

| Constant / Mechanism | Value / Rule | Purpose / CWE |
|---|---|---|
| `MAX_EVENTS` / `MAX_CURVE_POINTS` | `500_000` | Event & curve allocation cap (**CWE-400**) |
| `MAX_ALLOC_BYTES` | `67_108_864` (64 MiB) | Cumulative allocation cap on `WorkBudget` (**CWE-400 / CWE-789**) |
| `MAX_WORK_BUDGET` | `268_435_456` (`2^28`) | Non-rollback per-session work cap (**CWE-400 / CWE-407**) |
| Iterative RDP stack + step cap | `steps <= 2 * N` | Zero recursion & bounded loop termination (**CWE-674 / CWE-835**) |
| Checked `u64`/`u128`/`i128` math | `checked_add`/`mul`/`div` | Zero tick/sample overflow & zero division (**CWE-190 / CWE-369**) |
| `SUBNORMAL_THRESHOLD` & finite check | `1.0e-30` FTZ | Reject `NaN`/`±Inf` and flush subnormals/`-0.0` (**CWE-20**) |
