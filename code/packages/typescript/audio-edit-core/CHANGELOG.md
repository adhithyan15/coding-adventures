# Changelog

## 0.1.0

- Initial TypeScript implementation of `AUD01` (`@coding-adventures/audio-edit-core`).
- Implemented `error.ts` with all `AUD01` resource caps (`MAX_CHANNELS = 16`, `MAX_BUFFERS = 4096`, `MAX_PIECES = 65536`, `MAX_TOTAL_FRAMES = 268435456`, `MAX_UNDO_DEPTH = 256`, `MAX_XFADE_FRAMES = 1048576`, `MAX_SNAP_WINDOW = 16384`, `MAX_RENDER_FRAMES = 1048576`, `MAX_XFADE_DEPTH = 32`, `MAX_RENDER_WORK_FRAMES = 16777216`, `MAX_SAMPLE_AMPLITUDE = 1.0e6`, `MIN_SAMPLE_RATE_HZ = 8000`, `MAX_SAMPLE_RATE_HZ = 384000`, `MAX_GAIN = 16.0`, `SUBNORMAL_THRESHOLD = 1.0e-30`, `U64_MAX = 0xFFFF_FFFF_FFFF_FFFFn`), `EditError` hierarchy, and raw-bounds-before-FTZ validators.
- Implemented `warrant_ops.ts` with all 8 exact `bigint` (`U64`) Warrant v1 operations (`validateRangeU64`, `validateXfadeU64`, `validatePieceBudgetU64`, `validateUndoDepthU64`, `splitPieceBounds`, `cutLengthAfter`, `pasteLengthAfter`, `snapWindowBounds`).
- Implemented `buffer.ts` (`BufferId`, immutable `AudioSource` with `Float64Array` brand checks and defensive copies on construction and access).
- Implemented `edit.ts` (`CrossfadeCurve`, `FadeKind`, `SourceSpan`, `SilencePiece`, `CrossfadePiece`, `AudioClipboard`, `AudioPiece`, iterative `slice`/`reverse`/`invert`/`scaleGain`/`coalescePieces`/`nodeCount`/`xfadeDepth` with zero recursion).
- Implemented `render.ts` (iterative chunked `renderRangeFromPieces` with `WorkBudget` and zero-cleared scratch buffers, plus canonical 16-bit PCM RIFF/WAVE `validateWavExportLimits` and `encodeWavBytes`).
- Implemented `document.ts` (transactional `AudioDocument` with `compTakes`/`CompRegion`, non-destructive timeline edits, ITU-R BS.1770-4 `measureLufs`, `measurePeak`, `peakNormalize`, `loudnessNormalize`, `snapToZeroCrossing`, O(1) circular-buffer `undo`/`redo`, `EditCommand`, and `UndoRedoCommandStack`).
- Added byte-identical `audio-edit-core.warrant`, `required_capabilities.json` (`capabilities: []`), unit tests, hostile-input security tests, and `SplitMix64` property-based tests.
