/**
 * `@coding-adventures/audio-project-bundle` (`AUD10`)
 *
 * Pure, deterministic, zero-dependency, zero-CVE TypeScript library for:
 * - **Bounded Numeric Hygiene & Error Taxonomy** (`error`, `budget`)
 * - **Exact-Domain Warrant v1 Bounds** (`warrant_ops`)
 * - **Pure-TS FIPS 180-4 SHA-256 & Castagnoli CRC32C** (`checksum`)
 * - **Strict `CWE-22` Relative Path Containment** (`path_guard`)
 * - **Iterative Zero-Regex Canonical JSON** (`json_canon`)
 * - **Content-Addressed Project Manifest** (`manifest`)
 * - **Checksummed Incremental Autosave & Recovery Journal** (`journal`)
 * - **CMX 3600 EDL & Audacity Label Track Interchange** (`interchange`)
 */

export {
  I64_MIN,
  MAX_ALLOC_BYTES,
  MAX_ASSETS,
  MAX_ASSET_BYTES,
  MAX_ASSET_ID_BYTES,
  MAX_EDL_BYTES,
  MAX_EDL_EVENTS,
  MAX_EDL_LINE_BYTES,
  MAX_JOURNAL_BYTES,
  MAX_JOURNAL_ENTRIES,
  MAX_JOURNAL_PAYLOAD_BYTES,
  MAX_JSON_ARRAY_LEN,
  MAX_JSON_DEPTH,
  MAX_JSON_NUMBER_BYTES,
  MAX_JSON_OBJECT_KEYS,
  MAX_JSON_STRING_BYTES,
  MAX_JSON_TOKENS,
  MAX_LABELS,
  MAX_LABEL_BYTES,
  MAX_LABEL_TEXT_BYTES,
  MAX_LABEL_TIME_SEC,
  MAX_MANIFEST_BYTES,
  MAX_PATH_BYTES,
  MAX_PATH_SEGMENTS,
  MAX_PROJECT_NAME_BYTES,
  MAX_SAMPLE_RATE_HZ,
  MAX_SEGMENT_BYTES,
  MAX_TRACKS,
  MAX_WORK_BUDGET,
  MIN_SAMPLE_RATE_HZ,
  SCHEMA_VERSION,
  SUBNORMAL_THRESHOLD,
  U32_MAX,
  U64_MAX,
  BundleError,
  assertPlainRecord,
  assertValidUnicodeScalars,
  copyDenseArray,
  hasForbiddenTextScalar,
  isForbiddenCodePoint,
  isForbiddenControlOrBidi,
  isRealFloat64Array,
  isRealUint8Array,
  readOwnProp,
  safeFormatValue,
  safeText,
  utf8DecodeStrict,
  validateAssetId,
  validateBytesInput,
  validateFiniteF64,
  validateNonNegSafeInt,
  validateProjectName,
  validateSampleRate,
  validateSequenceBounds,
  validateSignedSafeInt,
  validateStrUtf8Bounded,
  validateU32,
  validateU64,
  type BundleErrorCode,
  type BundleErrorDetails,
  type BundleErrorKind,
} from "./error.js";

export {
  WorkBudget,
  assertWorkBudget,
  resolveWorkBudget,
} from "./budget.js";

export {
  validateAllocBudgetU64,
  validateAssetBudgetU64,
  validateEdlLabelBoundsU64,
  validateJournalStepU64,
  validateManifestBytesU64,
  validatePathBoundsU64,
  validateWorkBudgetU64,
  verifyChainStepU64,
  type AssetCount,
  type BudgetStep,
  type ChainStep,
  type JournalStep,
  type ManifestByteCount,
  type PathBounds,
} from "./warrant_ops.js";

export {
  Sha256Hasher,
  assertSha256Hasher,
  crc32c,
  crc32cBudgeted,
  crc32cUpdate,
  decodeHexDigest,
  encodeHexLower,
  sha256Bytes,
  sha256BytesBudgeted,
  sha256Hex,
  sha256HexBudgeted,
} from "./checksum.js";

export {
  CanonicalRelPath,
  assertCanonicalRelPath,
  isWindowsReservedDeviceName,
  validateNonSymlinkMetadata,
  validateRelativePath,
} from "./path_guard.js";

export {
  canonicalJsonBytesToString,
  escapeJsonStrBytes,
  parseJsonBudgeted,
  serializeCanonicalJsonBudgeted,
  type JsonValue,
} from "./json_canon.js";

export {
  AudacityLabel,
  EdlDocument,
  EdlEditType,
  EdlEvent,
  EdlFrameRate,
  Timecode,
  assertAudacityLabel,
  assertEdlDocument,
  assertEdlEditType,
  assertEdlEvent,
  assertTimecode,
  edlFrameRateNominalFps,
  edlFrameRateSupportsDropFrame,
  formatAudacityLabels,
  formatCmx3600Edl,
  parseAudacityLabels,
  parseCmx3600Edl,
  parseEdlFrameRate,
  type EdlDocumentInit,
  type EdlEditTypeKind,
  type EdlEventInit,
} from "./interchange.js";

export {
  AssetKind,
  AssetRef,
  ProjectManifest,
  assertAssetRef,
  assertProjectManifest,
  computeAssetBindingSha256,
  parseAssetKind,
  verifyAssetBytes,
  type AssetRefInit,
  type ProjectManifestInit,
} from "./manifest.js";

export {
  AutosaveJournal,
  JournalEntry,
  JournalOpKind,
  JournalRecovery,
  RecoveryStopReason,
  assertAutosaveJournal,
  assertJournalEntry,
  assertRecoveryStopReason,
  parseJournalOpKind,
  recoverJournal,
  verifyJournalStrict,
  type JournalEntryInit,
  type JournalRecoveryInit,
  type RecoveryStopReasonKind,
} from "./journal.js";
