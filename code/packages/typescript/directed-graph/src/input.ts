/**
 * input.ts -- reading a caller's values exactly once
 * ==================================================
 *
 * TypeScript's types vanish at run time. Whatever a caller passes in -- an
 * options object, a property bag, a list of pairs, an iterable of names --
 * may be a getter that throws, a getter that answers differently the second
 * time it is asked, a Proxy whose traps throw, or a list that claims four
 * billion entries. This module is the one place the package reads such
 * values, and it follows three rules:
 *
 *   1. READ ONCE. Every part of a caller's value is read exactly once, into a
 *      fresh array or object the package owns. Checks run on that copy, and
 *      that same copy is what gets stored or rendered, so a value cannot pass
 *      a check and then change before it is used (CWE-367):
 *
 *          caller's bag           copy                  stored
 *          { get k() {...} }  ──▶ [["k", "ok"]]  ──▶ check ──▶ "ok"
 *                     (read once)               (never re-read)
 *
 *   2. BOUND FIRST. A list is refused on its length before any entry is read,
 *      so a sparse array of length 2^32 - 1 costs one comparison, not an
 *      out-of-memory crash (CWE-400, CWE-770). An iterable is read one
 *      element at a time and abandoned the moment it passes its limit, so an
 *      endless iterator is refused rather than followed forever (CWE-835).
 *
 *   3. CLOSED ERRORS. Anything the caller's own code throws while being read
 *      becomes the contract error for that input (`refuse`), so every
 *      failure a caller can see is a DirectedGraphError with a contract code.
 *      The caller's exception is dropped on purpose: it may hold their data,
 *      and the contract promises errors hold none (CWE-209).
 *
 * A contract error thrown while reading -- a limit passed, say -- is passed
 * through unchanged.
 */

import { DirectedGraphError, InvalidPropertyError, PropertyLimitExceededError } from "./errors.js";

/** Makes the error to throw for one kind of input. */
export type Refusal = () => DirectedGraphError;

/** Runs `read`; any throw that is not already a contract error becomes
 * `refuse()`. */
export function guarded<T>(read: () => T, refuse: Refusal): T {
  try {
    return read();
  } catch (error) {
    if (error instanceof DirectedGraphError) throw error;
    throw refuse();
  }
}

/**
 * Reads the named fields of an options object, each once, into a plain
 * object with no prototype. `undefined` means "no options" and gives
 * `undefined`; anything else that is not an object is refused.
 *
 *     readFields({ limits: L, extra: 1 }, ["limits", "meter"], refuse)
 *       ──▶ { limits: L, meter: undefined }      (extra is ignored)
 */
export function readFields<K extends string>(
  given: unknown,
  keys: readonly K[],
  refuse: Refusal,
): Readonly<Record<K, unknown>> | undefined {
  if (given === undefined) return undefined;
  if (given === null || typeof given !== "object") throw refuse();
  return guarded(() => {
    const out = Object.create(null) as Record<K, unknown>;
    for (const key of keys) out[key] = (given as Record<K, unknown>)[key];
    return Object.freeze(out);
  }, refuse);
}

/**
 * Copies a property input -- an object, or a list of [key, value] pairs --
 * into fresh pairs. Keys and values are NOT judged here (the graph does that
 * on the copy); only the shape is.
 *
 * A list longer than `maxProperties` is refused on its length alone, before
 * any entry is read: such a list could never be stored anyway. (This puts the
 * limit before validity for an over-long list, the one place the contract's
 * precedence gives way to a bound on work.)
 *
 *     { a: 1, b: 2 }            ──▶ [["a", 1], ["b", 2]]   own enumerable
 *     [["a", 1], ["b", 2]]      ──▶ [["a", 1], ["b", 2]]   string keys only
 *     [["a"]]                   ──▶ InvalidPropertyError
 *     length 2^32 - 1           ──▶ PropertyLimitExceededError
 */
export function readPropertyInput(input: unknown, maxProperties: number): [unknown, unknown][] {
  if (input === null || typeof input !== "object") throw new InvalidPropertyError();
  const refuse = (): DirectedGraphError => new InvalidPropertyError();
  return guarded(() => {
    const pairs: [unknown, unknown][] = [];
    if (Array.isArray(input)) {
      const length: unknown = input.length;
      if (typeof length !== "number" || !Number.isSafeInteger(length) || length < 0) throw refuse();
      if (length > maxProperties) throw new PropertyLimitExceededError();
      for (let i = 0; i < length; i++) {
        const entry: unknown = input[i];
        if (!Array.isArray(entry)) throw refuse();
        if (entry.length !== 2) throw refuse();
        pairs.push([entry[0], entry[1]]);
      }
    } else {
      const keys = Object.keys(input);
      if (keys.length > maxProperties) throw new PropertyLimitExceededError();
      for (const key of keys) pairs.push([key, (input as Record<string, unknown>)[key]]);
    }
    return pairs;
  }, refuse);
}

/**
 * Reads at most `max` elements of an iterable, one at a time. One more than
 * `max` is refused with `tooMany()` the moment it is read; an iterable that
 * throws, or is not iterable, is refused with `refuse()`.
 */
export function readBounded(
  iterable: unknown,
  max: number,
  tooMany: Refusal,
  refuse: Refusal,
): unknown[] {
  if (iterable === null || iterable === undefined) throw refuse();
  return guarded(() => {
    const out: unknown[] = [];
    for (const item of iterable as Iterable<unknown>) {
      if (out.length === max) throw tooMany();
      out.push(item);
    }
    return out;
  }, refuse);
}

/**
 * Wraps a caller's step meter so that it can count, but not change what the
 * graph does: a meter that throws is ignored. A meter that is not a function
 * counts nothing.
 */
export function safeMeter(meter: unknown): (units: number) => void {
  if (typeof meter !== "function") return () => {};
  return (units: number): void => {
    try {
      (meter as (units: number) => void)(units);
    } catch {
      // A meter is for counting only; its failure must not change the result.
    }
  };
}
