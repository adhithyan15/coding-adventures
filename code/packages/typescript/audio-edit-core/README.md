# @coding-adventures/audio-edit-core

Pure, deterministic, zero-dependency Audacity/Audition-style non-destructive piece-table audio clip editor core (`AUD01`).

## Features

- **Bounded Numeric Hygiene & Warrant v1 Contract**: Fail-closed `EditError` hierarchy (`INVALID_PARAMETER`, `ARITHMETIC_OVERFLOW`, `LIMIT_EXCEEDED`, `OUT_OF_BOUNDS`, `NOT_FOUND`, `EMPTY_UNDO_STACK`, `EMPTY_REDO_STACK`, `PCM_EXPORT_ERROR`), raw-bounds-before-FTZ (`1.0e-30`) float validation, and all 8 exact `bigint` (`U64`) Warrant v1 operations (`validateRangeU64`, `validateXfadeU64`, `validatePieceBudgetU64`, `validateUndoDepthU64`, `splitPieceBounds`, `cutLengthAfter`, `pasteLengthAfter`, `snapWindowBounds`).
- **Immutable Backing Buffers (`AudioSource`, `BufferId`)**: Stores defensively copied `Float64Array[]` channels (`1..=16`, `8000..=384000` Hz, `|sample| <= 1.0e6`) with native `Float64Array` brand verification and FTZ canonicalization (`-0.0` and `|x| < 1e-30` flushed to `+0.0`).
- **Non-Destructive Piece-Table Timeline (`AudioDocument`)**: `fromSource`, `compTakes` (`CompRegion` gap-free comping), `addSource`, `appendSource`, `insertBufferSpan`, `copy`, `cut`, `rippleDelete`, `paste`, `rippleInsert`, `split`, `trim`, `silence`, `reverse`, `invert`, `slip`, `rollEdit`, `slide`, `applyFade` (`FadeIn`/`FadeOut`), `crossfadeJoin` (`Linear`/`EqualPower`/`SCurve`), `snapToZeroCrossing`, and O(1) bounded `undo`/`redo` (`MAX_UNDO_DEPTH = 256`) plus `EditCommand` and `UndoRedoCommandStack`.
- **Loudness Metering & Normalization**: `measurePeak`, ITU-R BS.1770-4 K-weighted gated `measureLufs`, `peakNormalize`, and `loudnessNormalize`.
- **Iterative Chunked Renderer & WAV Exporter**: Bounded `4096`-frame chunked rendering (`MAX_RENDER_FRAMES = 1_048_576`, `MAX_RENDER_WORK_FRAMES = 16_777_216`) with zero call-stack recursion (`CWE-674`), zero-cleared chunk scratch buffers, and canonical 16-bit PCM RIFF/WAVE export (`exportWavBytes`, `encodeWavBytes`, `validateWavExportLimits`).

## Usage

```ts
import {
  AudioDocument,
  AudioSource,
  CrossfadeCurve,
  FadeKind,
} from "@coding-adventures/audio-edit-core";

const src = new AudioSource(48_000, [new Float64Array([0.2, 0.4, -0.4, -0.2])]);
const doc = AudioDocument.fromSource(src);

doc.applyFade(0, 2, FadeKind.FadeIn, CrossfadeCurve.Linear);
doc.reverse(2, 2);

const rendered = doc.renderRange(0, doc.totalFrames());
const wavBytes = doc.exportWavBytes(0, doc.totalFrames());
```
