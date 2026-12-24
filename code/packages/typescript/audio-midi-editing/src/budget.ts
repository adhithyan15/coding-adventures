/**
 * Hardened non-rollback `WorkBudget` and cumulative allocation accounting for
 * `@coding-adventures/audio-midi-editing` (`AUD09`).
 *
 * ## Security Discipline
 *
 * 1. Every processing routine validates inputs and calls `checkAvailable(...)`
 *    and `checkAlloc(...)` **upfront** before allocating arrays or scanning.
 * 2. `WorkBudget` instances are authenticated via `WeakSet` membership and
 *    `#private` fields (`assertWorkBudget`), rejecting prototype-spoofed mocks
 *    (**CWE-843 / CWE-1321**).
 * 3. Spent work and allocation bytes are **never** rolled back on error, and any
 *    work exhaustion zeroes `#remaining = 0` before throwing (**CWE-400 / CWE-407**).
 */

import {
  MAX_ALLOC_BYTES,
  MAX_WORK_BUDGET,
  MidiEditError,
  checkedAllocBytes,
  safeFormatValue,
  validateNonNegSafeInt,
} from "./error.js";
import { chargeWorkAndAllocNat } from "./warrant_ops.js";

const validWorkBudgets = new WeakSet<WorkBudget>();

/** Explicit non-rollback computational work and cumulative allocation counter. */
export class WorkBudget {
  readonly #workLimit: number;
  #remaining: number;
  readonly #allocLimit: number;
  #allocUsed: number;

  constructor(
    workLimit: number = MAX_WORK_BUDGET,
    allocLimit: number = MAX_ALLOC_BYTES,
  ) {
    const wl = validateNonNegSafeInt("work_limit", workLimit);
    if (wl > MAX_WORK_BUDGET) {
      throw MidiEditError.limitExceeded("MAX_WORK_BUDGET", wl, MAX_WORK_BUDGET);
    }
    const al = validateNonNegSafeInt("alloc_limit", allocLimit);
    if (al > MAX_ALLOC_BYTES) {
      throw MidiEditError.limitExceeded("MAX_ALLOC_BYTES", al, MAX_ALLOC_BYTES);
    }
    this.#workLimit = wl;
    this.#remaining = wl;
    this.#allocLimit = al;
    this.#allocUsed = 0;
    validWorkBudgets.add(this);
  }

  /** Construct a `WorkBudget` with explicit work and allocation caps. */
  static withLimits(workLimit: number, allocLimit: number): WorkBudget {
    return new WorkBudget(workLimit, allocLimit);
  }

  /** Construct a `WorkBudget` at `(MAX_WORK_BUDGET, MAX_ALLOC_BYTES)`. */
  static defaultMax(): WorkBudget {
    return new WorkBudget(MAX_WORK_BUDGET, MAX_ALLOC_BYTES);
  }

  /** Configured maximum work unit cap. */
  limit(): number {
    return this.#workLimit;
  }

  /** Remaining uncharged work units. */
  remaining(): number {
    return this.#remaining;
  }

  /** Work units permanently charged so far. */
  spent(): number {
    return this.#workLimit - this.#remaining;
  }

  /** Configured cumulative allocation cap in bytes. */
  allocLimit(): number {
    return this.#allocLimit;
  }

  /** Cumulative allocation bytes permanently charged so far. */
  allocUsed(): number {
    return this.#allocUsed;
  }

  /** Remaining cumulative allocation bytes available. */
  allocRemaining(): number {
    return this.#allocLimit - this.#allocUsed;
  }

  /** Verify upfront that at least `neededWork` units remain; zeroes `#remaining` on failure. */
  checkAvailable(neededWork: number): void {
    const u = validateNonNegSafeInt("needed_work", neededWork);
    if (u > this.#remaining) {
      const rem = this.#remaining;
      this.#remaining = 0;
      throw MidiEditError.workBudgetExhausted(u, rem);
    }
  }

  /** Verify upfront that `neededBytes` fit within the remaining allocation cap. */
  checkAlloc(neededBytes: number): void {
    const b = validateNonNegSafeInt("needed_bytes", neededBytes);
    const total = BigInt(this.#allocUsed) + BigInt(b);
    if (total > BigInt(this.#allocLimit)) {
      throw MidiEditError.limitExceeded(
        "MAX_ALLOC_BYTES",
        total,
        this.#allocLimit,
      );
    }
  }

  /** Verify upfront that `count * elemBytes` fit within the allocation cap. */
  checkAllocItems(count: number, elemBytes: number): number {
    const totalBytes = checkedAllocBytes(count, elemBytes);
    this.checkAlloc(totalBytes);
    return totalBytes;
  }

  /** Permanently charge `units` of work; zeroes `#remaining` on exhaustion. */
  charge(units: number): void {
    const u = validateNonNegSafeInt("units", units);
    if (u > this.#remaining) {
      const rem = this.#remaining;
      this.#remaining = 0;
      throw MidiEditError.workBudgetExhausted(u, rem);
    }
    const next = chargeWorkAndAllocNat(
      BigInt(this.#remaining),
      BigInt(u),
      BigInt(this.#allocUsed),
      0n,
    );
    this.#remaining = Number(next.workRemaining);
  }

  /** Permanently charge `nBytes` of cumulative allocation against `this`. */
  chargeAlloc(nBytes: number): void {
    this.checkAlloc(nBytes);
    const next = chargeWorkAndAllocNat(
      BigInt(this.#remaining),
      0n,
      BigInt(this.#allocUsed),
      BigInt(nBytes),
    );
    this.#allocUsed = Number(next.allocUsed);
  }

  /** Check and permanently charge `count * elemBytes` allocation and `workUnits`. */
  reserveOutput(count: number, elemBytes: number, workUnits: number): void {
    const totalBytes = this.checkAllocItems(count, elemBytes);
    this.checkAvailable(workUnits);
    this.charge(workUnits);
    this.chargeAlloc(totalBytes);
  }
}

/** Validate that `budget` is a genuine `WorkBudget` via `instanceof` + `WeakSet`. */
export function assertWorkBudget(budget: unknown): WorkBudget {
  if (!(budget instanceof WorkBudget) || !validWorkBudgets.has(budget)) {
    throw MidiEditError.invalidParameter(
      "budget",
      `expected WorkBudget, got ${safeFormatValue(budget)}`,
    );
  }
  return budget;
}

/** Validate an optional `WorkBudget`, defaulting to `WorkBudget.defaultMax()`. */
export function resolveWorkBudget(budget?: WorkBudget): WorkBudget {
  if (budget === undefined) {
    return WorkBudget.defaultMax();
  }
  return assertWorkBudget(budget);
}
