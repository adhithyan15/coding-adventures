/**
 * `toStrictEqual`: the comparison that notices what `toEqual` forgives.
 *
 * `toEqual` asks "do these two hold the same data?" after translating both into
 * the small TF01 `Value` vocabulary, where a `Buffer` is just bytes, a class
 * instance is just a map, and `null` and `undefined` are both "nothing".
 * `toStrictEqual` asks "could my program tell these two apart?":
 *
 *   | actual                | expected            | toEqual | toStrictEqual |
 *   |-----------------------|---------------------|---------|---------------|
 *   | `null`                | `undefined`         | pass    | FAIL          |
 *   | `new Point(1, 2)`     | `{ x: 1, y: 2 }`    | pass    | FAIL          |
 *   | a `Uint8Array` subclass | `Uint8Array`      | pass    | FAIL          |
 *   | `[, 1]` (a hole)      | `[undefined, 1]`    | pass    | FAIL          |
 *   | `new Date(0)`         | `new Date(1)`       | pass    | FAIL          |
 *   | `Symbol("a")`         | `Symbol("a")`       | pass    | FAIL          |
 *   | `{ a: undefined }`    | `{}`                | FAIL    | FAIL          |
 *   | `-0`                  | `0`                 | FAIL    | FAIL          |
 *   | `NaN`                 | `NaN`               | pass    | pass          |
 *
 * The rules follow Vitest's `toStrictEqual` and `node:assert`'s
 * `deepStrictEqual`: two objects need the SAME prototype and the same own
 * enumerable keys (string and symbol), recursively.  Inherited properties are
 * never consulted.  Asymmetric matchers (`expect.any(Number)`) still work.
 *
 * Two places where this is stricter than Vitest, on purpose:
 *   - an `Array` subclass does not equal a plain `Array` (different prototype);
 *   - `WeakMap`, `WeakSet`, `Promise`, functions and other values whose
 *     contents cannot be read are equal only to themselves.
 *
 * One limit, shared with Vitest: private (`#x`) fields are invisible.
 */
import { isAsymmetric } from "./equality.js";

/** Pairs being compared right now, so that a cycle ends instead of recursing. */
type InProgress = Map<object, Set<object>>;

/** Tags of objects whose state cannot be inspected: identity is all we have. */
const OPAQUE: ReadonlySet<string> = new Set(["WeakMap", "WeakSet", "WeakRef", "Promise", "Generator", "AsyncGenerator", "Blob", "File"]);

/** Tags of primitive wrappers, `new Number(1)` and friends. */
const BOXED: ReadonlySet<string> = new Set(["Number", "String", "Boolean", "BigInt", "Symbol"]);

/** `"[object Date]"` -> `"Date"`.  Unlike `instanceof`, works across realms. */
const tagOf = (value: object): string => Object.prototype.toString.call(value).slice(8, -1);

export function strictEquals(actual: unknown, expected: unknown): boolean {
  return same(actual, expected, new Map());
}

function same(a: unknown, e: unknown, seen: InProgress): boolean {
  if (isAsymmetric(e)) return e.asymmetricMatch(a);
  if (isAsymmetric(a)) return a.asymmetricMatch(e);
  // Object.is: NaN equals NaN, -0 differs from +0, symbols and functions are
  // themselves only.
  if (Object.is(a, e)) return true;
  if (typeof a !== "object" || typeof e !== "object" || a === null || e === null) return false;
  if (Object.getPrototypeOf(a) !== Object.getPrototypeOf(e)) return false;
  const tag = tagOf(a);
  if (tag !== tagOf(e) || OPAQUE.has(tag)) return false;

  // A pair met again while it is still being compared is assumed equal: any
  // real difference will be found on the path that is already open.  The mark
  // is removed afterwards, because Set and Map matching TRIES pairs that may
  // fail, and a failed guess must not be remembered as a success.
  let partners = seen.get(a);
  if (partners === undefined) seen.set(a, (partners = new Set()));
  if (partners.has(e)) return true;
  partners.add(e);
  const result = sameContents(a, e, tag, seen);
  partners.delete(e);
  return result;
}

/** `a` and `e` share a prototype and a tag; compare what is inside. */
function sameContents(a: object, e: object, tag: string, seen: InProgress): boolean {
  // Some built-ins keep their value in an internal slot that no key shows.
  if (tag === "Date") return Object.is((a as Date).getTime(), (e as Date).getTime()) && sameKeys(a, e, seen);
  if (tag === "RegExp" || tag === "URL" || tag === "URLSearchParams") {
    // For these, the string form is the whole value (pattern and flags; href).
    return String(a) === String(e) && sameKeys(a, e, seen);
  }
  if (BOXED.has(tag)) return Object.is(a.valueOf(), e.valueOf()) && sameKeys(a, e, seen);
  if (tag === "ArrayBuffer" || tag === "SharedArrayBuffer") {
    return sameElements(new Uint8Array(a as ArrayBuffer), new Uint8Array(e as ArrayBuffer)) && sameKeys(a, e, seen);
  }
  if (ArrayBuffer.isView(a)) {
    const other = e as ArrayBufferView;
    if (tag === "DataView") {
      const bytes = (v: ArrayBufferView): Uint8Array => new Uint8Array(v.buffer, v.byteOffset, v.byteLength);
      return sameElements(bytes(a), bytes(other)) && sameKeys(a, e, seen);
    }
    // Typed arrays: elements first (cheap), then any extra named properties.
    return (
      sameElements(a as unknown as ArrayLike<unknown>, other as unknown as ArrayLike<unknown>) &&
      sameKeys(a, e, seen, (key) => typeof key !== "string" || !/^(0|[1-9][0-9]*)$/.test(key))
    );
  }
  // Holes: `length` counts them, `Object.keys` skips them, so checking both
  // tells `[, 1]` from `[undefined, 1]`.
  if (tag === "Array" && (a as unknown[]).length !== (e as unknown[]).length) return false;
  if (tag === "Set") return sameMembers(a as Set<unknown>, e as Set<unknown>, seen) && sameKeys(a, e, seen);
  if (tag === "Map") return sameEntries(a as Map<unknown, unknown>, e as Map<unknown, unknown>, seen) && sameKeys(a, e, seen);
  if (tag === "Error") return sameError(a as Error, e as Error, seen) && sameKeys(a, e, seen);
  return sameKeys(a, e, seen);
}

function sameElements(a: ArrayLike<unknown>, e: ArrayLike<unknown>): boolean {
  if (a.length !== e.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (!Object.is(a[i], e[i])) return false;
  }
  return true;
}

/** Own enumerable keys, symbols included.  Nothing inherited. */
function ownKeys(value: object): (string | symbol)[] {
  return Reflect.ownKeys(value).filter((key) => Object.prototype.propertyIsEnumerable.call(value, key));
}

function sameKeys(a: object, e: object, seen: InProgress, wanted: (key: string | symbol) => boolean = () => true): boolean {
  const aKeys = ownKeys(a).filter(wanted);
  const eKeys = ownKeys(e).filter(wanted);
  if (aKeys.length !== eKeys.length) return false;
  const present = new Set(aKeys);
  return eKeys.every(
    (key) =>
      present.has(key) &&
      same((a as Record<string | symbol, unknown>)[key], (e as Record<string | symbol, unknown>)[key], seen),
  );
}

/** `name`, `message`, `cause` and `errors` are usually not enumerable keys. */
function sameError(a: Error, e: Error, seen: InProgress): boolean {
  for (const key of ["name", "message", "cause", "errors"] as const) {
    if (Object.hasOwn(a, key) !== Object.hasOwn(e, key)) return false;
    const read = (error: Error): unknown => (error as unknown as Record<string, unknown>)[key];
    if (!same(read(a), read(e), seen)) return false;
  }
  return true;
}

/** Order does not matter in a Set; each member needs its own partner. */
function sameMembers(a: Set<unknown>, e: Set<unknown>, seen: InProgress): boolean {
  if (a.size !== e.size) return false;
  const unmatched = new Set(a);
  return Array.from(e).every((wanted) => {
    if (unmatched.delete(wanted)) return true;
    for (const candidate of unmatched) {
      if (same(candidate, wanted, seen)) return unmatched.delete(candidate);
    }
    return false;
  });
}

/** Like `sameMembers`, over `[key, value]` pairs. */
function sameEntries(a: Map<unknown, unknown>, e: Map<unknown, unknown>, seen: InProgress): boolean {
  if (a.size !== e.size) return false;
  const unmatched = new Map(a);
  return Array.from(e).every(([key, value]) => {
    if (unmatched.has(key) && same(unmatched.get(key), value, seen)) return unmatched.delete(key);
    for (const [otherKey, otherValue] of unmatched) {
      if (same(otherKey, key, seen) && same(otherValue, value, seen)) return unmatched.delete(otherKey);
    }
    return false;
  });
}
