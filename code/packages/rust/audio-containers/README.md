# audio-containers

Pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]` Rust crate implementing **AUD06**: Zero-CVE audio container and metadata codecs with bounded work, checked `u64`/`usize` arithmetic, zero regexes, and zero recursion.

## Features

- **WAV / RF64 / BWF (`wav_rf64`)**:
  - `RIFF` and 64-bit `RF64` (`ds64` size table), `fmt ` (`PCM` 16/24/32-bit, `IEEE_FLOAT` 32/64-bit, `WAVE_FORMAT_EXTENSIBLE`), `bext` Broadcast Wave metadata, `cue ` + `LIST/adtl/labl`/`note` cues, `LIST/INFO` metadata tags, and `data` payload validation.
- **AIFF / AIFC (`aiff`)**:
  - `FORM` + `AIFF`/`AIFC` (`COMM`, `SSND`, `MARK`, `NAME`, `AUTH`) supporting big-endian PCM (`8`/`16`/`24`/`32`-bit), `sowt` little-endian PCM, `fl32`, and `fl64` with an overflow-proof 80-bit IEEE 754 extended-precision float decoder/encoder.
- **AU / SND (`au`)**:
  - `.snd` parser and encoder supporting `PCM_S8`, `PCM_S16`, `PCM_S24`, `PCM_S32`, `IEEE_F32`, `IEEE_F64`, ITU-T G.711 mu-law (`1`) and A-law (`27`), and bounded UTF-8 annotation strings.
- **Lossless FLAC Subset (`flac`)**:
  - Pure-Rust `BitReader`/`BitWriter`, CRC-8 header and CRC-16 footer checks, `STREAMINFO` MD5 verification/emission, `CONSTANT`/`VERBATIM`/`FIXED` (`0..=4`)/`LPC` (`1..=32`) subframes, `RICE`/`RICE2` residual partitions (`partition_order <= 15`), and `LEFT_SIDE`/`RIGHT_SIDE`/`MID_SIDE` stereo decorrelation.
- **Audacity Label Track `.txt` (`labels`)**:
  - Zero-regex tab-separated parser and formatter (`start_sec\tend_sec\tlabel`, `0.0 <= start_sec <= end_sec`, `<= MAX_LABELS = 16384`, line `<= MAX_TEXT_BYTES = 4096`).
- **Exact-Domain Warrant Operations (`warrant_ops`)**:
  - `validate_container_bytes`, `validate_chunk_budget`, `validate_audio_frame_bytes`, `validate_flac_block_bounds`, `validate_flac_rice_partition`, `validate_au_header_bounds`, `validate_label_count`, and `checked_riff_chunk_end`.

## Assurance & Verification

`audio-containers` adopts `VER01` / `VER04h` / `VER15`:
- Pure computation (`required_capabilities.json` declares `[]`, verified by `ca-capability-analyzer`, `effect_certificate.json`, and `tests/runtime_capability.rs`).
- Formal specification in `code/specs/audio-containers.warrant` (mirrored byte-for-byte at `audio-containers.warrant`), bound via `evidence.bindings`, verified by `tests/warrant_evidence.rs`, `warrant_negctl.py` fault-injection gates, `warrant-oracle check` & `verify-v2`, and `assurance_report.json`.
