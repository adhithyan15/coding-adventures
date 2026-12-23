# `audio-midi-editing` (`AUD09`)

Pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`,
strictly headless (`"capabilities": []`) Rust library for piano-roll MIDI/MPE
editing, rhythmic groove/quantization, deterministic humanization, chord and
arpeggio generation, Western and Indian classical 22-Shruti / Raga scale
snapping, iterative Ramer-Douglas-Peucker MPE/CC curve thinning and
interpolation, and audio-to-MIDI transcription.

## Architecture & Stack Integration

- `midi-core` (`DAW03`): `MidiFile`, `MidiTrack`, `ChannelMessage`,
  `MpeConfiguration`, `semitones_to_pitch_bend_14`, `bpm_to_us_per_quarter`.
- `indian-music-theory` (`IND01`): 22-Shruti exact rationals (`shruti_info`),
  10 Hindustani *Thaats*, 72 Carnatic *Melakartas*, and canonical *Ragas*
  (*Aroha* / *Avaroha*).
- `coding_adventures_music_analysis` (`MUS08`): spectral flux / wavelet onset
  detection (`detect_onsets`), YIN/HPS fundamental pitch tracking, and
  `frequency_to_note`.

## Usage Example

```rust
use audio_midi_editing::{
    generate_chord, grid_ticks_checked, quantize_and_apply_groove, snap_notes_to_scale,
    thin_curve_rdp, ChordQuality, CurvePoint, GridDivision, GrooveTemplate, RagaDirection,
    ScaleSnapMode, TupletRatio, TuningOutputMode, WorkBudget,
};
use indian_music_theory::RagaId;

let mut budget = WorkBudget::default_max();
let grid = grid_ticks_checked(480, GridDivision::Eighth, Some(TupletRatio::triplet())).unwrap();
let groove = GrooveTemplate::mpc_swing(grid, 0.5, 1.0).unwrap();
let chord = generate_chord(60, &ChordQuality::Major7, 0, 0, 240, 1, 100, 0, &mut budget).unwrap();
let grooved = quantize_and_apply_groove(&chord, grid, &groove, false, &mut budget).unwrap();

let snapped = snap_notes_to_scale(
    &grooved,
    &ScaleSnapMode::Raga {
        tonic_sa_midi: 60,
        raga_id: RagaId::Yaman,
        direction: RagaDirection::Both,
    },
    TuningOutputMode::MpeShrutiMicrotonal {
        sa_hz: 261.625_565_300_598_6,
        bend_range_semitones: 48,
    },
    &mut budget,
)
.unwrap();
assert_eq!(snapped.len(), 4);

let curve = vec![
    CurvePoint::new(0, 0.0).unwrap(),
    CurvePoint::new(120, 64.0).unwrap(),
    CurvePoint::new(240, 128.0).unwrap(),
];
let thinned = thin_curve_rdp(&curve, 0.5, &mut budget).unwrap();
assert_eq!(thinned.len(), 2);
```

## Security & Verification

- Specification: `code/specs/AUD09-audio-midi-editing.md`
- Warrant v1 contract: `code/specs/audio-midi-editing.warrant` (byte-identical
  to `audio-midi-editing.warrant`)
- Zero-CVE `WorkBudget` with non-rollback work + cumulative `MAX_ALLOC_BYTES`
  tracking, `MAX_EVENTS = 500_000`, `CWE-674`/`CWE-835` iterative RDP, and FTZ
  `1e-30` canonicalization.
