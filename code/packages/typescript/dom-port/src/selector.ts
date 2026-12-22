/**
 * # A bounded selector subset, with no regular expressions at match time
 *
 * The generated runtimes use a handful of selector shapes:
 * `[data-on-click], [data-on-activate]`, `input[type=range][data-on-commit]`,
 * `button`, `[data-venture-host-surface="html"]`. This module parses exactly
 * that family and refuses everything else, rather than guessing:
 *
 * ```text
 *   list      := complex ( "," complex )*
 *   complex   := compound ( WS+ compound )*        descendant combinator only
 *   compound  := ( name | "*" )? ( "#" ident | "." ident | "[" ident ( "=" value )? "]" )*
 *   value     := ident | "…" | '…'                 no escapes inside quotes
 *   name      := [a-zA-Z][a-zA-Z0-9-]*              compared in lower case
 *   ident     := [a-zA-Z_-][a-zA-Z0-9_:-]*
 * ```
 *
 * **Bounds.** The selector's length and its number of simple parts are
 * capped by the budget before parsing finishes. Matching one node against a
 * complex selector of `p` compounds walks at most `depth` ancestors per
 * compound, so a query costs O(nodes × depth × parts), all three bounded.
 * The parser is a hand-written scanner: there is no backtracking anywhere,
 * so the ReDoS class (CWE-1333) cannot arise.
 */

import { DomBudgetError, DomInputError } from "./errors.js";
import type { DomBudget } from "./budget.js";

/** One attribute test: presence, or exact value. */
export interface AttributeTest {
  readonly name: string;
  readonly value: string | null;
}

/** Everything one compound selector requires of a single element. */
export interface Compound {
  /** Lower-case element name, or `null` for any element. */
  readonly name: string | null;
  readonly ids: readonly string[];
  readonly classes: readonly string[];
  readonly attributes: readonly AttributeTest[];
}

/** Compounds from left to right, joined by descendant combinators. */
export type Complex = readonly Compound[];

/** A parsed selector list: an element matches if any complex matches. */
export type SelectorList = readonly Complex[];

/** What the matcher needs to know about an element. */
export interface Matchable {
  readonly name: string;
  attribute(name: string): string | null;
  /** The nearest element ancestor, or `null` at a root. */
  readonly parentElement: Matchable | null;
}

const isAlpha = (c: string) => (c >= "a" && c <= "z") || (c >= "A" && c <= "Z");
const isDigit = (c: string) => c >= "0" && c <= "9";
const isIdentStart = (c: string) => isAlpha(c) || c === "_" || c === "-";
const isIdentPart = (c: string) => isIdentStart(c) || isDigit(c) || c === ":";
const isSpace = (c: string) => c === " " || c === "\t" || c === "\n" || c === "\r" || c === "\f";

/** Parse `selector`, enforcing the budget. Throws on anything outside the grammar. */
export function parseSelector(selector: string, budget: DomBudget, operation: string): SelectorList {
  if (typeof selector !== "string") throw new DomInputError("selector", operation);
  if (selector.length > budget.maxSelectorLength) {
    throw new DomBudgetError("maxSelectorLength", budget.maxSelectorLength);
  }
  let at = 0;
  let parts = 0;
  const fail = (): never => {
    throw new DomInputError("selector", operation);
  };
  const countPart = () => {
    parts += 1;
    if (parts > budget.maxSelectorParts) {
      throw new DomBudgetError("maxSelectorParts", budget.maxSelectorParts);
    }
  };
  const skipSpace = () => {
    while (at < selector.length && isSpace(selector[at])) at++;
  };
  const ident = (): string => {
    const start = at;
    if (at >= selector.length || !isIdentStart(selector[at])) fail();
    while (at < selector.length && isIdentPart(selector[at])) at++;
    return selector.slice(start, at);
  };
  const quoted = (): string => {
    const quote = selector[at++];
    const start = at;
    while (at < selector.length && selector[at] !== quote) {
      if (selector[at] === "\\") fail();
      at++;
    }
    if (at >= selector.length) fail();
    return selector.slice(start, at++);
  };
  const compound = (): Compound | null => {
    let name: string | null = null;
    const ids: string[] = [];
    const classes: string[] = [];
    const attributes: AttributeTest[] = [];
    const start = at;
    if (at < selector.length && selector[at] === "*") {
      at++;
      countPart();
    } else if (at < selector.length && isAlpha(selector[at])) {
      const begin = at;
      while (at < selector.length && (isAlpha(selector[at]) || isDigit(selector[at]) || selector[at] === "-")) at++;
      name = selector.slice(begin, at).toLowerCase();
      countPart();
    }
    for (;;) {
      const c = selector[at];
      if (c === "#") {
        at++;
        ids.push(ident());
      } else if (c === ".") {
        at++;
        classes.push(ident());
      } else if (c === "[") {
        at++;
        skipSpace();
        const attr = ident().toLowerCase();
        skipSpace();
        let value: string | null = null;
        if (selector[at] === "=") {
          at++;
          skipSpace();
          value = selector[at] === '"' || selector[at] === "'" ? quoted() : ident();
          skipSpace();
        }
        if (selector[at] !== "]") fail();
        at++;
        attributes.push(Object.freeze({ name: attr, value }));
      } else break;
      countPart();
    }
    if (at === start) return null;
    return Object.freeze({
      name,
      ids: Object.freeze(ids),
      classes: Object.freeze(classes),
      attributes: Object.freeze(attributes),
    });
  };

  const list: Complex[] = [];
  skipSpace();
  for (;;) {
    const complex: Compound[] = [];
    for (;;) {
      const next = compound();
      if (next === null) fail();
      complex.push(next as Compound);
      const before = at;
      skipSpace();
      if (at >= selector.length || selector[at] === ",") break;
      if (at === before) fail(); // two compounds with no combinator between them
    }
    list.push(Object.freeze(complex));
    if (at >= selector.length) break;
    at++; // the comma
    skipSpace();
  }
  return Object.freeze(list);
}

function compoundMatches(compound: Compound, element: Matchable): boolean {
  if (compound.name !== null && compound.name !== element.name) return false;
  for (const id of compound.ids) if (element.attribute("id") !== id) return false;
  if (compound.classes.length > 0) {
    const classList = splitClasses(element.attribute("class") ?? "");
    for (const wanted of compound.classes) if (!classList.includes(wanted)) return false;
  }
  for (const test of compound.attributes) {
    const value = element.attribute(test.name);
    if (value === null) return false;
    if (test.value !== null && value !== test.value) return false;
  }
  return true;
}

function splitClasses(value: string): string[] {
  const out: string[] = [];
  let current = "";
  for (const c of value) {
    if (isSpace(c)) {
      if (current) out.push(current);
      current = "";
    } else current += c;
  }
  if (current) out.push(current);
  return out;
}

/**
 * Does `element` match any complex selector in `list`?
 *
 * Right to left: the last compound must match `element` itself; each earlier
 * compound must match some ancestor above the previous match. Taking the
 * *nearest* matching ancestor each time is correct when every combinator is
 * the descendant combinator, so there is no backtracking.
 */
export function matches(list: SelectorList, element: Matchable): boolean {
  for (const complex of list) {
    let index = complex.length - 1;
    if (!compoundMatches(complex[index], element)) continue;
    let cursor = element.parentElement;
    index -= 1;
    while (index >= 0 && cursor !== null) {
      if (compoundMatches(complex[index], cursor)) index -= 1;
      cursor = cursor.parentElement;
    }
    if (index < 0) return true;
  }
  return false;
}
