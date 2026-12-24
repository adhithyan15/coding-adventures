/**
 * Bounded work-budget accounting for `@coding-adventures/audio-waveform-peaks` (`AUD07`).
 *
 * ## Literate Budget Model
 *
 * Both `WaveformPyramid` and `SpectrogramCache` enforce `WorkBudget` upfront
 * (before allocating or mutating state) and inside every inner loop,
 * guaranteeing zero uncharged full-buffer scans or tile clones
 * (**CWE-400 / CWE-407 / CWE-835**).
 *
 * Any exhaustion zeroes `#remaining = 0` before throwing `WorkBudgetExhausted`,
 * and spent work is never rolled back on error. Instances are authenticated via
 * a module-private `WeakSet<WorkBudget>` to defeat prototype-spoofed objects.
 */

import {
  MAX_WORK_BUDGET,
  PeaksError,
  safeFormatValue,
  validateNonNegSafeInt,
} from "./error.js";

const validWorkBudgets = new WeakSet<WorkBudget>();

/** Explicit bounded non-rollback work counter (`0 <= limit <= MAX_WORK_BUDGET`). */
export class WorkBudget {
  readonly #limit: number;
  #remaining: number;

  constructor(limit: number = MAX_WORK_BUDGET) {
    const lim = validateNonNegSafeInt("limit", limit);
    if (lim > MAX_WORK_BUDGET) {
      throw PeaksError.limitExceeded("MAX_WORK_BUDGET", lim, MAX_WORK_BUDGET);
    }
    this.#limit = lim;
    this.#remaining = lim;
    validWorkBudgets.add(this);
  }

  /** Construct a `WorkBudget` with `limit` in `0..=MAX_WORK_BUDGET`. */
  static new(limit: number): WorkBudget {
    return new WorkBudget(limit);
  }

  /** Construct a `WorkBudget` initialized to `MAX_WORK_BUDGET`. */
  static defaultMax(): WorkBudget {
    return new WorkBudget(MAX_WORK_BUDGET);
  }

  /** Return configured budget ceiling. */
  limit(): number {
    return this.#limit;
  }

  /** Return remaining uncharged work units. */
  remaining(): number {
    return this.#remaining;
  }

  /** Return work units charged so far. */
  spent(): number {
    return this.#limit - this.#remaining;
  }

  /**
   * Verify upfront that at least `needed` units remain.
   * Exhaustion zeroes `#remaining` before throwing `WorkBudgetExhausted`.
   */
  checkAvailable(needed: number): void {
    const req = validateNonNegSafeInt("units", needed);
    if (req > this.#remaining) {
      const prev = this.#remaining;
      this.#remaining = 0;
      throw PeaksError.workBudgetExhausted(req, prev);
    }
  }

  /**
   * Charge `units` against remaining budget without rollback.
   * Exhaustion zeroes `#remaining` before throwing `WorkBudgetExhausted`.
   */
  charge(units: number): void {
    const req = validateNonNegSafeInt("units", units);
    if (req > this.#remaining) {
      const prev = this.#remaining;
      this.#remaining = 0;
      throw PeaksError.workBudgetExhausted(req, prev);
    }
    this.#remaining -= req;
  }

  /** Compare configured limit and remaining budget against `other`. */
  equals(other: unknown): boolean {
    if (!(other instanceof WorkBudget) || !validWorkBudgets.has(other)) {
      return false;
    }
    return this.#limit === other.#limit && this.#remaining === other.#remaining;
  }
}

/** Validate that `budget` is a genuine `WorkBudget` via `instanceof` + `WeakSet`. */
export function assertWorkBudget(budget: unknown): WorkBudget {
  if (!(budget instanceof WorkBudget) || !validWorkBudgets.has(budget)) {
    throw PeaksError.invalidParameter(
      "budget",
      `expected WorkBudget, got ${safeFormatValue(budget)}`,
    );
  }
  return budget;
}

/** Resolve an optional `WorkBudget`, defaulting to a fresh `MAX_WORK_BUDGET`. */
export function resolveWorkBudget(budget?: WorkBudget): WorkBudget {
  if (budget === undefined) {
    return WorkBudget.defaultMax();
  }
  return assertWorkBudget(budget);
}
