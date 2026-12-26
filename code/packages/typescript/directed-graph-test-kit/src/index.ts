/**
 * @coding-adventures/directed-graph-test-kit
 * ==========================================
 *
 * The shattering test kit for the directed-graph contract
 * (`code/specs/contracts/directed-graph/directed-graph.warrant`), written by
 * hand as the template a Warrant generator will later reproduce (VER37
 * section 5.8, the composer's shatter shim).
 *
 * A consumer's test registered with `shimTest` runs once per schedule. In
 * each it gets real graphs inside wrappers that pass every PROMISED
 * dimension through untouched (results, their canonical order, error codes,
 * error classes, which error wins, all-or-nothing, the output budget) and
 * vary every UNSPECIFIED one (error text, extra fields on errors, how errors
 * display, the step meter's units). A test that relies on something the
 * contract never promised fails in its own pull request.
 *
 *     seeds.ts        which runs a test gets (8 mandatory + K random)
 *     dimensions.ts   how each unspecified dimension is shattered
 *     graphs.ts       real graphs behind forwarding wrappers
 *     kit.ts          what a test body is handed
 *     shim.ts         shimSuite / shimTest / ShimFailure
 *
 * The entry exports the suite, the kit's types and nothing that builds a
 * graph outside a schedule.
 */

export { shimSuite, ShimFailure, type ShimBody, type ShimSuiteOptions, type ShimTest, type TestRegistrar } from "./shim.js";
export type { Kit, RenderableGraph } from "./kit.js";
export type { GraphPort, LabeledGraphPort } from "./graphs.js";
export {
  DEFAULT_RANDOM_SCHEDULES,
  MANDATORY_SCHEDULES,
  type MeterMode,
  type Schedule,
  type SuiteSeed,
  type Ver37SeedArtifact,
} from "./seeds.js";
