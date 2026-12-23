# AUD06 — Zero-CVE Audio Container Codecs and Metadata (`audio-containers`)

**Status**: V1 specification (`audio-containers` Rust crate).

**Scope**: Pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, zero-external-regex, zero-recursion, bounded-work audio container and metadata codecs for uncompressed PCM, broadcast metadata, lossless FLAC subset streams, and Audacity label tracks:

1. **Bounded Domain & Numeric Hygiene (`src/error.rs`)**:
   - Upfront security caps against resource exhaustion, allocation bombs, and algorithmic-complexity DoS (**CWE-400 / CWE-789 / CWE-835**):
     - `MAX_CONTAINER_BYTES = 64 * 1024 * 1024` (`67_108_864` bytes / `64 MiB`)
     - `MAX_CHUNKS = 4_096`
     - `MAX_LABELS = 16_384`
     - `MIN_CHANNELS = 1`, `MAX_CHANNELS = 16`
     - `MIN_SAMPLE_RATE_HZ = 8_000`, `MAX_SAMPLE_RATE_HZ = 384_000`
     - `MAX_FRAMES = 16_777_216` (`2^24`)
     - `MAX_FLAC_BLOCK_SIZE = 65_535`
     - `MAX_FLAC_LPC_ORDER = 32`
     - `MAX_TEXT_BYTES = 4_096`
     - `MAX_WORK_BUDGET = 268_435_456`
   - All offset, chunk-end, sample-byte, and allocation-size calculations use checked `u64` / `usize` arithmetic before any `Vec::with_capacity` or slice indexing (**CWE-190 / CWE-125**).
   - Every floating-point audio sample and label timestamp validates `.is_finite()`, rejecting `NaN` and `±Inf` fail-closed (**CWE-20**).

2. **WAV / RF64 / BWF (`src/wav_rf64.rs`)**:
   - Strict `RIFF`/`RF64` + `WAVE` parser and encoder supporting:
     - `ds64` 64-bit size table (`riff_size_64`, `data_size_64`, `sample_count_64`, and optional chunk size table entries bounded by `MAX_CHUNKS`), required as the first chunk when container magic is `RF64`.
     - `fmt ` chunk supporting PCM (`1`: 16/24/32-bit), IEEE float (`3`: 32/64-bit), and `WAVE_FORMAT_EXTENSIBLE` (`0xFFFE`) with PCM/IEEE-float subformat GUIDs; validates `channels` in `[1, MAX_CHANNELS]`, `sample_rate_hz` in `[8000, 384000]`, exact `block_align == channels * (bits_per_sample / 8)`, and `byte_rate == sample_rate_hz * block_align`.
     - `bext` Broadcast Wave chunk (EBU Tech 3285: `description`, `originator`, `originator_ref`, `origination_date`, `origination_time`, `time_reference`, `version`, `umid`, loudness fields, and bounded `coding_history` text `<= MAX_TEXT_BYTES`).
     - `cue ` chunk (`<= MAX_LABELS` cue points) paired with `LIST/adtl/labl` (and `note`) cue labels.
     - `LIST/INFO` metadata tags (`INAM`, `IART`, `ICRD`, `ICMT`, `ISFT`, `ICOP`, `IGNR`, `IPRD`, `ITRK`, etc., bounded `<= MAX_TEXT_BYTES` per value and `<= MAX_CHUNKS` entries).
     - `data` chunk with `block_align` divisibility, `<= MAX_FRAMES`, and `ds64` 64-bit size resolution for `RF64`.
   - Rejects duplicate `fmt `, `ds64`, `data`, `bext`, or `cue ` chunks, truncated or overlapping chunk sizes, invalid `block_align`/`bits_per_sample`, and `declared_size + 8 > input.len()` (**CWE-125 / CWE-20**).

3. **AIFF / AIFC (`src/aiff.rs`)**:
   - Strict `FORM` + `AIFF`/`AIFC` parser and encoder supporting `COMM`, `SSND` (`offset`, `block_size`), `MARK` markers (`<= MAX_LABELS`), `NAME`, and `AUTH` chunks.
   - Supports big-endian PCM (`8`/`16`/`24`/`32`-bit) in `AIFF` and `NONE`, `sowt` (little-endian PCM), `fl32` (32-bit big-endian IEEE float), and `fl64` (64-bit big-endian IEEE float) in `AIFC`.
   - **Safe 80-bit IEEE 754 extended-precision float decoder/encoder**: zero `unsafe`, overflow-proof integer bit-field decoding/encoding for `COMM` sample rates, rejecting negative sign, `NaN`/`Inf` (`exp == 0x7FFF`), zero/subnormals (`exp == 0` or missing explicit integer bit), fractional/unrepresentable rates, and out-of-range sample rates without bit shifts `> 63`.

4. **AU / SND (`src/au.rs`)**:
   - Strict `.snd` big-endian parser and encoder validating `data_offset >= 24`, `data_size` (including `0xFFFF_FFFF` unknown-size resolution bounded by `input.len() - data_offset`), `sample_rate_hz` in `[8000, 384000]`, `channels` in `[1, MAX_CHANNELS]`, and annotation bytes (`<= MAX_TEXT_BYTES`, trailing NUL-stripped UTF-8 without interior NUL/control chars).
   - Supports encodings `1` (8-bit G.711 mu-law), `2` (`PCM_S8`), `3` (`PCM_S16`), `4` (`PCM_S24`), `5` (`PCM_S32`), `6` (`IEEE_F32`), `7` (`IEEE_F64`), and `27` (8-bit G.711 A-law).

5. **Lossless FLAC Subset (`src/flac.rs`)**:
   - Pure Rust `BitReader` / `BitWriter` with **CRC-8** (poly `0x07` over frame header) and **CRC-16** (poly `0x8005` over frame body) verification, plus `STREAMINFO` MD5 digest verification and emission.
   - Supports `STREAMINFO` and bounded metadata block traversal (`<= MAX_CHUNKS`), `CONSTANT`, `VERBATIM`, `FIXED` (`0..=4`), and `LPC` (`1..=32`, checked `i64` accumulator arithmetic so prediction never overflows) subframes, `RICE` (4-bit param) and `RICE2` (5-bit param) residual partitions (`partition_order <= 15`, escape coding, bounded unary quotient), and `LEFT_SIDE` / `RIGHT_SIDE` / `MID_SIDE` stereo decorrelation.
   - Rejects truncated bitstreams, invalid sync code, reserved sample sizes (`3`, `7`) or sample rate (`15`), `lpc_order > block_size`, `partition_order` overflow or indivisible `block_size`, invalid UTF-8 frame/sample numbers, CRC-8/CRC-16 mismatches, and non-zero padding bits (**CWE-119 / CWE-125 / CWE-190 / CWE-400 / CWE-835**).

6. **Audacity Label Track `.txt` (`src/labels.rs`)**:
   - Zero-regex, bounded (`<= MAX_LABELS = 16_384`, line `<= MAX_TEXT_BYTES = 4096`) parser and formatter for tab-separated label tracks (`start_sec\tend_sec\tlabel`).
   - Validates `0.0 <= start_sec <= end_sec`, finite timestamps, exact 3-column tab framing, and UTF-8 labels free of NUL or ASCII control characters.

7. **Exact-Domain Warrant Contract (`code/specs/audio-containers.warrant`)**:
   Eight pure integer-domain validation and boundary operations formalized in Warrant v1 and bound via `evidence.bindings`:
   1. `validate_container_bytes(byte_len) -> Result<ContainerSize, ContainerError>`
   2. `validate_chunk_budget(current_chunks, delta_chunks) -> Result<ChunkCount, ContainerError>`
   3. `validate_audio_frame_bytes(frame_count, channels, bytes_per_sample) -> Result<AudioByteCount, ContainerError>`
   4. `validate_flac_block_bounds(block_size, lpc_order) -> Result<(U64, U64), ContainerError>`
   5. `validate_flac_rice_partition(block_size, predictor_order, partition_order) -> Result<PartitionCount, ContainerError>`
   6. `validate_au_header_bounds(data_offset, data_size, total_bytes) -> Result<(U64, U64), ContainerError>`
   7. `validate_label_count(current_labels, delta_labels) -> Result<LabelCount, ContainerError>`
   8. `checked_riff_chunk_end(chunk_offset, payload_size, container_len) -> Result<(U64, U64), ContainerError>`

## Relationship to Existing Specs

`AUD06` sits alongside `AUD01` (`audio-edit-core`), `DAW04` (`daw-timeline`), and `MUS01` Stage 5 (`pcm-audio`), providing `pcm-audio` interoperability helpers without touching `dsp-filters/` (`AF-04a`) or legacy `audio-mixer-realtime/`.

## CWE Hardening Summary

| Constant | Value | Purpose / CWE |
|---|---|---|
| `MAX_CONTAINER_BYTES` | `67108864` | Maximum container byte size (`64 MiB`) (**CWE-400 / CWE-789**) |
| `MAX_CHUNKS` | `4096` | Maximum chunks/tags/metadata blocks per container (**CWE-400 / CWE-835**) |
| `MAX_LABELS` | `16384` | Maximum cue points, AIFF markers, or Audacity labels (**CWE-400**) |
| `MAX_CHANNELS` | `16` | Maximum audio channels (`1..=16`, FLAC `1..=8`) (**CWE-400**) |
| `MAX_FRAMES` | `16777216` | Maximum decoded audio frames (`2^24`) (**CWE-400**) |
| `MAX_FLAC_BLOCK_SIZE` | `65535` | Maximum FLAC subset block size (**CWE-400**) |
| `MAX_FLAC_LPC_ORDER` | `32` | Maximum FLAC LPC predictor order (**CWE-400 / CWE-125**) |
| `MAX_TEXT_BYTES` | `4096` | Maximum single text/label/annotation byte length (**CWE-400**) |
| `MAX_WORK_BUDGET` | `268435456` | Per-parse loop/work budget across bitstreams and chunks (**CWE-400 / CWE-835**) |
