/**
 * @coding-adventures/fuzz
 *
 * Standalone TypeScript Level 2 coverage-guided fuzz testing engine with
 * deterministic mutator algebra, 65,536-bit bitmap coverage tracking, crash
 * deduplication, and zero runtime dependencies (VER06).
 */

export {
  SplitMix64,
  fnv1a64,
  FID_FUZZ_CRASH,
  FID_FUZZ_TIMEOUT,
  FID_FUZZ_OOM,
  FID_FUZZ_LEAK,
  FID_FUZZ_PANIC,
  FUZZ_FAILURE_IDS,
  isFuzzFailureId,
  bitFlip,
  byteFlip,
  byteArithmetic,
  boundaryInsert,
  blockDelete,
  blockInsert,
  blockDuplicate,
  splice,
  mutateSequence,
  corpusAdmit,
  COVERAGE_MAP_SIZE,
  COVERAGE_BYTES,
  CoverageBitmap,
  crashSignature,
  isDuplicateCrash,
  formatTapFailure,
  calculateEnergy,
  FuzzOutcome,
  FuzzOptions,
  CrashRecord,
  FuzzReport,
  FuzzPhaseStats,
  MAX_RECORDED_CRASHES,
  MAX_CRASH_FRAMES,
  MAX_CRASH_TEXT_UNITS,
  MAX_CRASH_INPUT_BYTES,
  MAX_CRASH_INPUT_TOTAL_BYTES,
  MAX_SEED_BYTES,
  MAX_CORPUS_BYTES,
  CorpusSeed,
  minimizeCrashingInput,
  fuzzTarget,
} from "./fuzz.js";
