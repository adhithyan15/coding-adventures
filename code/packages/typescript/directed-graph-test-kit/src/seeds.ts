/**
 * seeds.ts -- which runs a shimmed test gets (VER37 section 5.4)
 * ==============================================================
 *
 * A shimmed test does not run once. It runs once per SCHEDULE, and in each
 * schedule the kit varies everything the contract leaves unspecified in a
 * different way. A test that passes in every schedule relies only on what
 * the contract promises.
 *
 * Where the schedules come from
 * -----------------------------
 *
 *     test name ──────────────┐
 *                             ├──▶ 8 MANDATORY seeds   (schedules 0..7)
 *     "mandatory/0" .. "/7" ──┘
 *
 *     suite seed ─────────────┐
 *     test name ──────────────┼──▶ K RANDOM seeds      (schedules 8..8+K-1)
 *     "random/0" .. "/K-1" ───┘
 *
 * The mandatory seeds depend on the test's NAME ALONE. Editing a comment, or
 * anything else in the suite's inputs, cannot change them, so nobody can
 * "grind" a seed until a fragile test happens to pass (VER37: no grinding).
 * The random seeds depend on the suite seed as well. In VER37 that seed is
 * the digest of the package's inputs, written by a build step to
 * `.ver37/seed.json`; a daily run raises K from 3 to 32.
 *
 * Every schedule also says how the step meter is shattered. The mandatory
 * schedules walk the four meter modes in turn, twice; the random ones mix
 * them, choosing a mode per report.
 *
 *     schedule   0            1      2         3            4 ..  7    8 ..
 *     meter      as-reported  split  inflated  extra-calls  (again)    mixed
 *
 * Everything here is pure arithmetic on the seed: no clock, no environment,
 * no host call of any kind (CLAUDE.md rule 17).
 */

import { SplitMix64, fnv1a64 } from "@coding-adventures/test-bootstrap/prng";

/**
 * The seed artifact VER37 section 5.4 describes: the digest of a package's
 * inputs, and the date only on the daily run.
 *
 *     {"schema": "ver37.seed/1", "inputs": "<sha256>", "date": null}
 */
export interface Ver37SeedArtifact {
  readonly schema: "ver37.seed/1";
  readonly inputs: string;
  readonly date: string | null;
}

/** What a suite may be seeded with: a number, text, or the seed artifact. */
export type SuiteSeed = bigint | number | string | Ver37SeedArtifact;

/**
 * How one schedule shatters the step meter. A meter is told how much work an
 * algorithm did; how many units, and in how many calls, is not promised.
 *
 *     as-reported   meter(u)                     the units as the graph says
 *     split         meter(a), meter(u - a)       one report, several calls
 *     inflated      meter(u + k), k in 1..3      more units than reported
 *     extra-calls   meter(u), meter(k)           a call nobody reported
 *     mixed         one of the four above, chosen afresh for each report
 */
export type MeterMode = "as-reported" | "split" | "inflated" | "extra-calls" | "mixed";

/** One run of a shimmed test. */
export interface Schedule {
  /** Its place in the run, from 0. Pass it as `replay` to run it alone. */
  readonly index: number;
  /** Mandatory schedules come from the test name; random ones also from
   * the suite seed. */
  readonly kind: "mandatory" | "random";
  /** The seed every shattered value of this run is drawn from. */
  readonly seed: bigint;
  /** How this run shatters the step meter. */
  readonly meter: MeterMode;
}

/** VER37 section 5.4: seeds 0 to 7, from the test name alone. */
export const MANDATORY_SCHEDULES = 8;
/** VER37 section 5.4: K = 3 random seeds in pull requests (32 daily). */
export const DEFAULT_RANDOM_SCHEDULES = 3;
/** The most random schedules a suite may ask for. */
export const MAX_RANDOM_SCHEDULES = 1024;

/** The meter modes the mandatory schedules walk through, in order. */
const MANDATORY_METER_MODES: readonly MeterMode[] = Object.freeze([
  "as-reported",
  "split",
  "inflated",
  "extra-calls",
]);

const encoder = new TextEncoder();

/** The 64-bit FNV-1a digest of text, read as UTF-8. */
function digest(text: string): bigint {
  return fnv1a64(encoder.encode(text));
}

/**
 * A suite seed as 64 bits.
 *
 *     12n, 12               ──▶ 12
 *     "pull-request-4711"   ──▶ FNV-1a of its UTF-8 bytes
 *     {schema, inputs, date} ──▶ FNV-1a of inputs and date
 *
 * Anything else is a mistake in the test file, refused with a `TypeError`
 * or a `RangeError` rather than silently treated as some default.
 */
export function normaliseSeed(seed: SuiteSeed): bigint {
  if (typeof seed === "bigint") {
    if (seed < 0n) throw new RangeError("a suite seed may not be negative");
    return BigInt.asUintN(64, seed);
  }
  if (typeof seed === "number") {
    if (!Number.isSafeInteger(seed) || seed < 0) {
      throw new RangeError("a numeric suite seed must be a non-negative safe integer");
    }
    return BigInt(seed);
  }
  if (typeof seed === "string") return digest(seed);
  if (
    typeof seed === "object" && seed !== null &&
    seed.schema === "ver37.seed/1" && typeof seed.inputs === "string" &&
    (seed.date === null || typeof seed.date === "string")
  ) {
    return digest(`${seed.inputs}\n${seed.date ?? ""}`);
  }
  throw new TypeError("a suite seed is a bigint, a number, a string or a ver37.seed/1 artifact");
}

/** Mixes two 64-bit values into a well-spread third. */
function mix(a: bigint, b: bigint): bigint {
  return new SplitMix64(a ^ b).nextU64();
}

/**
 * Every schedule of the test called `name`: the eight mandatory ones, then
 * `randomCount` random ones.
 */
export function schedulesFor(name: string, suiteSeed: bigint, randomCount: number): Schedule[] {
  const nameDigest = digest(name);
  const schedules: Schedule[] = [];
  for (let i = 0; i < MANDATORY_SCHEDULES; i++) {
    schedules.push(Object.freeze({
      index: i,
      kind: "mandatory",
      seed: mix(digest(`directed-graph-test-kit/mandatory/${i}`), nameDigest),
      meter: MANDATORY_METER_MODES[i % MANDATORY_METER_MODES.length],
    }));
  }
  for (let k = 0; k < randomCount; k++) {
    schedules.push(Object.freeze({
      index: MANDATORY_SCHEDULES + k,
      kind: "random",
      seed: mix(digest(`directed-graph-test-kit/random/${k}`) ^ suiteSeed, nameDigest),
      meter: "mixed",
    }));
  }
  return schedules;
}

/** A seed as sixteen hex digits, the way failures print it. */
export function seedText(seed: bigint): string {
  return `0x${seed.toString(16).padStart(16, "0")}`;
}
