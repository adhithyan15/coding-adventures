/**
 * spec-guard.ts — look over a whole spec before anything else reads it.
 *
 * The loader's rules are about particular fields. A few properties must hold
 * of EVERY value in the spec, including keys the loader ignores and the
 * insides of a `default`:
 *
 *   - the nesting is not too deep (CWE-674);
 *   - there are not too many values;
 *   - no string is too long (CWE-400).
 *
 * The walk keeps its own stack on the heap, so a spec nested 100 000 deep is
 * answered with a typed error rather than a stack overflow. A spec given as
 * an object may share or even contain itself: depth and the value count end
 * those too.
 *
 * @module spec-guard
 */

import { SpecLimitError } from "./errors.js";
import { utf8Length } from "./limits.js";
import type { Limits } from "./limits.js";

/** One value waiting to be looked at. */
interface Pending {
  value: unknown;
  /** How many objects and lists contain it, itself included if it is one. */
  depth: number;
}

function checkString(text: string, limits: Readonly<Limits>): void {
  if (utf8Length(text, limits.maxStringBytes) > limits.maxStringBytes) {
    throw new SpecLimitError(
      "SPEC_LIMIT_EXCEEDED",
      "maxStringBytes",
      `The spec has a string longer than ${limits.maxStringBytes} bytes`,
    );
  }
}

/**
 * Refuse a spec that breaks one of the rules above.
 *
 * @throws SpecLimitError
 */
export function checkSpecShape(raw: unknown, limits: Readonly<Limits>): void {
  const stack: Pending[] = [{ value: raw, depth: 1 }];
  // Text of maxSpecBytes cannot hold more values than that, so this only
  // bites on an object built by hand.
  let budget = limits.maxSpecBytes;

  while (stack.length > 0) {
    const { value, depth } = stack.pop()!;
    if (typeof value === "string") {
      checkString(value, limits);
      continue;
    }
    if (value === null || typeof value !== "object") continue;

    if (depth > limits.maxJsonDepth) {
      throw new SpecLimitError(
        "SPEC_TOO_DEEP",
        "maxJsonDepth",
        `The spec is nested more than ${limits.maxJsonDepth} deep`,
      );
    }
    const entries = Object.entries(value);
    budget -= entries.length;
    if (budget < 0) {
      throw new SpecLimitError(
        "SPEC_TOO_LARGE",
        "maxSpecBytes",
        `The spec holds more than ${limits.maxSpecBytes} values`,
      );
    }
    for (const [key, child] of entries) {
      checkString(key, limits);
      stack.push({ value: child, depth: depth + 1 });
    }
  }
}
