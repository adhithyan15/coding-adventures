# Changelog

## Unreleased — panic hook removed from the evidence harness (CI-S16)

- `tests/generated/warrant_evidence.rs` no longer installs the silent
  `std::panic::set_hook` from the shared evidence prelude (issue
  #21974). Both BUILD fronts now run the monkey-patch policy scoped
  to this package, and its CI-S16 allowlist entry is deleted.
  Verdicts and TAP output are unchanged.

## 0.1.0

- Round-1 audit fixes (#652): per-call `MAX_RENDER_WORK_FRAMES` render work budget (crossfade-tree amplification DoS), channel-0-only render in `snap_to_zero_crossing`, `pcm-audio` export limits validated before rendering; `MAX_XFADE_DEPTH` now enforced by `AudioPiece::slice`/`reversed`/`inverted` (the latter two return `Result`); `snap_to_zero_crossing` renders one lookbehind frame so a sign change at `f == lo > 0` is found; `AudioSource::new` rejects `|sample| > MAX_SAMPLE_AMPLITUDE` (`1.0e6`).

- Initial **AUD01** implementation of `audio-edit-core`:
  - Immutable backing [`AudioSource`] buffers (`MAX_CHANNELS = 16`, `MAX_BUFFERS = 4096`, sample rate `[8000, 384000]` Hz, finite FTZ canonicalization at `SUBNORMAL_THRESHOLD = 1.0e-30`).
  - Non-destructive piece-table [`AudioDocument`] (`MAX_PIECES = 65536`, `MAX_TOTAL_FRAMES = 2^28`, `MAX_XFADE_DEPTH = 32`) with [`AudioPiece::Source`], [`AudioPiece::Silence`], and [`AudioPiece::Crossfade`] spans, checked `u64` frame arithmetic, and automatic coalescing.
  - Transactional editing operations (`cut`, `copy`, `paste`, `split`, `trim`, `silence`, `reverse`, `invert`, `apply_fade`, `crossfade_join`, `snap_to_zero_crossing`) and bounded `undo()` / `redo()` (`MAX_UNDO_DEPTH = 256` with oldest eviction).
  - Bounded chunked `render_range` (`<= MAX_RENDER_FRAMES = 1048576`) and RIFF/WAVE `export_wav_bytes` via `pcm-audio`.
  - Exact-domain Warrant operations (`validate_range_u64`, `validate_xfade_u64`, `validate_piece_budget_u64`, `validate_undo_depth_u64`, `split_piece_bounds`, `cut_length_after`, `paste_length_after`, `snap_window_bounds`) bound via `evidence.bindings`.
  - Zero-CVE hostile-input suite (`tests/test_hostile_inputs.rs`), deterministic SplitMix64 reference-equivalence PBT suite (`tests/test_pbt.rs`), `VER08b` runtime capability gate (`tests/runtime_capability.rs`), and full `VER01`/`VER04h`/`VER15` Warrant artifacts.
