/**
 * Explicit non-rollback CPU work and cumulative heap allocation budgeting (`AUD10`).
 *
 * ## Security Discipline (**CWE-400 / CWE-789**)
 * - **Brand Authentication**: `WorkBudget` instances are tracked in a private
 *   `WeakSet` (`assertWorkBudget`) and frozen against expando mutation so
 *   prototype-spoofed objects cannot bypass accounting.
 * - **Upfront Checks**: Large scans or buffer allocations call
 *   `checkAvailable(work, allocBytes)` before allocating or iterating.
 * - **No Rollback on Exhaustion**: When `charge`, `chargeAlloc`, or
 *   `checkAvailable` exceeds remaining capacity, `#remaining` / `#remainingAlloc`
 *   is immediately zeroed before throwing so repeated failing calls cannot
 *   amplify CPU or memory usage.
 */

import {
  BundleError,
  MAX_ALLOC_BYTES,
  MAX_WORK_BUDGET,
  safeFormatValue,
  validateNonNegSafeInt,
} from "./error.js";

const validWorkBudgets = new WeakSet<WorkBudget>();

/** Cumulative CPU work and heap allocation budget (**CWE-400 / CWE-789**). */
export class WorkBudget {
  readonly #maxWork: number;
  #spentWork: number;
  #remaining: number;
  readonly #maxAllocBytes: number;
  #allocUsed: number;
  #remainingAlloc: number;

  constructor(
    maxWork: number = MAX_WORK_BUDGET,
    maxAllocBytes: number = MAX_ALLOC_BYTES,
  ) {
    const mw = validateNonNegSafeInt("max_work", maxWork);
    if (mw > MAX_WORK_BUDGET) {
      throw BundleError.limitExceeded("MAX_WORK_BUDGET", mw, MAX_WORK_BUDGET);
    }
    const ma = validateNonNegSafeInt("max_alloc_bytes", maxAllocBytes);
    if (ma > MAX_ALLOC_BYTES) {
      throw BundleError.limitExceeded("MAX_ALLOC_BYTES", ma, MAX_ALLOC_BYTES);
    }
    this.#maxWork = mw;
    this.#spentWork = 0;
    this.#remaining = mw;
    this.#maxAllocBytes = ma;
    this.#allocUsed = 0;
    this.#remainingAlloc = ma;
    validWorkBudgets.add(this);
    Object.freeze(this);
  }

  /** Construct a fresh budget with `MAX_WORK_BUDGET` and `MAX_ALLOC_BYTES`. */
  static new(): WorkBudget {
    return new WorkBudget(MAX_WORK_BUDGET, MAX_ALLOC_BYTES);
  }

  /** Construct a budget with caller-specified bounds capped at global limits. */
  static withLimits(
    maxWork: number = MAX_WORK_BUDGET,
    maxAllocBytes: number = MAX_ALLOC_BYTES,
  ): WorkBudget {
    return new WorkBudget(maxWork, maxAllocBytes);
  }

  /** Configured maximum work units. */
  maxWork(): number {
    return this.#maxWork;
  }

  /** Configured maximum work units (alias for `maxWork`). */
  limit(): number {
    return this.#maxWork;
  }

  /** Work units spent so far (monotonic; never rolled back). */
  spentWork(): number {
    return this.#spentWork;
  }

  /** Remaining work units before exhaustion. */
  remainingWork(): number {
    return this.#remaining;
  }

  /** Remaining work units before exhaustion (alias for `remainingWork`). */
  remaining(): number {
    return this.#remaining;
  }

  /** Configured maximum cumulative allocation bytes. */
  maxAllocBytes(): number {
    return this.#maxAllocBytes;
  }

  /** Cumulative allocation bytes charged so far (monotonic). */
  allocUsed(): number {
    return this.#allocUsed;
  }

  /** Remaining allocation bytes before limit failure. */
  remainingAlloc(): number {
    return this.#remainingAlloc;
  }

  /**
   * Verify upfront that `work` units and `allocBytes` are available.
   * Zeroes the exhausted dimension before throwing.
   */
  checkAvailable(work: number, allocBytes = 0): void {
    const w = validateNonNegSafeInt("units", work);
    const ab = validateNonNegSafeInt("alloc_bytes", allocBytes);
    if (w > this.#remaining) {
      const rem = this.#remaining;
      this.#remaining = 0;
      this.#spentWork = this.#maxWork;
      throw BundleError.workBudgetExhausted(w, rem);
    }
    if (ab > this.#remainingAlloc) {
      const used = this.#allocUsed;
      this.#remainingAlloc = 0;
      this.#allocUsed = this.#maxAllocBytes;
      const actual =
        used <= Number.MAX_SAFE_INTEGER - ab
          ? used + ab
          : Number.MAX_SAFE_INTEGER;
      throw BundleError.limitExceeded(
        "MAX_ALLOC_BYTES",
        actual,
        this.#maxAllocBytes,
      );
    }
  }

  /** Charge `units` work against this budget; never rolls back. */
  charge(units: number): void {
    const u = validateNonNegSafeInt("units", units);
    if (u > this.#remaining) {
      const rem = this.#remaining;
      this.#remaining = 0;
      this.#spentWork = this.#maxWork;
      throw BundleError.workBudgetExhausted(u, rem);
    }
    this.#spentWork += u;
    this.#remaining -= u;
  }

  /** Charge `byteCount` cumulative allocation bytes; never rolls back. */
  chargeAlloc(byteCount: number): void {
    const b = validateNonNegSafeInt("byte_count", byteCount);
    if (b > this.#remainingAlloc) {
      const used = this.#allocUsed;
      this.#remainingAlloc = 0;
      this.#allocUsed = this.#maxAllocBytes;
      const actual =
        used <= Number.MAX_SAFE_INTEGER - b
          ? used + b
          : Number.MAX_SAFE_INTEGER;
      throw BundleError.limitExceeded(
        "MAX_ALLOC_BYTES",
        actual,
        this.#maxAllocBytes,
      );
    }
    this.#allocUsed += b;
    this.#remainingAlloc -= b;
  }

  /** Atomically verify and charge both `work` units and `allocBytes`. */
  chargeBoth(work: number, allocBytes: number): void {
    this.checkAvailable(work, allocBytes);
    this.#spentWork += work;
    this.#remaining -= work;
    this.#allocUsed += allocBytes;
    this.#remainingAlloc -= allocBytes;
  }
}

/** Validate that `budget` is a genuine `WorkBudget` via `instanceof` + `WeakSet`. */
export function assertWorkBudget(budget: unknown): WorkBudget {
  if (!(budget instanceof WorkBudget) || !validWorkBudgets.has(budget)) {
    throw BundleError.invalidInput(
      "budget",
      `expected WorkBudget, got ${safeFormatValue(budget)}`,
    );
  }
  return budget;
}

/** Validate an optional `WorkBudget` argument, defaulting to a fresh budget. */
export function resolveWorkBudget(budget?: WorkBudget): WorkBudget {
  if (budget === undefined) {
    return new WorkBudget(MAX_WORK_BUDGET, MAX_ALLOC_BYTES);
  }
  return assertWorkBudget(budget);
}
