/**
 * How big a machine may be, and how much work an algorithm may do on it.
 *
 * The numbers are the ceilings of the Warrant contract. The size of a machine
 * is judged when it is built, so nothing that accepts a machine has to wonder.
 * The work of an algorithm is judged while it runs.
 *
 * === Why count work, not time? ===
 *
 * A count is the same on every computer: the same input is always refused or
 * always accepted, and a test can sit exactly on the boundary.
 *
 * @module limits
 */

import { SmError, StateMachineError } from "./errors.js";

/** The most states a machine may have (`max_states`). */
export const MAX_STATES = 4096;

/** The most symbols one alphabet may have (`max_symbols`). */
export const MAX_SYMBOLS = 256;

/**
 * The most work one conversion or minimisation may do (`max_work`): rules
 * examined, or table entries read.
 */
export const MAX_WORK = 16_777_216;

/** A caller's limit, or the ceiling; anything outside 1..ceiling is refused. */
export function lowered(value: number | undefined, ceiling: number): number {
  if (value === undefined) {
    return ceiling;
  }
  if (!Number.isInteger(value) || value < 1 || value > ceiling) {
    throw new StateMachineError(
      SmError.INVALID_LIMIT,
      `A limit must be a whole number from 1 to ${ceiling}`,
      value,
    );
  }
  return value;
}

/** Refuse a machine with more than `limit` states. */
export function checkStateCount(count: number, limit: number = MAX_STATES): void {
  if (count > limit) {
    throw new StateMachineError(
      SmError.STATE_LIMIT_EXCEEDED,
      `A machine may have at most ${limit} states here`,
      count,
    );
  }
}

/** Refuse an alphabet with more than `limit` symbols. */
export function checkSymbolCount(count: number, limit: number = MAX_SYMBOLS): void {
  if (count > limit) {
    throw new StateMachineError(
      SmError.SYMBOL_LIMIT_EXCEEDED,
      `An alphabet may have at most ${limit} symbols here`,
      count,
    );
  }
}

/**
 * A meter for `limit` units of work. Call `spend` *before* doing the work it
 * pays for.
 */
export function workMeter(limit: number): (units: number) => void {
  let spent = 0;
  return (units) => {
    spent += units;
    if (spent > limit) {
      throw new StateMachineError(
        SmError.WORK_LIMIT_EXCEEDED,
        "The work budget of this operation is used up",
      );
    }
  };
}
