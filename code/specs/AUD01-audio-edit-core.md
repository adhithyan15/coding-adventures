# AUD01 — Non-Destructive Audio Clip Editor Core (`audio-edit-core`)

**Status**: V1 specification (`audio-edit-core` Rust crate).

**Scope**: Pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, zero-external-regex Audacity/Audition-style non-destructive audio clip editor backed by a piece-table / rope timeline:

1. **Bounded Domain & Numeric Hygiene (`src/error.rs`)**:
   - Upfront security caps against resource exhaustion (`CWE-400`):
     - `MIN_CHANNELS = 1`, `MAX_CHANNELS = 16`
     - `MAX_BUFFERS = 4096`
     - `MAX_PIECES = 65_536`
     - `MAX_TOTAL_FRAMES = 268_435_456` (`2^28`)
     - `MAX_UNDO_DEPTH = 256`
     - `MAX_XFADE_FRAMES = 1_048_576`
     - `MAX_SNAP_WINDOW = 16_384`
     - `MAX_RENDER_FRAMES = 1_048_576`
     - `MAX_XFADE_DEPTH = 32`
     - `MAX_RENDER_WORK_FRAMES = MAX_RENDER_FRAMES * 16 = 16_777_216`
     - `MAX_SAMPLE_AMPLITUDE = 1.0e6`
     - `MIN_SAMPLE_RATE_HZ = 8_000`, `MAX_SAMPLE_RATE_HZ = 384_000`
     - `MAX_GAIN = 16.0`
     - `SUBNORMAL_THRESHOLD = 1.0e-30`
   - Every floating-point input validates `.is_finite()`, rejects non-finite `NaN` / `±Inf`, and flushes `-0.0` and subnormal magnitudes (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0` (FTZ canonicalization).

2. **Immutable Backing Buffers & Piece-Table Timeline (`src/buffer.rs`, `src/document.rs`)**:
   - `BufferId`: opaque handle referencing an immutable `AudioSource` inside `AudioDocument`.
   - `AudioSource`: multi-channel `f64` buffer validating `sample_rate_hz` in `[8000, 384000]`, uniform channel lengths across `1..=MAX_CHANNELS`, non-empty frame count `<= MAX_TOTAL_FRAMES`, and finite FTZ-canonicalized samples with `|sample| <= MAX_SAMPLE_AMPLITUDE` (`1.0e6`; with `MAX_GAIN = 16.0` and 32 nested `EqualPower` crossfades the largest intermediate is about `1.05e12`, so a valid source can never overflow `f64` while rendering).
   - `SourceSpan`: `{ buffer_id, start_frame, len_frames, reversed, inverted, gain }`.
   - `AudioPiece`:
     - `Source(SourceSpan)`
     - `Silence { len_frames }`
     - `Crossfade { left, right, len_frames, curve, window_start, total_xfade_frames, reversed }`
   - Checked `u64` frame arithmetic (`CWE-190`/`CWE-191`) across all range splits, offsets, additions, and subtractions.
   - Automatic coalescing of adjacent compatible `SourceSpan` pieces and adjacent `Silence` pieces on editing operations (while `split(at)` preserves the explicit split boundary), enforcing total AST piece nodes `<= MAX_PIECES` and total timeline frames `<= MAX_TOTAL_FRAMES`.

3. **Transactional Editing Operations (`src/document.rs`, `src/edit.rs`)**:
   - Every `&mut self` edit validates all preconditions, builds the next piece table and undo entry in locals, and commits atomically; on any `Err`, `self` (pieces, total frames, undo stack, redo stack) remains byte-for-byte unchanged.
   - Operations:
     - `cut(start, len) -> Result<AudioClipboard, EditError>`
     - `copy(start, len) -> Result<AudioClipboard, EditError>`
     - `paste(at, &clipboard) -> Result<(), EditError>`
     - `split(at) -> Result<(), EditError>`
     - `trim(start, len) -> Result<(), EditError>`
     - `silence(start, len) -> Result<(), EditError>`
     - `reverse(start, len) -> Result<(), EditError>`
     - `invert(start, len) -> Result<(), EditError>`
     - `apply_fade(start, len, kind: FadeKind, curve: CrossfadeCurve) -> Result<(), EditError>`
     - `crossfade_join(at, len, curve: CrossfadeCurve) -> Result<(), EditError>`
     - `snap_to_zero_crossing(frame, max_search_frames) -> Result<u64, EditError>`
     - `undo() -> Result<(), EditError>` / `redo() -> Result<(), EditError>`
   - Bounded undo/redo: `undo_stack` capped at `MAX_UNDO_DEPTH = 256` (oldest entry evicted cleanly when full); any successful edit clears `redo_stack`.

4. **Crossfade Curves & Zero-Crossing Snap**:
   - `CrossfadeCurve`:
     - `Linear`: `right(t) = t`, `left(t) = 1.0 - t`
     - `EqualPower`: `right(t) = sin(t * pi / 2)`, `left(t) = cos(t * pi / 2)`
     - `SCurve`: `right(t) = t^2 * (3 - 2t)`, `left(t) = 1.0 - right(t)`
     - where `t = 0.5` when `total == 1`, else `i / (total - 1)` for `i in 0..total`.
   - `FadeKind`: `FadeIn` (`Crossfade` from `Silence` to audio) and `FadeOut` (`Crossfade` from audio to `Silence`).
   - `snap_to_zero_crossing(frame, max_search_frames)`: searches `[frame.saturating_sub(max_search_frames), min(frame + max_search_frames, total_frames - 1)]` (`max_search_frames <= MAX_SNAP_WINDOW`), rendering only channel 0 plus one lookbehind frame when `lo > 0` so a sign change exactly at `f == lo` is detected. Prefers exact zero (`sample[0] == 0.0`) or sign-change zero crossing (`sample[0][f-1] * sample[0][f] < 0.0`) on channel 0 closest to `frame`; ties break toward smaller frame index. If no zero crossing exists in the window, selects the frame with minimum `|sample[0]|` (ties broken by minimum distance to `frame`, then smaller frame index).

5. **Rendering & WAV Export (`src/render.rs`)**:
   - `render_range(start_frame, num_frames) -> Result<Vec<Vec<f64>>, EditError>`: bounded by `num_frames <= MAX_RENDER_FRAMES` and `start_frame + num_frames <= total_frames()`, returning `[channel][frame]` finite FTZ-canonicalized samples. Every call also carries a work budget of `MAX_RENDER_WORK_FRAMES` frame evaluations: each piece (leaf or crossfade node) is charged the frames it produces, so a deep crossfade tree (whose branches are re-evaluated per 4,096-frame chunk) fails closed with `LimitExceeded { limit: "MAX_RENDER_WORK_FRAMES" }` instead of amplifying one call into unbounded CPU work (CWE-400 / CWE-407).
   - `export_wav_bytes(start_frame, num_frames) -> Result<Vec<u8>, EditError>`: delegates canonical 16-bit PCM RIFF/WAVE serialization to `pcm-audio` (enforcing `pcm-audio` format limits: `channels <= 8`, `sample_rate_hz <= 192000`, `samples <= pcm_audio::MAX_SAMPLES`, duration `<= 60s`, WAV byte size). Every one of these limits is validated **before** any sample is rendered.

6. **Exact-Domain Warrant Contract (`code/specs/audio-edit-core.warrant`)**:
   Eight pure integer-domain validation and boundary operations formalized in Warrant v1 and bound via `evidence.bindings`:
   1. `validate_range_u64(start, len, total_frames) -> Result<(U64, U64), EditError>`
   2. `validate_xfade_u64(len_frames) -> Result<FrameCount, EditError>`
   3. `validate_piece_budget_u64(current_pieces, delta_pieces) -> Result<PieceCount, EditError>`
   4. `validate_undo_depth_u64(current_depth) -> Result<UndoStep, EditError>`
   5. `split_piece_bounds(piece_start, piece_len, split_at) -> Result<(U64, U64), EditError>`
   6. `cut_length_after(total_frames, start, len) -> Result<FrameCount, EditError>`
   7. `paste_length_after(total_frames, at, clip_len) -> Result<FrameCount, EditError>`
   8. `snap_window_bounds(frame, max_search_frames, total_frames) -> Result<(U64, U64), EditError>`

## Relationship to Existing Specs

`AUD01` sits alongside `DAW04` (`daw-timeline`) and `MUS01` Stage 5 (`pcm-audio`), depending only on `pcm-audio` for WAV export and never touching `dsp-filters/` (`AF-04a`) or legacy `audio-mixer-realtime/`.

## CWE Hardening Summary

| Constant | Value | Purpose / CWE |
|---|---|---|
| `MAX_CHANNELS` | `16` | Maximum audio channels per source/document (**CWE-400**) |
| `MAX_BUFFERS` | `4096` | Maximum immutable backing buffers per document (**CWE-400**) |
| `MAX_PIECES` | `65536` | Maximum piece nodes in piece table (**CWE-400**) |
| `MAX_TOTAL_FRAMES` | `268435456` | Maximum timeline frames (`2^28`) (**CWE-400**) |
| `MAX_UNDO_DEPTH` | `256` | Maximum undo history depth with oldest eviction (**CWE-400**) |
| `MAX_XFADE_FRAMES` | `1048576` | Maximum fade/crossfade length in frames (**CWE-400**) |
| `MAX_SNAP_WINDOW` | `16384` | Maximum zero-crossing half-window in frames (**CWE-400**) |
| `MAX_RENDER_FRAMES` | `1048576` | Maximum frames per `render_range` / export call (**CWE-400**) |
| `MAX_XFADE_DEPTH` | `32` | Maximum nested crossfade/fade depth (**CWE-674 / CWE-400**) |
| `MAX_RENDER_WORK_FRAMES` | `16777216` | Per-call render work budget in frame evaluations (**CWE-400 / CWE-407**) |
| `MAX_SAMPLE_AMPLITUDE` | `1.0e6` | Maximum absolute source sample amplitude (**CWE-20**) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ threshold for canonicalizing subnormals and `-0.0` (**CWE-20**) |
