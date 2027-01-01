/**
 * Public entry point for `@coding-adventures/filesystem-test-kit`.
 * Explicit named re-exports only (VER37 §4.1).
 */

export { Xorshift32 } from "./prng.js";

export {
  HyrumRelianceError,
  MANDATORY_SHATTER_SCHEDULES,
  type AsyncSettlementMode,
  type ReadDirOrderMode,
  type ShatterRunOptions,
  type ShatterRunReport,
  type ShatterSchedule,
  createShatterShim,
  createShatteringFileSystem,
  renderMarkdownWitness,
  runAgainstShatteringDoubles,
} from "./shatter.js";

export {
  type CweSuiteResult,
  type DownwardOptions,
  type DownwardVerificationReport,
  runDownwardVerification,
  verifyErrorExclusivityObligationInLane,
} from "./conformance.js";
