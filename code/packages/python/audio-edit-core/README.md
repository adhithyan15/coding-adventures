# coding-adventures-audio-edit-core

Pure Python parity port of `AUD01` (`audio-edit-core`): deterministic non-destructive audio clip and region editing backed by a piece-table timeline.

## Features

- **Immutable Backing Buffers (`AudioSource`, `BufferId`)**: Validates `sample_rate_hz` in `[8_000, 384_000]` Hz, `1..=16` channels, finite samples bounded by `MAX_SAMPLE_AMPLITUDE = 1.0e6`, and FTZ canonicalization (`-0.0` and `|x| < 1e-30` flushed to `+0.0`).
- **Piece-Table Timeline (`AudioDocument`, `AudioPiece`)**: Non-destructive `cut`, `copy`, `paste`, `split`, `trim`, `silence`, `reverse`, `invert`, `apply_fade`, `crossfade_join` (`Linear`, `EqualPower`, `SCurve`), and automatic adjacent span coalescing.
- **NLE Region Edits & Comping**: `slip`, `ripple_delete`, `ripple_insert`, `roll_edit`, `slide`, and gap-free `comp_takes` (`CompRegion`) with optional boundary crossfades.
- **Zero-Crossing Snap & Normalization**: `snap_to_zero_crossing` with deterministic tie-breaking, chunked `peak_normalize`, and ITU-R BS.1770-4 K-weighted `loudness_normalize`.
- **Bounded Undo/Redo & Work Budget**: Transactional commits with `MAX_UNDO_DEPTH = 256` oldest eviction, `UndoRedoCommandStack`, `MAX_XFADE_DEPTH = 32` iterative evaluation (zero recursion), and `MAX_RENDER_WORK_FRAMES` render budget.
- **Canonical PCM WAV Export**: `export_wav_bytes` validates all PCM format/size bounds upfront and emits 16-bit RIFF/WAVE bytes with zero runtime dependencies.

## Usage

```python
from audio_edit_core import (
    AudioDocument,
    AudioSource,
    CrossfadeCurve,
    FadeKind,
)

src = AudioSource(48_000, [[0.2, 0.4, 0.6, 0.8]])
doc = AudioDocument.from_source(src)
doc.split(2)
doc.apply_fade(0, 4, FadeKind.FADE_IN, CrossfadeCurve.EQUAL_POWER)
samples = doc.render_range(0, 4)
wav_bytes = doc.export_wav_bytes(0, 4)
```
