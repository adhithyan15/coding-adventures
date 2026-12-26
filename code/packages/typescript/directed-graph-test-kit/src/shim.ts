/**
 * shim.ts -- `shimSuite` and `shimTest` (VER37 section 5.8)
 * =========================================================
 *
 * The entry point a consumer's test file uses:
 *
 *     import { it } from "@coding-adventures/test-bootstrap";
 *     import { shimSuite } from "@coding-adventures/directed-graph-test-kit";
 *
 *     const shimTest = shimSuite({ seed: "cli-builder flag graph", test: it });
 *
 *     shimTest("finds the cycle", (kit) => {
 *       const g = kit.graph();
 *       g.addEdge("a", "b");
 *       g.addEdge("b", "a");
 *       expect(g.findCycle()).toEqual(["a", "b", "a"]);
 *     });
 *
 * `shimTest(name, body)` registers ONE test with the injected `test`
 * function. When the runner runs it, the body runs once per schedule
 * (seeds.ts): eight mandatory schedules, then the random ones, one after the
 * other, each with a fresh kit. The first schedule whose run throws ends the
 * test with a `ShimFailure` that says which schedule it was and how to run
 * that schedule alone:
 *
 *     directed-graph-test-kit: "finds the cycle" failed under schedule 2 of 11
 *     (mandatory, seed 0x5be0cd19137e2179, meter inflated): AssertionError: ..
 *       replay: shimSuite({ seed: <same seed>, test, replay: 2 }) runs schedule 2 alone
 *
 * A failure that appears under some seeds and not others is not "flaky". It
 * means the test relies on something the contract leaves open, and the
 * test, not the kit, needs fixing.
 *
 * Why is `test` injected? The kit is library code: it imports no test runner
 * and touches no host API (CLAUDE.md rules 16 and 17). The caller passes the
 * `it` it already uses; the kit's own self-check passes a recorder instead
 * and runs the registered bodies itself.
 */

import { shatteringDimensions } from "./dimensions.js";
import { createKit, type Kit } from "./kit.js";
import {
  DEFAULT_RANDOM_SCHEDULES,
  MANDATORY_SCHEDULES,
  MAX_RANDOM_SCHEDULES,
  normaliseSeed,
  schedulesFor,
  seedText,
  type Schedule,
  type SuiteSeed,
} from "./seeds.js";
import { DirectedGraphError } from "@coding-adventures/directed-graph";

/** Registers one test with a runner: `it` or `test` from test-bootstrap or
 * `node:test` fits. */
export type TestRegistrar = (name: string, body: () => Promise<void>) => unknown;

/** A shimmed test body. It may be synchronous or return a promise. */
export type ShimBody = (kit: Kit) => void | Promise<void>;

/** Registers a test whose body runs once per schedule. */
export type ShimTest = (name: string, body: ShimBody) => void;

/** How a suite of shimmed tests is set up. */
export interface ShimSuiteOptions {
  /** The suite seed: the VER37 seed artifact, or any fixed text or number. It
   * chooses the random schedules; the mandatory ones ignore it. */
  readonly seed: SuiteSeed;
  /** The runner's test registrar, such as test-bootstrap's `it`. */
  readonly test: TestRegistrar;
  /** How many random schedules follow the eight mandatory ones. Default 3
   * (pull requests); VER37's daily run uses 32. */
  readonly randomSchedules?: number;
  /** Run only the schedule with this index: the replay a failure prints.
   * For local use; never commit it. */
  readonly replay?: number;
}

/** A shimmed test failed under one schedule. `cause` is what the body threw. */
export class ShimFailure extends Error {
  readonly testName: string;
  readonly schedule: Schedule;

  constructor(testName: string, schedule: Schedule, total: number, cause: unknown) {
    super(
      `directed-graph-test-kit: ${JSON.stringify(testName)} failed under schedule ` +
        `${schedule.index} of ${total} (${schedule.kind}, seed ${seedText(schedule.seed)}, ` +
        `meter ${schedule.meter}): ${summarise(cause)}\n` +
        `  replay: shimSuite({ seed: <same seed>, test, replay: ${schedule.index} }) ` +
        `runs schedule ${schedule.index} alone`,
      { cause },
    );
    this.name = "ShimFailure";
    this.testName = testName;
    this.schedule = schedule;
  }
}
Object.freeze(ShimFailure.prototype);
Object.freeze(ShimFailure);

/**
 * One line about what a body threw. A contract error's text is random under
 * the kit, so it is described by its code, which is what a reader needs.
 * Nothing thrown is ever converted with `String(..)`: a thrown value's own
 * `toString` may itself throw.
 */
function summarise(thrown: unknown): string {
  if (thrown instanceof DirectedGraphError) {
    return `uncaught ${thrown.codeName} (${thrown.code})`;
  }
  if (thrown instanceof Error) return `${thrown.name}: ${thrown.message}`;
  return `a thrown ${thrown === null ? "null" : typeof thrown}`;
}

/** Checks a whole-number option. */
function wholeNumber(value: unknown, min: number, max: number, what: string): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < min || value > max) {
    throw new RangeError(`${what} must be a whole number from ${min} to ${max}`);
  }
  return value;
}

/**
 * A suite of shimmed tests. Returns `shimTest`.
 */
export function shimSuite(options: ShimSuiteOptions): ShimTest {
  const suiteSeed = normaliseSeed(options.seed);
  const register = options.test;
  if (typeof register !== "function") throw new TypeError("shimSuite needs a test registrar, such as `it`");
  const randomCount = options.randomSchedules === undefined
    ? DEFAULT_RANDOM_SCHEDULES
    : wholeNumber(options.randomSchedules, 0, MAX_RANDOM_SCHEDULES, "randomSchedules");
  const total = MANDATORY_SCHEDULES + randomCount;
  const replay = options.replay === undefined
    ? undefined
    : wholeNumber(options.replay, 0, total - 1, "replay");

  const shimTest = (name: string, body: ShimBody): void => {
    if (typeof name !== "string") throw new TypeError("a shimmed test needs a name");
    if (typeof body !== "function") throw new TypeError("a shimmed test needs a body");
    register(name, async (): Promise<void> => {
      for (const schedule of schedulesFor(name, suiteSeed, randomCount)) {
        if (replay !== undefined && schedule.index !== replay) continue;
        const kit = createKit(schedule, shatteringDimensions(schedule));
        try {
          await body(kit);
        } catch (thrown) {
          throw new ShimFailure(name, schedule, total, thrown);
        }
      }
    });
  };
  return Object.freeze(shimTest);
}
