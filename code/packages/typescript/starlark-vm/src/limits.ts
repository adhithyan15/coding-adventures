/**
 * Limits on walking values.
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
 * Passing either bound raises {@link VMError}.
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

/** ``parts.join(separator)``, refused if the result would be too long. */
export function joinText<T>(
  parts: readonly T[],
  separator: string,
  render: (part: T) => string,
): string {
  const budget = new TextBudget();
  const texts = parts.map((part, i) => {
    const text = render(part);
    budget.charge(text.length + (i > 0 ? separator.length : 0));
    return text;
  });
  return texts.join(separator);
}
