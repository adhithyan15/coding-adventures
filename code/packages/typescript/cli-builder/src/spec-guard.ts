/**
 * spec-guard.ts — look over a whole spec before anything else reads it.
 *
 * The loader's rules are about particular fields. A few properties must hold
 * of EVERY value in the spec, including keys the loader ignores and the
 * insides of a `default`:
 *
 *   - the nesting is not too deep (CWE-674);
 *   - there are not too many values;
 *   - no string is too long (CWE-400);
 *   - no string or key holds a control, text-direction or zero-width
 *     character (CWE-150). Spec strings are printed in help, in version output
 *     and in error messages. The one exception is TAB, LF and CR inside a
 *     `default`, which real specs use for separators; help writes them out as
 *     \t \n \r.
 *
 * The walk keeps its own stack on the heap, so a spec nested 100 000 deep is
 * answered with a typed error rather than a stack overflow. A spec given as
 * an object may share or even contain itself: depth and the value count end
 * those too.
 *
 * @module spec-guard
 */

import { SpecLimitError, SpecUnsafeTextError } from "./errors.js";
import { utf8Length } from "./limits.js";
import type { Limits } from "./limits.js";
import { findUnsafe } from "./text-safety.js";

/** One value waiting to be looked at. */
interface Pending {
  value: unknown;
  /** How many objects and lists contain it, itself included if it is one. */
  depth: number;
  /** Where it is, for messages: keys already checked, joined by dots. */
  path: string;
  /** True for a `default` and everything inside it. */
  inDefault: boolean;
}

/** A path is for a person to read, so only its end is kept when it is long. */
const MAX_PATH_SHOWN = 80;

function checkString(
  text: string,
  limits: Readonly<Limits>,
  path: string,
  inDefault: boolean,
): void {
  if (utf8Length(text, limits.maxStringBytes) > limits.maxStringBytes) {
    throw new SpecLimitError(
      "SPEC_LIMIT_EXCEEDED",
      "maxStringBytes",
      `The spec has a string longer than ${limits.maxStringBytes} bytes`,
    );
  }
  const unsafe = findUnsafe(inDefault ? text.replace(/[\t\n\r]/g, "") : text);
  if (unsafe !== undefined) {
    throw new SpecUnsafeTextError(
      `The spec string at ${path.slice(-MAX_PATH_SHOWN) || "the top level"} holds ` +
        `the control or text-direction character ${unsafe}`,
    );
  }
}

/**
 * Refuse a spec that breaks one of the rules above.
 *
 * @throws SpecLimitError
 */
export function checkSpecShape(raw: unknown, limits: Readonly<Limits>): void {
  const stack: Pending[] = [{ value: raw, depth: 1, path: "", inDefault: false }];
  // Text of maxSpecBytes cannot hold more values than that, so this only
  // bites on an object built by hand.
  let budget = limits.maxSpecBytes;

  while (stack.length > 0) {
    const { value, depth, path, inDefault } = stack.pop()!;
    if (typeof value === "string") {
      checkString(value, limits, path, inDefault);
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
      // The key is checked before it becomes part of any path.
      checkString(key, limits, `a key of ${path || "the spec"}`, false);
      stack.push({
        value: child,
        depth: depth + 1,
        path: path ? `${path}.${key}` : key,
        inDefault: inDefault || key === "default",
      });
    }
  }
}
