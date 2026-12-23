# Changelog

## 0.1.0 — AUD09 / AUD-W19B-C

- Added `audio-midi-editing` crate (`#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, `"capabilities": []`) with specification `code/specs/AUD09-audio-midi-editing.md` and Warrant v1 contract `audio-midi-editing.warrant`.
- Added headless `PianoRollNote` and `O(N)` `midi-core` `MidiFile`/`MidiTrack` MPE bridge (`notes_to_midi_file`, `midi_track_to_notes`).
- Added grid quantization, arbitrary `actual:normal` tuplets, MPC-style swing, and repeating `GrooveTemplate` support (`grid_ticks_checked`, `quantize_tick_swung_checked`, `quantize_and_apply_groove`).
- Added deterministic `SplitMix64` humanizer (`humanize_notes`), chord generator (`generate_chord`), and multi-octave arpeggiator (`arpeggiate`) capped at `MAX_EVENTS = 500_000`.
- Added Western 12-TET and `indian-music-theory` 22-Shruti / *Thaat* / 72-*Melakarta* / *Raga* scale-snap (`snap_notes_to_scale`) supporting both 12-TET MIDI and MPE microtonal offsets.
- Added strictly iterative stack-based Ramer-Douglas-Peucker curve thinning (`thin_curve_rdp`) and `Linear`/`Smoothstep`/`CubicCatmullRom` curve interpolation (`interpolate_curve`, `resample_curve_uniform`).
- Added audio-to-MIDI transcription (`transcribe_audio_to_notes`, `transcribe_frames_to_notes`) bridging `coding_adventures_music_analysis` to `midi-core`.
- Added non-rollback `WorkBudget` + cumulative `MAX_ALLOC_BYTES` accounting, hostile-input tests (`tests/test_hostile_inputs.rs`), deterministic SplitMix64 PBT (`tests/test_pbt.rs`), capability proof (`src/capabilities.rs`, `effect_certificate.json`), and runtime capability test (`tests/runtime_capability.rs`).
