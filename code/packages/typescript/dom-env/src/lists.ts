/**
 * # Live, read-only, array-like collections
 *
 * `childNodes`, `attributes` and `classList` are *live*: code that holds one
 * sees later changes, and `list[0]` works. A getter cannot answer `list[0]`,
 * and keeping a real array in step on every mutation would make each change
 * cost the length of the list. So each collection is a small object behind a
 * `Proxy` that answers only the index keys:
 *
 * ```text
 *   list[3]       ──► proxy get trap ──► source.item(3)
 *   list.length   ──► prototype getter ─► source.length()
 *   list[0] = x   ──► refused (a fixed-text TypeError)
 * ```
 *
 * The traps throw rather than return `false`: the engine's own message for a
 * `false` quotes the property key, which the caller chose (CWE-117).
 *
 * The source is held in a `WeakMap`, so nothing on the list itself can be
 * redirected.
 */

/** What a collection reads from. */
export interface ListSource<T> {
  length(): number;
  item(index: number): T | undefined;
}

const sources = new WeakMap<object, ListSource<unknown>>();

/** The index a property key names, or `-1` if it is not an array index. */
function indexOf(key: string | symbol): number {
  if (typeof key !== "string") return -1;
  const index = Number(key);
  return Number.isSafeInteger(index) && index >= 0 && String(index) === key ? index : -1;
}

function refuse(): never {
  throw new TypeError("dom-env: a live list is read-only");
}

const HANDLER: ProxyHandler<object> = Object.freeze({
  get(target: object, key: string | symbol, receiver: unknown): unknown {
    const index = indexOf(key);
    return index < 0 ? Reflect.get(target, key, receiver) : sources.get(receiver as object)?.item(index);
  },
  has(target: object, key: string | symbol): boolean {
    const index = indexOf(key);
    if (index < 0) return Reflect.has(target, key);
    return index < sources.get(proxies.get(target)!)!.length();
  },
  // Only a prototype's own setter may run (`classList.value = …`). Anything
  // else, an index or a new property, is refused: the list is read-only.
  set(target: object, key: string | symbol, value: unknown, receiver: unknown): boolean {
    for (let at: object | null = target; at !== null; at = Object.getPrototypeOf(at)) {
      const found = Object.getOwnPropertyDescriptor(at, key);
      if (found === undefined) continue;
      if (found.set === undefined) refuse();
      return Reflect.set(target, key, value, receiver);
    }
    return refuse();
  },
  defineProperty: refuse,
  deleteProperty: refuse,
  preventExtensions: () => false,
  setPrototypeOf: () => false,
});

const proxies = new WeakMap<object, object>();

/** The base of every live list: `length`, `item`, iteration and `forEach`. */
export abstract class LiveList<T> {
  get length(): number {
    return (sources.get(this) as ListSource<T>).length();
  }

  item(index: number): T | null {
    return (sources.get(this) as ListSource<T>).item(index >>> 0) ?? null;
  }

  forEach(callback: (value: T, index: number, list: this) => void, thisArg?: unknown): void {
    for (let i = 0; i < this.length; i++) Reflect.apply(callback, thisArg, [this.item(i), i, this]);
  }

  *[Symbol.iterator](): IterableIterator<T> {
    for (let i = 0; i < this.length; i++) yield this.item(i) as T;
  }

  readonly [index: number]: T;
}

/** Make `list` live over `source`, and return the indexable proxy to hand out. */
export function makeLive<L extends object>(list: L, source: ListSource<unknown>): L {
  const proxy = new Proxy(list, HANDLER) as L;
  sources.set(proxy, source);
  proxies.set(list, proxy);
  return proxy;
}

Object.freeze(refuse);
Object.freeze(makeLive);
Object.freeze(LiveList.prototype);
Object.freeze(LiveList);
