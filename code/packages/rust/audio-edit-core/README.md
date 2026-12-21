# audio-edit-core

Pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]` Rust crate implementing **AUD01**: an Audacity/Audition-style non-destructive audio clip editor backed by a piece-table timeline.

## Features

- **Immutable Backing Audio Buffers (`buffer`)**:
  - [`AudioSource`] validates sample rates (`[8000, 384000]` Hz), uniform channel lengths across `1..=16` channels (`MAX_CHANNELS = 16`), non-empty bounded lengths (`<= MAX_TOTAL_FRAMES`), and finite FTZ-canonicalized `f64` samples (`SUBNORMAL_THRESHOLD = 1.0e-30`).
- **Non-Destructive Piece-Table Timeline (`edit`, `document`)**:
  - [`AudioDocument`] manages [`AudioPiece::Source`] (`SourceSpan`), [`AudioPiece::Silence`], and [`AudioPiece::Crossfade`] nodes with checked `u64` frame arithmetic (`CWE-190/191`), automatic coalescing of adjacent compatible spans, and strict upfront caps (`MAX_BUFFERS = 4096`, `MAX_PIECES = 65536`, `MAX_TOTAL_FRAMES = 2^28`, `MAX_UNDO_DEPTH = 256`, `MAX_XFADE_FRAMES = 1048576`, `MAX_SNAP_WINDOW = 16384`, `MAX_RENDER_FRAMES = 1048576`, `MAX_XFADE_DEPTH = 32`).
- **Transactional Edits & Bounded Undo/Redo**:
  - `cut`, `copy`, `paste`, `split`, `trim`, `silence`, `reverse`, `invert`, `apply_fade` (`FadeIn`/`FadeOut`), `crossfade_join` (`Linear`/`EqualPower`/`SCurve`), `snap_to_zero_crossing` (with deterministic leftward tie-break), `undo`, and `redo` commit atomically on success and leave the document untouched on error.
- **Chunked Render & PCM WAV Export (`render`)**:
  - `render_range` produces `[channel][frame]` finite FTZ `f64` samples and `export_wav_bytes` serializes canonical 16-bit PCM RIFF/WAVE bytes via `pcm-audio`.

## Assurance & Verification

`audio-edit-core` adopts `VER01` / `VER04h` / `VER15`:
- Pure computation (`required_capabilities.json` declares `[]`, verified by `ca-capability-analyzer`, `effect_certificate.json`, and `tests/runtime_capability.rs`).
- Formal specification in `code/specs/audio-edit-core.warrant` (mirrored byte-for-byte at `audio-edit-core.warrant`), bound via `evidence.bindings`, verified by `tests/warrant_evidence.rs`, `warrant_negctl.py` fault-injection gates, `warrant-oracle check`, and `assurance_report.json`.
