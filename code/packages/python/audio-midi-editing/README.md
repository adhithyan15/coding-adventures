# coding-adventures-audio-midi-editing

Pure Python parity port of `AUD09` (`audio-midi-editing`): deterministic, zero-capability, zero-regex (`CWE-1333`), zero-runtime-dependency headless MIDI/MPE piano-roll editing, rhythmic quantization/groove/humanization, chord/arpeggiator generation, Western & 22-Shruti/Raga scale snapping, iterative RDP curve thinning & interpolation, and audio-to-MIDI transcription.

## Features

- **Piano-Roll & Self-Contained SMF/MPE Codec (`note`)**: `PianoRollNote` with MPE pitch-bend cents, CC74 slide/timbre, and channel pressure; bidirectional `notes_to_midi_file` / `midi_track_to_notes` with self-contained SMF Type 0/1/2 serializer/parser, 28-bit VLQ, `TempoMap`, and `MpeProcessor` (`RPN 0x0006` / `RPN 0x0000`).
- **Groove Templates & Grid Quantization (`quantize`)**: `GridDivision` (`1/1`..`1/64`), `TupletRatio` (`1..=64`), exact integer `quantize_tick_swung_checked` (MPC swing `[0.0, 0.75]` and pull strength `[0.0, 1.0]`), and repeating `GrooveTemplate` patterns.
- **Deterministic SplitMix64 Humanizer (`rng`, `humanize`)**: Reproducible `SplitMix64` PRNG with unbiased rejection sampling and bounded timing/velocity/duration jitter.
- **Chord Generator & Arpeggiator (`chord_arp`)**: `ChordQuality` voicings with inversions and strum offsets, plus `arpeggiate` (`Up`, `Down`, `UpDown`, `DownUp`, `AsPlayed`, `Random(seed)`) capped at `MAX_EVENTS`.
- **Western & 22-Shruti / Raga Scale-Snap (`scale_snap`)**: Snaps notes to 14 Western scales/modes or self-contained Indian classical *Thaat* (10), *Melakarta* (72), and canonical *Raga* (17) frameworks in 12-TET or microtonal MPE Shruti mode.
- **Iterative Curve Thinning (RDP) & Interpolation (`curve`)**: Strictly iterative stack-based Ramer-Douglas-Peucker (`CWE-674` / `CWE-835` safe) plus `Linear`, `Smoothstep`, and `CubicCatmullRom` resampling.
- **Audio-to-MIDI Transcription (`transcribe`)**: Self-contained STFT spectral flux + Haar DWT onset detection, YIN/HPS fundamental pitch tracking, and frame-to-note conversion with upfront `WorkBudget` & `MAX_ALLOC_BYTES` accounting.
- **Zero-CVE & Warrant Contract (`error`, `budget`, `warrant_ops`)**: Direct non-rollback `WorkBudget`, upfront sequence/type/length validation, `__post_init__` dataclass guards, FTZ `1e-30` canonicalization, and Warrant v1 exact-domain validators.
