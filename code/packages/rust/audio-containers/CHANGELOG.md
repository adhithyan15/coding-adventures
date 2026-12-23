# Changelog

## 0.1.0

- Initial **AUD06** implementation of `audio-containers`:
  - Upfront security bounds (`MAX_CONTAINER_BYTES = 64 MiB`, `MAX_CHUNKS = 4096`, `MAX_LABELS = 16384`, `MAX_CHANNELS = 16`, `MIN_SAMPLE_RATE_HZ = 8000`, `MAX_SAMPLE_RATE_HZ = 384000`, `MAX_FRAMES = 16777216`, `MAX_FLAC_BLOCK_SIZE = 65535`, `MAX_FLAC_LPC_ORDER = 32`, `MAX_TEXT_BYTES = 4096`, `MAX_WORK_BUDGET = 268435456`) with zero `unsafe`, zero regex, zero recursion, and checked `u64`/`usize` arithmetic.
  - WAV / RF64 / BWF parser & encoder (`src/wav_rf64.rs`) supporting `ds64`, `fmt ` (PCM 16/24/32, IEEE float 32/64, `WAVE_FORMAT_EXTENSIBLE`), `bext`, `cue ` + `LIST/adtl/labl`/`note`, `LIST/INFO`, and `data`.
  - AIFF / AIFC parser & encoder (`src/aiff.rs`) supporting `COMM`, `SSND`, `MARK`, `NAME`, `AUTH`, `NONE`/`sowt`/`fl32`/`fl64`, and safe 80-bit IEEE 754 extended float codecs.
  - AU / `.snd` parser & encoder (`src/au.rs`) supporting `PCM_S8`/`S16`/`S24`/`S32`, `IEEE_F32`/`F64`, ITU-T G.711 mu-law and A-law, and bounded annotations.
  - Lossless FLAC subset parser & encoder (`src/flac.rs`) with `BitReader`/`BitWriter`, CRC-8/CRC-16/MD5 checks, `CONSTANT`/`VERBATIM`/`FIXED`/`LPC` subframes, `RICE`/`RICE2` residuals, and `LEFT_SIDE`/`RIGHT_SIDE`/`MID_SIDE` stereo.
  - Audacity Label Track `.txt` parser & formatter (`src/labels.rs`) and `pcm-audio` interoperability helpers (`src/lib.rs`).
  - Exact-domain Warrant operations (`validate_container_bytes`, `validate_chunk_budget`, `validate_audio_frame_bytes`, `validate_flac_block_bounds`, `validate_flac_rice_partition`, `validate_au_header_bounds`, `validate_label_count`, `checked_riff_chunk_end`) bound via `evidence.bindings`, plus hostile-input suite (`tests/test_hostile_inputs.rs`), deterministic SplitMix64 PBT suite (`tests/test_pbt.rs`), `VER08b` runtime capability gate (`tests/runtime_capability.rs`), and full `VER01`/`VER04h`/`VER15` artifacts.
