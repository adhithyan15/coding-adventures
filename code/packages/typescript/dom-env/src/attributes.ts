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

  /**
   * The stored name and value. An instance can be given its own `value`
   * property, and no limit or default action may ask that one (CWE-693).
   */
  static read(key: typeof CONSTRUCT, attr: Attr): { name: string; value: string } {
    if (key !== CONSTRUCT) throw new TypeError("Illegal invocation");
    return { name: attr.#name, value: attr.#value };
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
  readonly #changed: (name: string, old: string | null) => void;
  readonly #changing: (name: string, data: string | null) => void;
  #array: Attr[] | null = null;
  #map: NamedNodeMap | null = null;

  /**
   * `charge` counts bytes against the tree, and throws if it is full.
   * `changed` hears the name of each attribute set or removed, and `changing`
   * hears it first, when it can still refuse.
   */
  constructor(
    budget: DomEnvBudget,
    foldsCase: boolean,
    charge: (delta: number) => void,
    changed: (name: string, old: string | null) => void,
    changing: (name: string, data: string | null) => void,
  ) {
    this.#budget = budget;
    this.#foldsCase = foldsCase;
    this.#charge = charge;
    this.#changed = changed;
    this.#changing = changing;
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

  /** The value as stored. */
  value(name: string): string | null {
    const found = this.find(name);
    return found === null ? null : Attr.read(CONSTRUCT, found).value;
  }

  /** Names and values, in order, read from the store itself. */
  entries(): [string, string][] {
    return [...this.#byName.values()].map((attr) => {
      const { name, value } = Attr.read(CONSTRUCT, attr);
      return [name, value];
    });
  }

  set(name: string, value: unknown): void {
    // Coercion may run the caller's code, so it happens before any check.
    const text = `${name}`;
    const data = `${value}`;
    const checked = attributeName(text, this.#budget);
    const key = this.#foldsCase ? asciiLower(checked) : checked;
    withinBytes(data, this.#budget, "maxValueBytes");
    this.#changing(key, data);
    const existing = this.#byName.get(key);
    if (existing !== undefined) {
      const old = Attr.read(CONSTRUCT, existing).value;
      this.#charge(this.#size(data) - this.#size(old));
      Attr.write(CONSTRUCT, existing, data);
      this.#changed(key, old);
      return;
    }
    const { maxAttributesPerElement } = this.#budget;
    if (this.#byName.size >= maxAttributesPerElement) {
      throw new DomBudgetError("maxAttributesPerElement", maxAttributesPerElement);
    }
    this.#charge(this.#size(key) + this.#size(data));
    this.#byName.set(key, new Attr(CONSTRUCT, key, data));
    this.#array = null;
    this.#changed(key, null);
  }

  remove(name: string): void {
    const found = this.find(name);
    if (found === null) return;
    // Charged first, like every change: the charge is also where a change
    // made from inside the meter is refused.
    const stored = Attr.read(CONSTRUCT, found);
    this.#changing(stored.name, null);
    this.#charge(-this.#size(stored.name) - this.#size(stored.value));
    this.#byName.delete(stored.name);
    this.#array = null;
    this.#changed(stored.name, stored.value);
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


const hosts = new WeakMap<object, { host: TokenHost; tokens: () => string[] }>();

/** What a token list reads and writes, or a `TypeError` for anything else. */
function stateOf(list: object): { host: TokenHost; tokens: () => string[] } {
  const state = hosts.get(list);
  if (state === undefined) throw new TypeError("classList: not a token list");
  return state;
}

/**
 * `classList`: the `class` attribute seen as a set of words. The attribute is
 * the only store, so `className`, `setAttribute` and `classList` cannot
 * disagree.
 */
export class DOMTokenList extends LiveList<string> {
  // Every method proves its receiver, then turns its arguments into strings,
  // and only then reads the tokens: a `toString` may change them (CWE-367).

  contains(value: string): boolean {
    const state = stateOf(this);
    const name = `${value}`;
    return state.tokens().includes(name);
  }

  add(...values: string[]): void {
    const state = stateOf(this);
    const names = values.map(token);
    const set = new Set(state.tokens());
    for (const name of names) set.add(name);
    update(state.host, set);
  }

  remove(...values: string[]): void {
    const state = stateOf(this);
    const names = values.map(token);
    const set = new Set(state.tokens());
    for (const name of names) set.delete(name);
    update(state.host, set);
  }

  /** Returns whether the token is present afterwards. */
  toggle(value: string, force?: boolean): boolean {
    stateOf(this);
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
    const state = stateOf(this);
    const from = token(oldValue);
    const to = token(newValue);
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

/**
 * A live token list, and `forget`, which the element calls whenever `class`
 * is set or removed.
 *
 * The split is kept until then, so reading a list of any size item by item
 * splits it once (CWE-407). No budget counts the copy, and none has to: it
 * lives only while the value it came from does, and its words are distinct
 * pieces of that value, at most one for every two characters. So it is at
 * most a constant times bytes that `maxTreeBytes` already counts (CWE-770).
 */
export function createTokenList(host: TokenHost): { list: DOMTokenList; forget: () => void } {
  let split: string[] | null = null;
  const forget = Object.freeze((): void => {
    split = null;
  });
  const tokens = (): string[] => {
    if (split !== null) return split;
    const value = host.read() ?? "";
    const found = words(value);
    split = found;
    host.worked(value.length);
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
Object.freeze(stateOf);
