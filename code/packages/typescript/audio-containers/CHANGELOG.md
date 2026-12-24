# Changelog

## 0.1.0

- Initial TypeScript implementation of `AUD06` (`@coding-adventures/audio-containers`).
- Implemented `src/error.ts` with all `AUD06` resource caps (`MAX_CONTAINER_BYTES = 67108864`, `MAX_CHUNKS = 4096`, `MAX_LABELS = 16384`, `MIN_CHANNELS = 1`, `MAX_CHANNELS = 16`, `MIN_SAMPLE_RATE_HZ = 8000`, `MAX_SAMPLE_RATE_HZ = 384000`, `MAX_FRAMES = 16777216`, `MAX_FLAC_BLOCK_SIZE = 65535`, `MAX_FLAC_LPC_ORDER = 32`, `MAX_TEXT_BYTES = 4096`, `MAX_WORK_BUDGET = 268435456`), `ContainerError`, hardened `WorkBudget` (`WeakSet` brand, zeroed on exhaustion, no rollback), `isRealUint8Array` / `isRealFloat64Array`, `assertPlainRecord` / `readOwnProp` / `copyDenseArray`, zero-regex clean text validators, and `AudioSamples`.
- Implemented `src/warrant_ops.ts` with all 8 exact `bigint` (`U64`) Warrant v1 operations (`validateContainerBytes`, `validateChunkBudget`, `validateAudioFrameBytes`, `validateFlacBlockBounds`, `validateFlacRicePartition`, `validateAuHeaderBounds`, `validateLabelCount`, `checkedRiffChunkEnd`).
- Implemented `src/wav_rf64.ts` (`RIFF`/`RF64`/`WAVE`, `ds64`, `fmt ` PCM 16/24/32 + IEEE float 32/64 + `WAVE_FORMAT_EXTENSIBLE`, `bext`, `cue `, `LIST/adtl` `labl`/`note` with cumulative `MAX_CHUNKS`/`MAX_LABELS`, `LIST/INFO` using `Map`-only metadata).
- Implemented `src/aiff.ts` (`FORM`/`AIFF`/`AIFC`, `COMM`, `SSND`, `MARK`, `NAME`, `AUTH`, PCM 8/16/24/32 + `NONE`/`sowt`/`fl32`/`fl64`, and overflow-proof `BigInt` 80-bit IEEE 754 extended float codecs `decodeExtended80`/`encodeExtended80`).
- Implemented `src/au.ts` (`.snd` big-endian PCM S8/S16/S24/S32, F32/F64, G.711 mu-law/A-law, and `0xFFFF_FFFF` unknown size resolution).
- Implemented `src/flac.ts` (pure-TypeScript `BitReader`/`BitWriter`, raw FLAC subset frames with `CONSTANT`/`VERBATIM`/`FIXED`/`LPC`, `RICE`/`RICE2`, `LEFT_SIDE`/`RIGHT_SIDE`/`MID_SIDE`, CRC-8 `0x07`, CRC-16 `0x8005`, pure-TypeScript MD5 verification/emission, and `WorkBudget` charging for LPC/FIXED MAC operations).
- Implemented `src/labels.ts` (zero-regex incremental Audacity Label Track parser/formatter `parseAudacityLabels`, `parseAudacityLabelsBytes`, `formatAudacityLabels` with `WorkBudget` and `MAX_LABELS`/`MAX_TEXT_BYTES` caps).
- Added byte-identical `audio-containers.warrant`, `required_capabilities.json` (`capabilities: []`), unit tests, zero-CVE hostile-input tests, and `SplitMix64` property-based tests.
