/**
 * # Matching a selector
 *
 * Matching right to left and backing up on failure can cost an exponential
 * amount on a deep tree (CWE-407). dom-env instead reads the ancestors **top
 * down** and keeps, for each compound of each selector, two facts about the
 * path so far:
 *
 * ```text
 *   "a > b c"           html ── a ── b ── x ── c
 *   self:  the selector up to this compound matches this element
 *   above: … matches this element or one of its ancestors
 *
 *   b needs `a` in its parent's *self*   (the `>`)
 *   c needs `b` in its parent's *above*  (the space)
 * ```
 *
 * So one element costs one pass over the compounds, whatever the tree's shape,
 * and nothing is ever tried twice. No function here recurses.
 *
 * ## What it costs
 *
 * Each node walked past, each compound, each test and each character of an
 * attribute name or `class` scanned is a step. One query may take `maxSelectorSteps`, and the steps are also work for the
 * meter and the task (CWE-400).
 */
import { attributeOf, isElement, isHTML, tagOf } from "./element.js";
import type { Element } from "./element.js";
import { DomBudgetError } from "./errors.js";
import { makeLive } from "./lists.js";
import { asciiLower, isAsciiSpace } from "./names.js";
import { following, NodeList, parentOf } from "./node.js";
import type { Node } from "./node.js";
import type { Realm } from "./realm.js";
import { parseSelector } from "./selector-parse.js";
import type { Compound, Simple } from "./selector-parse.js";

/**
 * HTML, "Case-sensitivity of selectors": the attributes whose **values** an HTML element matches
 * without regard to ASCII case. A `Set`, so no name finds a prototype member.
 */
const CASELESS: ReadonlySet<string> = new Set(
  (
    "accept accept-charset align alink axis bgcolor charset checked clear codetype color compact declare " +
    "defer dir direction disabled enctype face frame hreflang http-equiv lang language link media method " +
    "multiple nohref noresize noshade nowrap readonly rel rev rules scope scrolling selected shape target " +
    "text type valign valuetype vlink"
  ).split(" "),
);

/** Hand work to the meter in pieces of this size. */
const CHUNK = 1024;

/** One query's parsed selector and its count of steps. */
class Search {
  readonly compounds: readonly Compound[];
  readonly #realm: Realm;
  #steps = 0;
  #unreported = 0;
  /** `states[d]` holds the facts for the element at depth `d` of the path. */
  readonly #states: Uint8Array[] = [];

  constructor(realm: Realm, selector: string, operation: string) {
    const text = `${selector}`; // the caller's code runs before anything is read
    this.compounds = parseSelector(text, realm.budget, operation);
    this.#realm = realm;
    this.#spend(text.length);
  }

  #spend(steps: number): void {
    const { maxSelectorSteps } = this.#realm.budget;
    this.#steps += steps;
    if (this.#steps > maxSelectorSteps) throw new DomBudgetError("maxSelectorSteps", maxSelectorSteps);
    this.#unreported += steps;
    if (this.#unreported >= CHUNK) this.report();
  }

  /** A node that no selector can match still had to be walked past. */
  pass(): void {
    this.#spend(1);
  }

  report(): void {
    const steps = this.#unreported;
    this.#unreported = 0;
    this.#realm.work(steps);
  }

  #hasWord(value: string, word: string): boolean {
    this.#spend(value.length);
    let start = 0;
    for (let i = 0; i <= value.length; i++) {
      if (i < value.length && !isAsciiSpace(value.charCodeAt(i))) continue;
      if (i - start === word.length && value.startsWith(word, start)) return true;
      start = i + 1;
    }
    return false;
  }

  #passes(element: Element, test: Simple): boolean {
    this.#spend(1);
    switch (test.kind) {
      case "any":
        return true;
      case "type":
        return tagOf(element) === (isHTML(element) ? test.lower : test.name);
      case "id":
        return attributeOf(element, "id") === test.name;
      case "class": {
        const value = attributeOf(element, "class");
        return value !== null && this.#hasWord(value, test.name);
      }
      case "attribute": {
        // The store folds the name's case for HTML elements itself, which
        // reads all of it, once for every element asked.
        this.#spend(test.name.length);
        let value = attributeOf(element, test.name);
        if (value === null) return false;
        if (test.value === null) return true;
        let wanted = test.value;
        if (isHTML(element) && CASELESS.has(asciiLower(test.name))) {
          this.#spend(value.length + wanted.length);
          value = asciiLower(value);
          wanted = asciiLower(wanted);
        }
        // An empty word, or one with a space in it, is no attribute's word.
        return test.word ? wanted !== "" && this.#hasWord(value, wanted) : value === wanted;
      }
      default: {
        // `:not` holds a simple selector other than `:not`: one level only.
        return !this.#passes(element, test.inner);
      }
    }
  }

  #compoundPasses(element: Element, tests: readonly Simple[]): boolean {
    for (const test of tests) if (!this.#passes(element, test)) return false;
    return true;
  }

  /**
   * Fill in the facts for `element` at `depth` from its parent's at
   * `depth - 1`, and say whether it matches the list.
   */
  visit(element: Element, depth: number): boolean {
    const { compounds } = this;
    const above = depth === 0 ? null : this.#states[depth - 1];
    const state = (this.#states[depth] ??= new Uint8Array(compounds.length));
    this.#spend(compounds.length);
    let matched = false;
    for (let i = 0; i < compounds.length; i++) {
      const { tests, first, child, last } = compounds[i];
      const joined = first || (above !== null && (above[i - 1] & (child ? 1 : 2)) !== 0);
      const here = joined && this.#compoundPasses(element, tests);
      state[i] = (here ? 3 : 0) | (above === null ? 0 : above[i] & 2);
      if (here && last) matched = true;
    }
    return matched;
  }
}

/** The element and its element ancestors, outermost first. */
function pathTo(node: Node): Element[] {
  const path: Element[] = [];
  for (let at: Node | null = node; at !== null && isElement(at); at = parentOf(at)) path.push(at);
  return path.reverse();
}

/** `element.matches(selector)`. */
export function matches(realm: Realm, element: Element, selector: string): boolean {
  const search = new Search(realm, selector, "matches");
  let found = false;
  pathTo(element).forEach((each, depth) => {
    found = search.visit(each, depth);
  });
  search.report();
  return found;
}

/** `element.closest(selector)`: itself or the nearest ancestor that matches. */
export function closest(realm: Realm, element: Element, selector: string): Element | null {
  const search = new Search(realm, selector, "closest");
  let found: Element | null = null;
  pathTo(element).forEach((each, depth) => {
    if (search.visit(each, depth)) found = each;
  });
  search.report();
  return found;
}

/**
 * The matching **descendants** of `root`, in document order. The selector is
 * read against the whole tree: `"div p"` may find its `div` above `root`.
 */
function query(search: Search, root: Node, first: boolean): Element[] {
  const path = isElement(root) ? pathTo(root) : [];
  path.forEach((each, depth) => void search.visit(each, depth));
  const found: Element[] = [];
  for (let node = following(root, root); node !== null; node = following(node, root)) {
    if (!isElement(node)) {
      search.pass();
      continue;
    }
    while (path.length > 0 && path[path.length - 1] !== parentOf(node)) path.pop();
    const matched = search.visit(node, path.length);
    path.push(node);
    if (!matched) continue;
    found.push(node);
    if (first) break;
  }
  search.report();
  return found;
}

export function querySelector(realm: Realm, root: Node, selector: string): Element | null {
  return query(new Search(realm, selector, "querySelector"), root, true)[0] ?? null;
}

/** A list taken now; it does not change with the tree. */
export function querySelectorAll(realm: Realm, root: Node, selector: string): NodeList {
  const found = query(new Search(realm, selector, "querySelectorAll"), root, false);
  return makeLive(new NodeList(), { length: () => found.length, item: (index) => found[index] });
}

for (const helper of [pathTo, matches, closest, query, querySelector, querySelectorAll]) Object.freeze(helper);
Object.freeze(Search.prototype);
Object.freeze(Search);
