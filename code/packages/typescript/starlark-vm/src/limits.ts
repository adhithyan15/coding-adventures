/**
 * Limits on the size of values, and on walking them.
 *
 * ``str``, ``repr``, ``print``, ``%``, ``format``, ``join``, ordering and
 * ``==`` all walk a value. A program controls the shape of that value, so two
 * things need a bound:
 *
 * - **Depth** (CWE-674). Each level of nesting is a host stack frame. A list
 *   nested 20,000 deep would end in a host ``RangeError``.
 * - **Text length** (CWE-400). A list that holds the same list twice costs a
 *   few bytes, but its text has both copies. Twenty such levels make 16 MB,
 *   and each further level doubles it.
 *
 * Two more things need a bound:
 *
 * - **Growth** (CWE-770). ``"a" * 1000000000`` or ``s.replace("a", t)`` asks
 *   for gigabytes in one instruction. The size of the result is worked out
 *   *before* anything is allocated.
 * - **Work** (CWE-407). A walk must also pay for the places it visits, not
 *   only for what it prints: ``[[[""]]]`` doubled by reference prints little
 *   and visits a great deal. Every container costs at least one unit, and
 *   comparisons count their steps.
 *
 * Passing any bound raises {@link VMError}, never a host ``RangeError``.
 *
 * These limits are per value and per operation. They are not a total memory
 * or time budget for a program.
 *
 * @module
 */

import { VMError } from "@coding-adventures/virtual-machine";

/** The most lists and dicts that may be nested inside one another. */
export const MAX_VALUE_DEPTH = 1_000;

/**
 * The most UTF-16 code units of text that may be built from a container, a
 * ``join``, a ``format`` or a multi-argument ``print``. A string the program
 * already holds is passed through whatever its length.
 */
export const MAX_TEXT_LENGTH = 1_000_000;

/**
 * The most items a list may grow to. It matches {@link MAX_TEXT_LENGTH}, so
 * that splitting or listing the longest string still fits, and a list of this
 * size costs the host about 8 MB.
 */
export const MAX_LIST_LENGTH = 1_000_000;

/**
 * The most local variable slots a function may use. Slots are filled up to the
 * highest one written and copied on every call, so this is well under
 * {@link MAX_LIST_LENGTH}.
 */
export const MAX_LOCAL_SLOTS = 65_536;

/**
 * The most steps one ``==``, ``in``, ``sorted``, ``min`` and so on may spend
 * comparing. A step is one pair of values, or 100 characters of a string.
 * Comparing two of the longest lists takes about a tenth of this.
 */
export const MAX_COMPARE_STEPS = 10_000_000;

/** Raise if a string of ``length`` code units may not be built. */
export function checkTextLength(length: number): void {
  if (length > MAX_TEXT_LENGTH) {
    throw new VMError(`text is longer than ${MAX_TEXT_LENGTH} characters`);
  }
}

/** Raise if a list of ``length`` items may not be built. */
export function checkListLength(length: number): void {
  if (length > MAX_LIST_LENGTH) {
    throw new VMError(`list is longer than ${MAX_LIST_LENGTH} items`);
  }
}

/**
 * ``result``, refused if it is over the limit *and* longer than ``source``.
 * For case changes, which grow a string at most threefold (``"ß"`` becomes
 * ``"SS"``), so checking afterwards is safe.
 */
export function checkGrown(result: string, source: string): string {
  if (result.length > source.length) checkTextLength(result.length);
  return result;
}

/** The steps spent by one comparing operation. */
export class CompareBudget {
  private used = 0;

  /** Count one comparison of ``a`` with ``b``. */
  step(a: unknown, b: unknown): void {
    this.used +=
      typeof a === "string" && typeof b === "string"
        ? 1 + Math.floor(Math.min(a.length, b.length) / 100)
        : 1;
    this.check();
  }

  /** Count ``count`` further steps, such as reading a dict's keys. */
  spend(count: number): void {
    this.used += count;
    this.check();
  }

  private check(): void {
    if (this.used > MAX_COMPARE_STEPS) {
      throw new VMError(
        `comparison takes more than ${MAX_COMPARE_STEPS} steps`,
      );
    }
  }
}

/** Raise if ``depth`` containers are already open. */
export function checkDepth(depth: number): void {
  if (depth >= MAX_VALUE_DEPTH) {
    throw new VMError(`value is nested more than ${MAX_VALUE_DEPTH} deep`);
  }
}

/** A running total of built text. */
export class TextBudget {
  private used = 0;

  /** Count ``length`` more code units, and raise once over the limit. */
  charge(length: number): void {
    this.used += length;
    if (this.used > MAX_TEXT_LENGTH) {
      throw new VMError(`text is longer than ${MAX_TEXT_LENGTH} characters`);
    }
  }
}

/**
 * The state of one walk over a value: the containers currently open (to find
 * cycles and measure depth) and the text built so far. The text is counted as
 * it is produced, so a walk that would be exponential stops early.
 */
export class Walk extends TextBudget {
  private readonly open = new Set<unknown>();

  /** Is ``value`` one of the containers we are inside? */
  isOpen(value: unknown): boolean {
    return this.open.has(value);
  }

  /** Are we inside any container? */
  get nested(): boolean {
    return this.open.size > 0;
  }

  /** Run ``body`` with ``value`` open. */
  inside(value: unknown, body: () => string): string {
    checkDepth(this.open.size);
    this.open.add(value);
    const text = body();
    this.open.delete(value);
    return text;
  }

  /** Count ``text`` if it is part of a container, and return it. */
  leaf(text: string): string {
    if (this.nested) this.charge(text.length);
    return text;
  }
}

/**
 * ``parts.join(separator)``, refused if the result would be too long.
 *
 * All the parts are rendered with one {@link Walk}: a fresh one per part would
 * let a million references to a costly value each spend the whole limit.
 */
export function joinText<T>(
  parts: readonly T[],
  separator: string,
  render: (part: T, walk: Walk) => string,
): string {
  const budget = new TextBudget();
  const walk = new Walk();
  const texts = parts.map((part, i) => {
    const text = render(part, walk);
    budget.charge(text.length + (i > 0 ? separator.length : 0));
    return text;
  });
  return texts.join(separator);
}
