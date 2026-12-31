# audio-edit-core (C)

**Non-Destructive Audio Clip Editor Core (`AUD01`)** — pure ISO C17 piece-table audio editor matching [`audio-edit-core`](../../rust/audio-edit-core) (`AUD01`) and [`audio-edit-core.warrant`](../../../specs/audio-edit-core.warrant).

## Features

- **Immutable Backing Buffers (`aec_source_t`)**: Multi-channel `double` audio (`1..=16` channels, `8000..=384000` Hz, `<= 2^28` frames) with finite checks, `<= 1.0e6` amplitude cap, FTZ (`1.0e-30`), and `-0.0 -> +0.0` canonicalization.
- **Transactional Piece-Table Timeline (`aec_document_t`)**: Non-destructive `copy`, `cut`, `paste`, `split`, `trim`, `silence`, `reverse`, `invert`, `apply_fade`, `crossfade_join` (`Linear`, `EqualPower`, `SCurve`), `snap_to_zero_crossing`, `slip_piece`, `ripple_delete`, `ripple_insert_silence`, `roll_edit`, `slide_region`, `comp_takes` (gap-free comping), and bounded `undo` / `redo` (`MAX_UNDO_DEPTH = 256`).
- **Peak & BS.1770-4 LUFS Normalize**: Chunked ITU-R BS.1770-4 K-weighted gated loudness measurement and non-destructive `normalize_peak` / `normalize_lufs`.
- **Strictly Iterative Renderer & 16-bit PCM WAV Export**: Chunked (`4096` frames) iterative rendering bounded by `MAX_RENDER_FRAMES` (`1048576`) and `MAX_RENDER_WORK_FRAMES` (`16777216`), plus canonical 44-byte RIFF/WAVE export (`aec_document_export_wav_bytes`).
- **Exact-Domain Warrant Operations (`aec_warrant_*`)**: All 8 `uint64_t` validation/boundary functions from `audio-edit-core.warrant`.
- **Family-1 Memory Safety**: Zero recursion (`CWE-674`), `volatile` zero-on-free & `*ptr = NULL` on destroy (`CWE-415`/`CWE-416`), leak-free error exits (`CWE-401`), checked arithmetic (`CWE-190`/`CWE-789`), and `-Wframe-larger-than=16384`.

## Building & Testing

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
