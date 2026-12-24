/**
 * `@coding-adventures/audio-edit-core` (`AUD01`)
 *
 * Pure, deterministic, zero-dependency Audacity/Audition-style non-destructive
 * piece-table audio clip editor core with checked `bigint` Warrant v1 bounds,
 * bounded O(1) undo/redo, crossfade curves, ITU-R BS.1770-4 LUFS metering,
 * iterative chunked rendering, and canonical 16-bit PCM RIFF/WAVE export.
 */

export {
  MIN_CHANNELS,
  MAX_CHANNELS,
  MAX_BUFFERS,
  MAX_PIECES,
  MAX_TOTAL_FRAMES,
  MAX_UNDO_DEPTH,
  MAX_XFADE_FRAMES,
  MAX_SNAP_WINDOW,
  MAX_RENDER_FRAMES,
  MAX_XFADE_DEPTH,
  MAX_RENDER_WORK_FRAMES,
  MAX_SAMPLE_AMPLITUDE,
  MIN_SAMPLE_RATE_HZ,
  MAX_SAMPLE_RATE_HZ,
  MAX_GAIN,
  SUBNORMAL_THRESHOLD,
  U64_MAX,
  U32_MAX,
  EditError,
  InvalidParameterError,
  ArithmeticOverflowError,
  LimitExceededError,
  OutOfBoundsError,
  NotFoundError,
  EmptyUndoStackError,
  EmptyRedoStackError,
  PcmExportError,
  safeFormatValue,
  safeText,
  canonicalizeSample,
  validateFiniteRange,
  validateSampleRate,
  validateChannelCount,
  validateGain,
  validateU64,
  validateNonNegSafeInt,
  validateSafeIntRange,
  validateSignedInt,
  validateBoolean,
  validateFloat64Channel,
  type EditErrorCode,
} from "./error.js";

export {
  validateRangeU64,
  validateXfadeU64,
  validatePieceBudgetU64,
  validateUndoDepthU64,
  splitPieceBounds,
  cutLengthAfter,
  pasteLengthAfter,
  snapWindowBounds,
  type FrameCount,
  type PieceCount,
  type UndoStep,
} from "./warrant_ops.js";

export { BufferId, AudioSource } from "./buffer.js";

export {
  CrossfadeCurve,
  FadeKind,
  SourceSpan,
  SilencePiece,
  CrossfadePiece,
  AudioPiece,
  AudioClipboard,
  validateCrossfadeCurve,
  validateFadeKind,
  crossfadeGainsAt,
  validatePieceNode,
  checkXfadeDepth,
  slicePieceAtDepth,
  slicePieceList,
  slicePieceListAt,
  reversePieceAtDepth,
  invertPieceAtDepth,
  scalePieceGainAtDepth,
  reversePieceList,
  invertPieceList,
  scalePieceListGain,
  coalescePieces,
  sumPieceFrames,
  validatePieceListBudget,
  type AudioPieceNode,
} from "./edit.js";

export {
  RENDER_CHUNK_FRAMES,
  PCM_MAX_CHANNELS,
  PCM_MAX_SAMPLE_RATE_HZ,
  PCM_MAX_SAMPLES,
  PCM_MAX_DURATION_SECONDS,
  PCM_MAX_WAV_BYTES,
  WorkBudget,
  renderRangeFromPieces,
  validateWavExportLimits,
  encodeWavBytes,
} from "./render.js";

export {
  EditCommand,
  UndoRedoCommandStack,
  CompRegion,
  AudioDocument,
  type CompTakesOptions,
} from "./document.js";
