/**
 * # Budgets: every dimension of the tree is bounded
 *
 * BR04 §3 rule 3: every operation over untrusted input has a stated limit.
 * A port is built with one frozen {@link DomBudget}, and every operation
 * checks the limits it could cross *before* it changes anything, so a
 * refused operation leaves the tree exactly as it was.
 *
 * | limit | default | what it stops | CWE |
 * |---|---|---|---|
 * | `maxDepth` | 512 | a chain of nested elements | 674 |
 * | `maxNodes` | 100,000 | too many live nodes | 400, 770 |
 * | `maxAttributesPerElement` | 256 | attribute flooding | 770 |
 * | `maxNameBytes` | 256 | huge element, attribute and event names | 770 |
 * | `maxValueBytes` | 1 MiB | huge attribute and form values | 770 |
 * | `maxTextBytes` | 4 MiB | huge text nodes | 770 |
 * | `maxTextOutputBytes` | 16 MiB | one `tree.text` or `control.outline` result, however many nodes share a stored string | 400, 770 |
 * | `maxListenersPerTarget` | 64 | listener leaks | 770, 1050 |
 * | `maxCallbacksPerOperation` | 10,000 | re-entry that fans out | 400, 834 |
 * | `maxComponents` | 1,024 | endless custom element definitions | 770 |
 * | `maxDispatchDepth` | 16 | listeners and lifecycle callbacks that re-enter, forever | 674, 835 |
 * | `maxSelectorLength` | 1,024 | huge selectors | 400 |
 * | `maxSelectorParts` | 32 | selectors whose matching cost multiplies | 400, 407 |
 * | `maxSelectorSteps` | 10,000,000 | one query doing too much matching work (a compound test is 1; a class scan is 1, plus 1 per 64 characters) | 400, 407 |
 *
 * 512 is the depth Blink allows and `html-tree-builder` enforces (BR03 §3).
 *
 * **Attenuation.** A budget can be handed on only made smaller:
 * {@link attenuateBudget} refuses any field larger than the original (VER00
 * §8.6.4, CLAUDE.md rule 18: a delegate can never widen its authority).
 */

import { DomInputError } from "./errors.js";

export interface DomBudget {
  readonly maxDepth: number;
  readonly maxNodes: number;
  readonly maxAttributesPerElement: number;
  readonly maxNameBytes: number;
  readonly maxValueBytes: number;
  readonly maxTextBytes: number;
  readonly maxTextOutputBytes: number;
  readonly maxListenersPerTarget: number;
  readonly maxDispatchDepth: number;
  readonly maxSelectorLength: number;
  readonly maxSelectorParts: number;
  readonly maxSelectorSteps: number;
  readonly maxComponents: number;
  readonly maxCallbacksPerOperation: number;
}

/** The defaults in the table above. Frozen. */
export const DEFAULT_DOM_BUDGET: DomBudget = Object.freeze({
  maxDepth: 512,
  maxNodes: 100_000,
  maxAttributesPerElement: 256,
  maxNameBytes: 256,
  maxValueBytes: 1024 * 1024,
  maxTextBytes: 4 * 1024 * 1024,
  maxTextOutputBytes: 16 * 1024 * 1024,
  maxListenersPerTarget: 64,
  maxDispatchDepth: 16,
  maxSelectorLength: 1024,
  maxSelectorParts: 32,
  maxSelectorSteps: 10_000_000,
  maxComponents: 1024,
  maxCallbacksPerOperation: 10_000,
});

const KEYS = Object.freeze(Object.keys(DEFAULT_DOM_BUDGET) as (keyof DomBudget)[]);

/**
 * A frozen budget: the defaults, with any of them lowered or raised by
 * `overrides`. Every value must be a positive safe integer. Unknown keys are
 * refused, so a misspelt limit cannot be silently ignored.
 */
export function createDomBudget(overrides: Partial<DomBudget> = {}): DomBudget {
  return freezeChecked(DEFAULT_DOM_BUDGET, overrides, false);
}

/**
 * A copy of `budget` with some limits lowered. Raising any limit is refused
 * with `DomInputError("budget-widened")`.
 */
export function attenuateBudget(budget: DomBudget, lower: Partial<DomBudget>): DomBudget {
  return freezeChecked(checkDomBudget(budget), lower, true);
}

/**
 * A frozen, private copy of a budget someone else built (CWE-1284).
 *
 * The type says `DomBudget`, but at run time a caller can pass anything, and
 * a limit that is missing or `NaN` makes `count > limit` false for ever: the
 * limit is silently off. So every limit must be an own property and a
 * positive safe integer, and there may be no others. Each is read once, and
 * the caller's object is never consulted again.
 */
export function checkDomBudget(budget: unknown): DomBudget {
  if (typeof budget !== "object" || budget === null) throw new DomInputError("budget-value", "budget");
  for (const key of Object.keys(budget)) {
    if (!(KEYS as readonly string[]).includes(key)) throw new DomInputError("budget-key", "budget");
  }
  const own: Record<string, unknown> = Object.create(null);
  for (const key of KEYS) {
    if (!Object.hasOwn(budget, key)) throw new DomInputError("budget-key", "budget");
    own[key] = (budget as unknown as Record<string, unknown>)[key];
  }
  return freezeChecked(DEFAULT_DOM_BUDGET, own as Partial<DomBudget>, false);
}

function freezeChecked(base: DomBudget, changes: Partial<DomBudget>, lowerOnly: boolean): DomBudget {
  if (typeof changes !== "object" || changes === null || Array.isArray(changes)) {
    throw new DomInputError("budget-value", "budget");
  }
  const result: Record<string, number> = Object.create(null);
  for (const key of KEYS) result[key] = base[key];
  for (const key of Object.keys(changes)) {
    if (!(KEYS as readonly string[]).includes(key)) {
      throw new DomInputError("budget-key", "budget");
    }
    const value = (changes as Record<string, unknown>)[key];
    if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 1) {
      throw new DomInputError("budget-value", "budget");
    }
    if (lowerOnly && value > result[key]) {
      throw new DomInputError("budget-widened", "budget");
    }
    result[key] = value;
  }
  return Object.freeze(result) as unknown as DomBudget;
}

/**
 * The UTF-8 length of `text`, counted without allocating a copy.
 *
 * | code units | bytes |
 * |---|---|
 * | U+0000–U+007F | 1 |
 * | U+0080–U+07FF | 2 |
 * | other BMP, and a lone surrogate (encoded as U+FFFD) | 3 |
 * | a surrogate pair (U+10000 and up) | 4 |
 *
 * It stops counting once `limit` is passed: the caller only needs to know
 * "over or not", so a 100 MB hostile string costs at most `limit` steps.
 */
export function utf8LengthUpTo(text: string, limit: number): number {
  if (typeof text !== "string") throw new DomInputError("not-a-string", "utf8LengthUpTo");
  if (typeof limit !== "number" || !(limit >= 0)) throw new DomInputError("limit", "utf8LengthUpTo");
  let bytes = 0;
  for (let i = 0; i < text.length && bytes <= limit; i++) {
    const unit = text.charCodeAt(i);
    if (unit < 0x80) bytes += 1;
    else if (unit < 0x800) bytes += 2;
    else if (unit >= 0xd800 && unit <= 0xdbff && i + 1 < text.length) {
      const next = text.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) {
        bytes += 4;
        i++;
      } else bytes += 3;
    } else bytes += 3;
  }
  return bytes;
}

// Exported functions are frozen by their owner (CWE-471).
for (const exported of [createDomBudget, attenuateBudget, checkDomBudget, utf8LengthUpTo]) {
  Object.freeze(exported.prototype); // shared by every holder of the function
  Object.freeze(exported);
}
