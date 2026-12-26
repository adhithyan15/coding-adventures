/**
 * # Attributes and class names
 *
 * An element's attributes are a small ordered dictionary whose keys are
 * chosen by the page, which is to say by an attacker. A plain object would
 * let a key such as `__proto__` reach `Object.prototype` (CWE-1321), so the
 * store is a `Map`: every name, however odd, is only a name.
 *
 * A value is data. `href="javascript:…"`, `onclick="…"` and `src="http://…"`
 * are stored as strings; nothing here evaluates or fetches them (CWE-79,
 * CWE-94, CWE-918).
 */
import { DomBudgetError, DomError } from "./errors.js";
import type { DomEnvBudget } from "./budget.js";
import { LiveList, makeLive } from "./lists.js";
import { asciiLower, attributeName, isAsciiSpace, utf8LengthUpTo, withinBytes, words } from "./names.js";
import { CONSTRUCT } from "./node.js";

/** One attribute, as `getAttributeNode` and `attributes[i]` show it. */
export class Attr {
  readonly #name: string;
  #value: string;

  constructor(key: typeof CONSTRUCT, name: string, value: string) {
    if (key !== CONSTRUCT) throw new TypeError("Illegal constructor");
    this.#name = name;
    this.#value = value;
  }

  get name(): string {
    return this.#name;
  }

  get value(): string {
    return this.#value;
  }

  /** The store's own writer; needs the construction key. */
  static write(key: typeof CONSTRUCT, attr: Attr, value: string): void {
    if (key !== CONSTRUCT) throw new TypeError("Illegal invocation");
    attr.#value = value;
  }
}

/** The live, ordered view of an element's attributes. */
export class NamedNodeMap extends LiveList<Attr> {}

/**
 * The attributes of one element. In HTML, names are matched ASCII
 * case-insensitively, by storing them in lower case; SVG keeps case
 * (`viewBox`).
 */
export class AttributeStore {
  readonly #byName = new Map<string, Attr>();
  readonly #budget: DomEnvBudget;
  readonly #foldsCase: boolean;
  readonly #charge: (delta: number) => void;
  readonly #changed: (name: string) => void;
  #array: Attr[] | null = null;
  #map: NamedNodeMap | null = null;

  /**
   * `charge` counts bytes against the tree, and throws if it is full.
   * `changed` hears the name of each attribute set or removed.
   */
  constructor(
    budget: DomEnvBudget,
    foldsCase: boolean,
    charge: (delta: number) => void,
    changed: (name: string) => void,
  ) {
    this.#budget = budget;
    this.#foldsCase = foldsCase;
    this.#charge = charge;
    this.#changed = changed;
  }

  /** The stored size of a name or value that is already within its limit. */
  #size(text: string): number {
    return utf8LengthUpTo(text, this.#budget.maxValueBytes + this.#budget.maxNameBytes);
  }

  /**
   * The key a lookup uses. A name too long to have been stored is not copied
   * or folded: it cannot be found (CWE-400).
   */
  #key(name: string): string {
    const text = `${name}`;
    if (text.length > this.#budget.maxNameBytes) return "";
    return this.#foldsCase ? asciiLower(text) : text;
  }

  find(name: string): Attr | null {
    return this.#byName.get(this.#key(name)) ?? null;
  }

  set(name: string, value: unknown): void {
    // Coercion may run the caller's code, so it happens before any check.
    const text = `${name}`;
    const data = `${value}`;
    const checked = attributeName(text, this.#budget);
    const key = this.#foldsCase ? asciiLower(checked) : checked;
    withinBytes(data, this.#budget, "maxValueBytes");
    const existing = this.#byName.get(key);
    if (existing !== undefined) {
      this.#charge(this.#size(data) - this.#size(existing.value));
      Attr.write(CONSTRUCT, existing, data);
      this.#changed(key);
      return;
    }
    const { maxAttributesPerElement } = this.#budget;
    if (this.#byName.size >= maxAttributesPerElement) {
      throw new DomBudgetError("maxAttributesPerElement", maxAttributesPerElement);
    }
    this.#charge(this.#size(key) + this.#size(data));
    this.#byName.set(key, new Attr(CONSTRUCT, key, data));
    this.#array = null;
    this.#changed(key);
  }

  remove(name: string): void {
    const found = this.find(name);
    if (found === null) return;
    this.#byName.delete(found.name);
    this.#charge(-this.#size(found.name) - this.#size(found.value));
    this.#array = null;
    this.#changed(found.name);
  }

  get map(): NamedNodeMap {
    this.#map ??= makeLive(new NamedNodeMap(), {
      length: () => this.#byName.size,
      item: (index: number) => (this.#array ??= [...this.#byName.values()])[index],
    });
    return this.#map;
  }
}

/** A class token: not empty, and no whitespace inside (DOM standard). */
function token(value: unknown): string {
  const text = `${value}`;
  if (text === "") throw new DomError("SyntaxError", "classList");
  for (let i = 0; i < text.length; i++) {
    if (isAsciiSpace(text.charCodeAt(i))) throw new DomError("InvalidCharacterError", "classList");
  }
  return text;
}

/** How a token list reads and writes its attribute. */
export interface TokenHost {
  read(): string | null;
  write(value: string): void;
  /** Told how many characters each split scanned. */
  worked(characters: number): void;
}

/** The largest `class` value, in UTF-8 bytes, whose split is remembered. */
const MAX_CACHED_CLASS_BYTES = 4 * 1024;

const hosts = new WeakMap<object, { host: TokenHost; tokens: () => string[] }>();

/**
 * `classList`: the `class` attribute seen as a set of words. The attribute is
 * the only store, so `className`, `setAttribute` and `classList` cannot
 * disagree. The split of a short value is remembered until the attribute is
 * set or removed, so reading it item by item stays linear (CWE-407). A value
 * over 4 KiB is split again on each call and never kept: no budget would
 * count the copy (CWE-770). Iteration and `forEach` hold one split for their
 * own duration, so they stay linear at any size.
 */
export class DOMTokenList extends LiveList<string> {
  override *[Symbol.iterator](): IterableIterator<string> {
    const { host, tokens } = hosts.get(this)!;
    let text: string | null = null;
    let list: string[] = [];
    // Live: a change to the attribute during the loop is seen. The same
    // string is not split again.
    const current = (): string[] => {
      const now = host.read() ?? "";
      if (now !== text) {
        text = now;
        list = tokens();
      }
      return list;
    };
    for (let i = 0; i < current().length; i++) yield list[i];
  }

  override forEach(callback: (value: string, index: number, list: this) => void, thisArg?: unknown): void {
    let index = 0;
    for (const value of this) Reflect.apply(callback, thisArg, [value, index++, this]);
  }

  contains(value: string): boolean {
    return hosts.get(this)!.tokens().includes(`${value}`);
  }

  add(...values: string[]): void {
    const state = hosts.get(this)!;
    const set = new Set(state.tokens());
    for (const value of values.map(token)) set.add(value);
    update(state.host, set);
  }

  remove(...values: string[]): void {
    const state = hosts.get(this)!;
    const set = new Set(state.tokens());
    for (const value of values.map(token)) set.delete(value);
    update(state.host, set);
  }

  /** Returns whether the token is present afterwards. */
  toggle(value: string, force?: boolean): boolean {
    const name = token(value);
    const present = this.contains(name);
    const wanted = force === undefined ? !present : Boolean(force);
    if (wanted !== present) {
      if (wanted) this.add(name);
      else this.remove(name);
    }
    return wanted;
  }

  replace(oldValue: string, newValue: string): boolean {
    const from = token(oldValue);
    const to = token(newValue);
    const state = hosts.get(this)!;
    const list = state.tokens();
    if (!list.includes(from)) return false;
    update(state.host, new Set(list.map((item) => (item === from ? to : item))));
    return true;
  }

  get value(): string {
    return hosts.get(this)!.host.read() ?? "";
  }

  set value(text: string) {
    hosts.get(this)!.host.write(text);
  }

  toString(): string {
    return this.value;
  }
}

/** Write the set back; do not create a `class` attribute just to empty it. */
function update(host: TokenHost, tokens: Set<string>): void {
  if (tokens.size === 0 && host.read() === null) return;
  host.write([...tokens].join(" "));
}

/** A live token list, and the way to drop what it remembers. */
export function createTokenList(host: TokenHost): { list: DOMTokenList; forget: () => void } {
  let text: string | null = null;
  let split: string[] = [];
  const forget = Object.freeze((): void => {
    text = null;
    split = [];
  });
  const tokens = (): string[] => {
    const now = host.read() ?? "";
    if (now === text) return split;
    host.worked(now.length);
    const found = words(now);
    if (utf8LengthUpTo(now, MAX_CACHED_CLASS_BYTES) <= MAX_CACHED_CLASS_BYTES) {
      text = now;
      split = found;
    }
    return found;
  };
  const list = makeLive(new DOMTokenList(), {
    length: () => tokens().length,
    item: (index: number) => tokens()[index],
  });
  hosts.set(list, { host, tokens });
  return Object.freeze({ list, forget });
}

for (const exported of [Attr, NamedNodeMap, AttributeStore, DOMTokenList]) {
  Object.freeze(exported.prototype);
  Object.freeze(exported);
}
Object.freeze(createTokenList);
