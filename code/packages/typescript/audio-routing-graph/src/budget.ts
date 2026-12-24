/**
 * §2. Bounded Non-Rollback Work-Budget Accounting
 *
 * All graph traversals, topological sorts, PDC solves, delay-line block
 * operations, and automation evaluations operate against a `WorkBudget`:
 *
 * 1. Callers verify upfront capacity via `WorkBudget.checkAvailable` before
 *    scanning inputs or allocating staging buffers.
 * 2. Inner loops deduct work via `WorkBudget.charge`.
 * 3. Spent work is **never** rolled back on error, and **any** exhaustion
 *    (in `checkAvailable` or `charge`) permanently zeroes `#remaining = 0`
 *    before throwing `RoutingError("WorkBudgetExhausted")` (**CWE-400 / CWE-407**).
 * 4. Instances are authenticated via `WeakSet` (`assertWorkBudget`) to defeat
 *    prototype-spoofed objects.
 */

import {
  MAX_WORK_BUDGET,
  RoutingError,
  safeFormatValue,
  validateNonNegSafeInt,
} from "./error.js";

const validWorkBudgets = new WeakSet<WorkBudget>();

/**
 * Explicit bounded work counter (`0 <= limit <= MAX_WORK_BUDGET`).
 */
export class WorkBudget {
  readonly #limit: number;
  #remaining: number;

  constructor(limit: number = MAX_WORK_BUDGET) {
    const validLimit = validateNonNegSafeInt("limit", limit);
    if (validLimit > MAX_WORK_BUDGET) {
      throw RoutingError.limitExceeded(
        "MAX_WORK_BUDGET",
        validLimit,
        MAX_WORK_BUDGET,
      );
    }
    this.#limit = validLimit;
    this.#remaining = validLimit;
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

  /** Configured budget ceiling. */
  limit(): number {
    return this.#limit;
  }

  /** Remaining uncharged work units. */
  remaining(): number {
    return this.#remaining;
  }

  /** Work units permanently charged (or forfeited on exhaustion) so far. */
  spent(): number {
    return this.#limit - this.#remaining;
  }

  /**
   * Verify upfront that at least `needed` units remain without charging yet.
   *
   * Zeroes `#remaining = 0` before throwing `WorkBudgetExhausted` so a failed
   * probe cannot be retried with smaller workloads.
   */
  checkAvailable(needed: number): void {
    const n = validateNonNegSafeInt("needed", needed);
    if (n > this.#remaining) {
      const rem = this.#remaining;
      this.#remaining = 0;
      throw RoutingError.workBudgetExhausted(n, rem);
    }
  }

  /**
   * Permanently deduct `units` from the remaining budget.
   *
   * Zeroes `#remaining = 0` before throwing `WorkBudgetExhausted` if `units`
   * exceeds remaining capacity.
   */
  charge(units: number): void {
    const u = validateNonNegSafeInt("units", units);
    if (u > this.#remaining) {
      const rem = this.#remaining;
      this.#remaining = 0;
      throw RoutingError.workBudgetExhausted(u, rem);
    }
    this.#remaining -= u;
  }
}

/** Validate that `budget` is a genuine `WorkBudget` via `instanceof` + `WeakSet`. */
export function assertWorkBudget(budget: unknown): WorkBudget {
  if (!(budget instanceof WorkBudget) || !validWorkBudgets.has(budget)) {
    throw RoutingError.invalidParameter(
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
