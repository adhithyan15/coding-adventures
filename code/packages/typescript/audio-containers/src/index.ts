/**
 * `@coding-adventures/audio-containers` (`AUD06`)
 *
 * Pure, deterministic, zero-dependency, zero-CVE audio container codecs and
 * metadata parsers/encoders:
 * - **WAV / RF64 / BWF** (`wav_rf64`)
 * - **AIFF / AIFC** (`aiff`, with overflow-proof `BigInt` 80-bit extended float)
 * - **Sun/NeXT AU / `.snd`** (`au`, with G.711 mu-law/A-law)
 * - **Lossless FLAC Subset** (`flac`, with CRC-8, CRC-16, and pure-TS MD5)
 * - **Audacity Label Track `.txt`** (`labels`, zero-regex incremental scanner)
 * - **Exact-Domain Warrant v1 Bounds** (`warrant_ops`)
 */

export {
  MAX_CHANNELS,
  MAX_CHUNKS,
  MAX_CONTAINER_BYTES,
  MAX_FLAC_BLOCK_SIZE,
  MAX_FLAC_LPC_ORDER,
  MAX_FRAMES,
  MAX_LABELS,
  MAX_SAMPLE_RATE_HZ,
  MAX_TEXT_BYTES,
  MAX_WORK_BUDGET,
  MIN_CHANNELS,
  MIN_SAMPLE_RATE_HZ,
  U32_MAX,
  U64_MAX,
  AudioSamples,
  ContainerError,
  WorkBudget,
  assertAudioSamples,
  assertPlainRecord,
  assertWorkBudget,
  checkedAllocLen,
  copyDenseArray,
  decodeNulTrimmedText,
  isRealFloat64Array,
  isRealUint8Array,
  readOwnProp,
  resolveWorkBudget,
  safeFormatValue,
  safeText,
  utf8DecodeStrict,
  utf8EncodeClean,
  validateBytesInput,
  validateChannelCount,
  validateCleanText,
  validateFiniteF32,
  validateFiniteF64,
  validateNonNegSafeInt,
  validateSampleRate,
  validateSignedSafeInt,
  validateU64,
  type AudioSamplesKind,
  type ContainerErrorCode,
  type ContainerErrorDetails,
  type ContainerErrorKind,
} from "./error.js";

export {
  AU_UNKNOWN_DATA_SIZE,
  checkedRiffChunkEnd,
  validateAuHeaderBounds,
  validateAudioFrameBytes,
  validateChunkBudget,
  validateContainerBytes,
  validateFlacBlockBounds,
  validateFlacRicePartition,
  validateLabelCount,
  type AudioByteCount,
  type ChunkCount,
  type ContainerSize,
  type LabelCount,
  type PartitionCount,
} from "./warrant_ops.js";

export {
  RiffVariant,
  WavSampleFormat,
  wavSampleFormatBits,
  wavSampleFormatBytes,
  wavSampleFormatTag,
  Ds64ChunkEntry,
  Ds64Table,
  BextMetadata,
  CuePoint,
  InfoTag,
  WavFile,
  parseWavRf64,
  encodeWavRf64,
  type Ds64TableOptions,
  type BextMetadataOptions,
  type CuePointOptions,
  type WavFileOptions,
} from "./wav_rf64.js";

export {
  AiffVariant,
  AiffCompression,
  AiffMarker,
  AiffFile,
  decodeExtended80,
  encodeExtended80,
  parseAiff,
  encodeAiff,
  type AiffFileOptions,
} from "./aiff.js";

export {
  AuEncoding,
  auEncodingFromCode,
  assertAuEncoding,
  auEncodingBytesPerSample,
  AuFile,
  ulawToLinear,
  linearToUlaw,
  alawToLinear,
  linearToAlaw,
  parseAu,
  encodeAu,
} from "./au.js";

export {
  flacCrc8,
  flacCrc16,
  BitReader,
  BitWriter,
  StreamInfo,
  FlacFile,
  readFlacUtf8U64,
  parseFlac,
  encodeFlac,
  type StreamInfoOptions,
} from "./flac.js";

export {
  AudioLabel,
  assertAudioLabel,
  parseAudacityLabels,
  parseAudacityLabelsBytes,
  formatAudacityLabels,
} from "./labels.js";
