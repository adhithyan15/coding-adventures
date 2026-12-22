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
 * **Bounds (CWE-407, CWE-400).** The selector's length and its number of
 * simple parts are capped by the budget before parsing finishes. A query over
 * `n` elements with `p` simple parts in total costs O(n × p):
 *
 * - the tree is walked once, top down, and each element is handed what its
 *   ancestors already matched ({@link createPathMatcher}), so no element ever
 *   walks back up its ancestors;
 * - a class attribute is split once per element, not once per visit;
 * - every compound test is charged to the budget's `maxSelectorSteps`.
 *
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
  /**
   * Is `name` one of the element's classes? Optional: a caller that caches
   * the split class list supplies it. Without it the `class` attribute is
   * split on every test.
   */
  hasClass?(name: string): boolean;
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

/** Called once per compound test; throws to stop a query that costs too much. */
export type Charge = () => void;

const free: Charge = () => {};

function compoundMatches(compound: Compound, element: Matchable, charge: Charge): boolean {
  charge();
  if (compound.name !== null && compound.name !== element.name) return false;
  for (const id of compound.ids) if (element.attribute("id") !== id) return false;
  if (compound.classes.length > 0) {
    if (element.hasClass !== undefined) {
      for (const wanted of compound.classes) if (!element.hasClass(wanted)) return false;
    } else {
      const classes = splitClasses(element.attribute("class") ?? "");
      for (const wanted of compound.classes) if (!classes.has(wanted)) return false;
    }
  }
  for (const test of compound.attributes) {
    const value = element.attribute(test.name);
    if (value === null) return false;
    if (test.value !== null && value !== test.value) return false;
  }
  return true;
}

/** The class names in a `class` attribute: split on ASCII whitespace. */
export function splitClasses(value: string): ReadonlySet<string> {
  const out = new Set<string>();
  let start = 0;
  for (let i = 0; i <= value.length; i++) {
    if (i === value.length || isSpace(value[i])) {
      if (i > start) out.add(value.slice(start, i));
      start = i + 1;
    }
  }
  return out;
}

/**
 * Does `element` match any complex selector in `list`?
 *
 * Right to left: the last compound must match `element` itself; each earlier
 * compound must match some ancestor above the previous match. Taking the
 * *nearest* matching ancestor each time is correct when every combinator is
 * the descendant combinator, so there is no backtracking.
 *
 * This walks the ancestors of one element. To match many elements of a tree,
 * use {@link createPathMatcher}, which does not walk them again for each one.
 */
export function matches(list: SelectorList, element: Matchable, charge: Charge = free): boolean {
  for (const complex of list) {
    let index = complex.length - 1;
    if (!compoundMatches(complex[index], element, charge)) continue;
    let cursor = element.parentElement;
    index -= 1;
    while (index >= 0 && cursor !== null) {
      if (compoundMatches(complex[index], cursor, charge)) index -= 1;
      cursor = cursor.parentElement;
    }
    if (index < 0) return true;
  }
  return false;
}

/**
 * What an element's ancestors have matched: for each complex selector, how
 * many of its leading compounds (never the last) appear, in order, on the
 * path from the top of the tree.
 */
export type PathState = readonly number[];

export interface PathMatcher {
  /** The state above a root: nothing matched yet. */
  readonly start: PathState;
  /** Does `element`, whose ancestors produced `above`, match the list? */
  matches(above: PathState, element: Matchable): boolean;
  /** The state seen by the children of `element`. */
  advance(above: PathState, element: Matchable): PathState;
}

/**
 * The same matching, read top down. With only descendant combinators, a
 * complex selector `c0 c1 … ck` matches `e` when `e` matches `ck` and
 * `c0 … ck-1` appear in order among its ancestors. "Appear in order" is a
 * subsequence test, and the greedy rule (take the first ancestor that fits
 * the next compound) decides it with one number per complex:
 *
 * ```text
 *   selector: main section button          state
 *   <body>                                 0   (waiting for `main`)
 *     <main>          matches `main`       1   (waiting for `section`)
 *       <div>                              1
 *         <section>   matches `section`    2   (only `button` is left)
 *           <button>  2 == 2 and matches `button`: a match
 * ```
 *
 * Each element costs at most two compound tests per complex, whatever its
 * depth. `advance` returns `above` itself when nothing changed, so a walk
 * allocates only where a selector makes progress.
 */
export function createPathMatcher(list: SelectorList, charge: Charge): PathMatcher {
  return Object.freeze({
    start: Object.freeze(list.map(() => 0)),
    matches(above: PathState, element: Matchable): boolean {
      return list.some((complex, i) => {
        const last = complex.length - 1;
        return above[i] === last && compoundMatches(complex[last], element, charge);
      });
    },
    advance(above: PathState, element: Matchable): PathState {
      let next: number[] | null = null;
      for (let i = 0; i < list.length; i++) {
        const complex = list[i];
        if (above[i] < complex.length - 1 && compoundMatches(complex[above[i]], element, charge)) {
          next ??= [...above];
          next[i] += 1;
        }
      }
      return next ?? above;
    },
  });
}
