/**
 * dimensions.ts -- shattering what the contract does not promise
 * ===============================================================
 *
 * VER37 section 3.3: a dimension the contract promises is honoured exactly;
 * a dimension it is silent about is UNSPECIFIED, and the test kit varies it,
 * so that a consumer who relies on it fails in its own tests. The
 * directed-graph contract (`code/specs/contracts/directed-graph/README.md`,
 * "Promises and shattered dimensions") leaves these open:
 *
 *     dimension      what a plain graph does          what the kit does, per seed
 *     ------------   ------------------------------   ---------------------------------
 *     error text     a fixed message per code         random `message` and `stack`
 *     extra fields   none                             one string- and one symbol-keyed
 *     display        Error's toString, no toJSON      toString, toJSON, toPrimitive and
 *                                                     inspect return random text
 *     step meter     one call per report              split, inflated, extra calls
 *
 * And it promises these, which the kit therefore never touches: the error's
 * CODE (`DG-008`), its CODE NAME (`NODE_NOT_FOUND`), its CLASS
 * (`NodeNotFoundError`, so `instanceof` still works), which error wins, every
 * result, and its order.
 *
 * How an error is shattered
 * -------------------------
 *
 * The thrown error is never changed: it belongs to the graph package. The kit
 * builds a FRESH error of the same class, with the same code, and decorates
 * that one, which it owns (CI-S16: no code changes state it did not define):
 *
 *     thrown by the graph                    thrown to the consumer
 *     ┌──────────────────────────────┐       ┌───────────────────────────────────────┐
 *     │ NodeNotFoundError            │       │ NodeNotFoundError     (same class)    │
 *     │ code      "DG-008"           │  ──▶  │ code      "DG-008"    (same)          │
 *     │ codeName  "NODE_NOT_FOUND"   │       │ codeName  "NODE_NOT_FOUND" (same)     │
 *     │ message   "the node is not.."│       │ message   "q7 Ünder vat 3"  (random)  │
 *     │                              │       │ stack     random lines                │
 *     │                              │       │ shattered_1f0c..  "…"  (extra field)  │
 *     │                              │       │ Symbol(shattered:9a..) "…" (extra)    │
 *     │                              │       │ toString() / toJSON() / ..  random    │
 *     └──────────────────────────────┘       └───────────────────────────────────────┘
 *
 * Every random choice is drawn from the schedule's own seeded stream, so a
 * schedule replays exactly.
 */

import { DirectedGraphError, type GraphErrorName, type StepMeter } from "@coding-adventures/directed-graph";
import { SplitMix64 } from "@coding-adventures/test-bootstrap/prng";
import type { MeterMode, Schedule } from "./seeds.js";

/**
 * What a kit varies. Everything the kit hands out goes through one of these
 * two functions, so a kit built with dimensions that vary nothing (the
 * negative control in `fixtures/negative/`) is exactly the real package.
 */
export interface Dimensions {
  /** The value to throw in place of `thrown`. A contract error comes back
   * as a fresh, shattered error of the same class and code; anything else
   * comes back unchanged. */
  error(thrown: unknown): unknown;
  /** A meter to give the graph in place of the caller's `meter`. */
  meter(meter: StepMeter): StepMeter;
}

/** The key under which Node's `util.inspect` looks for a custom display.
 * Spelled with `Symbol.for`, so this module needs no host import. */
export const INSPECT = Symbol.for("nodejs.util.inspect.custom");

/**
 * A small seeded source of choices.
 *
 * Text is drawn from a deliberately mixed alphabet -- letters, digits,
 * punctuation, a combining accent, a character outside the Basic
 * Multilingual Plane -- so that a consumer who parses an error's text, or
 * measures it, meets something unlike the real message.
 */
class Choices {
  private readonly rng: SplitMix64;

  constructor(seed: bigint) {
    this.rng = new SplitMix64(seed);
  }

  /** A whole number in 0 .. n - 1. */
  below(n: number): number {
    return this.rng.bounded(n);
  }

  /** Sixteen hex digits. */
  hex(): string {
    return this.rng.nextU64().toString(16).padStart(16, "0");
  }

  /** Random text of 1 to 40 code points. */
  text(): string {
    const ALPHABET = [..."abcdefghijklmnopqrstuvwxyzQXZ0123456789 .,:;!?-_/()[]'\"é\u0301ß→\u{1F9EA}"];
    const length = 1 + this.below(40);
    let out = "";
    for (let i = 0; i < length; i++) out += ALPHABET[this.below(ALPHABET.length)];
    return out;
  }
}

/** Defines an own property of an object this module created. */
function define(target: object, key: PropertyKey, value: unknown, enumerable: boolean): void {
  Object.defineProperty(target, key, { value, enumerable, writable: true, configurable: true });
}

/** The meter modes a `mixed` schedule chooses among, per report. */
const MIXED_MODES: readonly Exclude<MeterMode, "mixed">[] = Object.freeze([
  "as-reported",
  "split",
  "inflated",
  "extra-calls",
]);

/**
 * The dimensions of one schedule, all shattered.
 */
export function shatteringDimensions(schedule: Schedule): Dimensions {
  const choose = new Choices(schedule.seed);

  // The names of the two extra fields are fixed for the whole schedule (they
  // come "from the seed"); their values are drawn afresh for every error.
  const extraKey = `shattered_${choose.hex().slice(0, 8)}`;
  const extraSymbol = Symbol(`shattered:${choose.hex().slice(0, 8)}`);

  const error = (thrown: unknown): unknown => {
    if (!(thrown instanceof DirectedGraphError)) return thrown;
    // Every class of the package takes the case name or nothing, and sets its
    // own code. A fresh one carries the same code, codeName and class.
    const Class = thrown.constructor as new (codeName: GraphErrorName) => DirectedGraphError;
    const fresh = new Class(thrown.codeName);
    if (
      fresh.code !== thrown.code ||
      fresh.codeName !== thrown.codeName ||
      Object.getPrototypeOf(fresh) !== Object.getPrototypeOf(thrown)
    ) {
      // Never vary a promise: if a fresh error would differ in anything the
      // contract promises, the original goes out unchanged.
      return thrown;
    }
    const message = choose.text();
    define(fresh, "message", message, false);
    define(fresh, "stack", `${choose.text()}\n    at ${choose.text()}\n    at ${choose.text()}`, false);
    define(fresh, extraKey, choose.text(), true);
    define(fresh, extraSymbol, choose.text(), true);
    const shown = [choose.text(), choose.text(), choose.text(), choose.text()];
    define(fresh, "toString", () => shown[0], false);
    define(fresh, "toJSON", () => shown[1], false);
    define(fresh, Symbol.toPrimitive, () => shown[2], false);
    define(fresh, INSPECT, () => shown[3], false);
    return fresh;
  };

  /** Reports `units` to `meter` the way `mode` says. */
  const report = (meter: StepMeter, mode: Exclude<MeterMode, "mixed">, units: number): void => {
    switch (mode) {
      case "as-reported":
        meter(units);
        return;
      case "split": {
        // Whole units split into whole pieces; anything else (never reported
        // by the package, but a meter is the caller's function) goes on as
        // it came, followed by an empty report.
        if (Number.isSafeInteger(units) && units >= 2) {
          const first = 1 + choose.below(units - 1);
          meter(first);
          meter(units - first);
        } else {
          meter(units);
          meter(0);
        }
        return;
      }
      case "inflated":
        meter(units + 1 + choose.below(3));
        return;
      case "extra-calls":
        meter(units);
        meter(1 + choose.below(3));
        return;
    }
  };

  const meter = (given: StepMeter): StepMeter => (units: number): void => {
    const mode = schedule.meter === "mixed" ? MIXED_MODES[choose.below(MIXED_MODES.length)] : schedule.meter;
    report(given, mode, units);
  };

  return Object.freeze({ error, meter });
}
