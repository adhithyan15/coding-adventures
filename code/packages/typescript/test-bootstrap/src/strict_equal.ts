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
 * It FAILS CLOSED.  Comparing keys is only honest when the keys are the whole
 * value, so that is done for exactly four kinds of object:
 *
 *   | kind                | how it is recognised                              |
 *   |---------------------|---------------------------------------------------|
 *   | plain object        | prototype is `Object.prototype` (any realm) or null |
 *   | `Array`             | the built-in tag                                  |
 *   | `Arguments`         | the built-in tag                                  |
 *   | user class instance | every prototype up to `Object.prototype` is a     |
 *   |                     | user's (see `isUserPrototype`)                    |
 *
 * Built-ins whose value can be read (`Date`, `RegExp`, `URL`, boxed
 * primitives, buffers, typed arrays, `Map`, `Set`, errors and `DOMException`)
 * are compared by that value.  EVERY other built-in or host value (iterators,
 * `WeakMap`, `Promise`, `Headers`, `CryptoKey`, `KeyObject`, `Intl` objects)
 * keeps its state where no key shows it, and equals only itself.  So does an
 * instance of a class that declares `#private` fields.
 *
 * Also stricter than Vitest: an `Array` subclass does not equal an `Array`.
 *
 * One limit remains: state that a plain-looking user class keeps outside the
 * object (a module-level `WeakMap`, a closure) cannot be seen.
 *
 * The cost is bounded.  Past `MAX_COMPARISONS` pairs or `MAX_DEPTH` levels the
 * comparison THROWS `ComparisonLimitError`; it never guesses, so neither
 * `toStrictEqual` nor `.not.toStrictEqual` can pass on an unfinished answer.
 */
import { isAsymmetric } from "./equality.js";

/** Pairs of values one comparison may examine (a few seconds of work). */
export const MAX_COMPARISONS = 10_000_000;
/** Levels of nesting one comparison may descend. */
export const MAX_DEPTH = 1000;

export class ComparisonLimitError extends Error {
  constructor(what: string) {
    super(`toStrictEqual gave up: ${what}.  Compare smaller parts of the value.`);
    this.name = "ComparisonLimitError";
  }
}

/** Primitive wrappers, `new Number(1)` and friends. */
const BOXED: ReadonlySet<string> = new Set(["Number", "String", "Boolean", "BigInt", "Symbol"]);

/** `"[object Date]"` -> `"Date"`.  Unlike `instanceof`, works across realms. */
const tagOf = (value: object): string => Object.prototype.toString.call(value).slice(8, -1);

const sourceOf = (fn: unknown): string => Function.prototype.toString.call(fn);
const isNative = (fn: unknown): boolean => /\{\s*\[native code\]\s*\}$/.test(sourceOf(fn));

/**
 * A `#name` where a private field or method can be declared or used: after a
 * dot, or where a class member starts.  A `#` just after a quote (a colour, a
 * URL fragment) does not count.  A false hit only makes the answer stricter.
 */
const PRIVATE_NAME = /(?:\.|[;{}]\s*|^\s*)(?:(?:static|async|get|set|accessor)\s+|\*\s*)*#[A-Za-z_$]/m;

/** `Object.prototype`, of this realm or another one, or no prototype at all. */
function isRoot(proto: object | null): boolean {
  if (proto === null || proto === Object.prototype) return true;
  const ctor: unknown = Object.getOwnPropertyDescriptor(proto, "constructor")?.value;
  return (
    Object.getPrototypeOf(proto) === null &&
    typeof ctor === "function" &&
    ctor.name === "Object" &&
    isNative(ctor)
  );
}

/**
 * Whether `proto` is the prototype of a class that a user wrote, so that its
 * instances are their own keys.  All of these must hold:
 *
 *   1. it has an own `constructor` whose `prototype` it is (iterator and
 *      `CryptoKey` internals do not);
 *   2. that constructor has source text (V8 built-ins and native bindings such
 *      as the base of `KeyObject` print `[native code]`);
 *   3. it has no own `Symbol.toStringTag` (every Web platform interface has);
 *   4. it is not the global of its name (`Headers`, written in JavaScript);
 *   5. its source declares no `#private` name (`util.MIMEType`, and users'
 *      own private state).
 */
function isUserPrototype(proto: object): boolean {
  const ctor: unknown = Object.getOwnPropertyDescriptor(proto, "constructor")?.value;
  if (typeof ctor !== "function" || ctor.prototype !== proto) return false;
  if (isNative(ctor) || Object.hasOwn(proto, Symbol.toStringTag)) return false;
  if (ctor.name !== "" && Reflect.get(globalThis, ctor.name) === ctor) return false;
  return !PRIVATE_NAME.test(sourceOf(ctor));
}

/** Whether the own keys of `value` are all there is to it. */
function isDataObject(value: object): boolean {
  let proto: object | null = Object.getPrototypeOf(value);
  while (!isRoot(proto)) {
    if (!isUserPrototype(proto!)) return false;
    proto = Object.getPrototypeOf(proto!);
  }
  return true;
}

/**
 * A subclass of a readable built-in (`class Money extends Number`) may still
 * hide state in `#private` fields, which its built-in part cannot show.
 */
function hidesPrivateState(value: object): boolean {
  for (let proto = Object.getPrototypeOf(value); proto !== null; proto = Object.getPrototypeOf(proto)) {
    const ctor: unknown = Object.getOwnPropertyDescriptor(proto, "constructor")?.value;
    if (typeof ctor === "function" && !isNative(ctor) && Reflect.get(globalThis, ctor.name) !== ctor) {
      if (PRIVATE_NAME.test(sourceOf(ctor))) return true;
    }
  }
  return false;
}

/** The state of one comparison. */
interface Run {
  comparisons: number;
  depth: number;
  /** The shallowest open pair that the answer being built has leaned on. */
  leanedOn: number;
  /** Pairs on the current path, with their depth: a cycle ends here. */
  readonly open: Map<object, Map<object, number>>;
  /** Pairs shown equal without leaning on any pair above them. */
  readonly proven: Map<object, Set<object>>;
}

export function strictEquals(actual: unknown, expected: unknown): boolean {
  return same(actual, expected, { comparisons: 0, depth: 0, leanedOn: Infinity, open: new Map(), proven: new Map() });
}

function count(run: Run): void {
  if (++run.comparisons > MAX_COMPARISONS) {
    throw new ComparisonLimitError(`more than ${MAX_COMPARISONS} comparisons`);
  }
}

function same(a: unknown, e: unknown, run: Run): boolean {
  count(run);
  if (isAsymmetric(e)) return e.asymmetricMatch(a);
  if (isAsymmetric(a)) return a.asymmetricMatch(e);
  // Object.is: NaN equals NaN, -0 differs from +0, symbols and functions are
  // themselves only.
  if (Object.is(a, e)) return true;
  if (typeof a !== "object" || typeof e !== "object" || a === null || e === null) return false;
  if (run.proven.get(a)?.has(e)) return true;

  // A pair met again while it is still open is assumed equal: any real
  // difference will be found on the path that is already open.  An answer that
  // used such an assumption is only as good as the pair it assumed, so it is
  // remembered only when it leaned on nothing above itself.  The open mark is
  // always removed, because Set and Map matching TRIES pairs that may fail.
  let partners = run.open.get(a);
  if (partners === undefined) run.open.set(a, (partners = new Map()));
  const assumed = partners.get(e);
  if (assumed !== undefined) {
    run.leanedOn = Math.min(run.leanedOn, assumed);
    return true;
  }
  const depth = ++run.depth;
  if (depth > MAX_DEPTH) throw new ComparisonLimitError(`nested more than ${MAX_DEPTH} levels`);
  partners.set(e, depth);
  const outer = run.leanedOn;
  run.leanedOn = Infinity;

  const result = sameObjects(a, e, run);

  partners.delete(e);
  run.depth--;
  if (result && run.leanedOn >= depth) {
    let known = run.proven.get(a);
    if (known === undefined) run.proven.set(a, (known = new Set()));
    known.add(e);
    run.leanedOn = outer;
  } else {
    run.leanedOn = Math.min(outer, run.leanedOn);
  }
  return result;
}

/** Two different objects: same prototype, same tag, then the same contents. */
function sameObjects(a: object, e: object, run: Run): boolean {
  if (Object.getPrototypeOf(a) !== Object.getPrototypeOf(e)) return false;
  const tag = tagOf(a);
  if (tag !== tagOf(e) || hidesPrivateState(a)) return false;

  // Some built-ins keep their value in an internal slot that no key shows.
  if (tag === "Date") return Object.is((a as Date).getTime(), (e as Date).getTime()) && sameKeys(a, e, run);
  if (tag === "RegExp" || tag === "URL" || tag === "URLSearchParams") {
    // For these, the string form is the whole value (pattern and flags; href).
    return String(a) === String(e) && sameKeys(a, e, run);
  }
  if (BOXED.has(tag)) return Object.is(a.valueOf(), e.valueOf()) && sameKeys(a, e, run);
  if (tag === "ArrayBuffer" || tag === "SharedArrayBuffer") {
    return sameElements(new Uint8Array(a as ArrayBuffer), new Uint8Array(e as ArrayBuffer)) && sameKeys(a, e, run);
  }
  if (ArrayBuffer.isView(a)) {
    const other = e as ArrayBufferView;
    if (tag === "DataView") {
      const bytes = (v: ArrayBufferView): Uint8Array => new Uint8Array(v.buffer, v.byteOffset, v.byteLength);
      return sameElements(bytes(a), bytes(other)) && sameKeys(a, e, run);
    }
    // Typed arrays: elements first (cheap), then any extra named properties.
    return (
      sameElements(a as unknown as ArrayLike<unknown>, other as unknown as ArrayLike<unknown>) &&
      sameKeys(a, e, run, (key) => typeof key !== "string" || !/^(0|[1-9][0-9]*)$/.test(key))
    );
  }
  if (tag === "Set") return sameMembers(a as Set<unknown>, e as Set<unknown>, run) && sameKeys(a, e, run);
  if (tag === "Map") return sameEntries(a as Map<unknown, unknown>, e as Map<unknown, unknown>, run) && sameKeys(a, e, run);
  // A DOMException's name and message are getters over an internal slot.
  if (tag === "Error" || tag === "DOMException") return sameError(a as Error, e as Error, run) && sameKeys(a, e, run);
  // Holes: `length` counts them, `Object.keys` skips them, so checking both
  // tells `[, 1]` from `[undefined, 1]`.
  if (tag === "Array") return (a as unknown[]).length === (e as unknown[]).length && sameKeys(a, e, run);
  // Keys alone decide only when the keys are the whole value.
  return (tag === "Arguments" || isDataObject(a)) && sameKeys(a, e, run);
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

function sameKeys(a: object, e: object, run: Run, wanted: (key: string | symbol) => boolean = () => true): boolean {
  const aKeys = ownKeys(a).filter(wanted);
  const eKeys = ownKeys(e).filter(wanted);
  if (aKeys.length !== eKeys.length) return false;
  const present = new Set(aKeys);
  return eKeys.every(
    (key) =>
      present.has(key) &&
      same((a as Record<string | symbol, unknown>)[key], (e as Record<string | symbol, unknown>)[key], run),
  );
}

/** `name`, `message`, `cause` and `errors` are usually not enumerable keys. */
function sameError(a: Error, e: Error, run: Run): boolean {
  for (const key of ["name", "message", "cause", "errors"] as const) {
    if (Object.hasOwn(a, key) !== Object.hasOwn(e, key)) return false;
    const read = (error: Error): unknown => (error as unknown as Record<string, unknown>)[key];
    if (!same(read(a), read(e), run)) return false;
  }
  return true;
}

/** Order does not matter in a Set; each member needs its own partner. */
function sameMembers(a: Set<unknown>, e: Set<unknown>, run: Run): boolean {
  if (a.size !== e.size) return false;
  return pairUp(Array.from(a), Array.from(e), run, (x, y) => same(x, y, run));
}

/** Like `sameMembers`, over `[key, value]` pairs. */
function sameEntries(a: Map<unknown, unknown>, e: Map<unknown, unknown>, run: Run): boolean {
  if (a.size !== e.size) return false;
  return pairUp(Array.from(a), Array.from(e), run, (x, y) => same(x[0], y[0], run) && same(x[1], y[1], run));
}

/** Whether an asymmetric matcher is reachable anywhere inside `value`. */
function holdsMatcher(value: unknown, run: Run, seen: Set<object> = new Set(), depth = 0): boolean {
  if (isAsymmetric(value)) return true;
  if (typeof value !== "object" || value === null || seen.has(value)) return false;
  seen.add(value);
  count(run);
  if (depth > MAX_DEPTH) throw new ComparisonLimitError(`nested more than ${MAX_DEPTH} levels`);
  const inside: unknown[] =
    value instanceof Map ? [...value.keys(), ...value.values()]
    : value instanceof Set ? [...value]
    : ArrayBuffer.isView(value) ? []
    : ownKeys(value).map((key) => (value as Record<string | symbol, unknown>)[key]);
  return inside.some((item) => holdsMatcher(item, run, seen, depth + 1));
}

/**
 * Give every expected item its own actual item.  The lists are equally long.
 *
 * Plain equality is an equivalence: any equal partner is as good as another, so
 * taking the first one is safe.  A matcher is not: `any(Number)` accepts both 1
 * and 2, and taking 1 for it leaves the expected 1 with nothing.  So the items
 * without matchers are settled first, and the rest are matched by augmenting
 * paths (Kuhn's algorithm), which revisits earlier choices and therefore finds
 * a complete pairing whenever there is one, in polynomial time.
 */
function pairUp<T>(actual: T[], expected: T[], run: Run, equal: (a: T, e: T) => boolean): boolean {
  const unmatched = new Set(actual.keys());
  let rest = expected;
  if (!actual.some((item) => holdsMatcher(item, run))) {
    // The identical value, if present, saves the search.
    const position = new Map<unknown, number>(actual.map((item, i) => [keyOf(item), i]));
    rest = expected.filter((wanted) => {
      if (holdsMatcher(wanted, run)) return true;
      const at = position.get(keyOf(wanted));
      if (at !== undefined && unmatched.has(at) && equal(actual[at], wanted)) return !unmatched.delete(at);
      for (const i of unmatched) {
        if (equal(actual[i], wanted)) return !unmatched.delete(i);
      }
      return true;
    });
    // A matcher-free item left over has no partner at all.
    if (rest.some((wanted) => !holdsMatcher(wanted, run))) return false;
  }
  const open = [...unmatched];
  const owner = new Map<number, T>();
  const place = (wanted: T, tried: Set<number>): boolean => {
    for (const i of open) {
      if (tried.has(i) || !equal(actual[i], wanted)) continue;
      tried.add(i);
      const holder = owner.get(i);
      if (holder === undefined || place(holder, tried)) {
        owner.set(i, wanted);
        return true;
      }
    }
    return false;
  };
  if (rest.length > MAX_DEPTH) throw new ComparisonLimitError(`more than ${MAX_DEPTH} members need searching`);
  return rest.every((wanted) => place(wanted, new Set()));
}

/** A Set member is its own key; a Map entry is found by its key. */
const keyOf = (item: unknown): unknown => (Array.isArray(item) && item.length === 2 ? item[0] : item);
