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
 * A tag (`"[object Date]"`) is a claim, not proof: anyone can set
 * `Symbol.toStringTag`.  So a tag that the value or a user class chose is never
 * believed, and arrays are recognised by `Array.isArray`.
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
 * keeps its state where no key shows it.  It equals itself; asked about a
 * DIFFERENT value of the same prototype, the comparison THROWS
 * `UncomparableError`, so that `.not` cannot pass either.  So does an instance
 * of a class that declares `#private` fields, unless something readable (a
 * boxed number, say) already differs.
 *
 * Also stricter than Vitest: an `Array` subclass does not equal an `Array`.
 *
 * One limit remains: state that a plain-looking user class keeps outside the
 * object (a module-level `WeakMap`, a closure) cannot be seen.
 *
 * The cost is bounded.  Past `MAX_COMPARISONS` units or `MAX_COMPARE_DEPTH` levels the
 * comparison THROWS `ComparisonLimitError`; it never guesses, so neither
 * `toStrictEqual` nor `.not.toStrictEqual` can pass on an unfinished answer.
 */
import {
  assume,
  attempt,
  bounded,
  ComparisonLimitError,
  count,
  descend,
  ELEMENTS_PER_COMPARISON,
  ERROR_FIELDS,
  isAsymmetric,
  MAX_COMPARISONS,
  MAX_COMPARE_DEPTH,
  MAX_MATCHER_MEMBERS,
  newWalk,
  ownKeys,
  pairUp,
  sameElements,
  UncomparableError,
  type Assumed,
  type AsymmetricMatcher,
  type Budget,
  type Trial,
  type Walk,
} from "./equality.js";

export { ComparisonLimitError, MAX_COMPARISONS, MAX_COMPARE_DEPTH, MAX_MATCHER_MEMBERS, UncomparableError };

/** Primitive wrappers, `new Number(1)` and friends. */
const BOXED: ReadonlySet<string> = new Set(["Number", "String", "Boolean", "BigInt", "Symbol"]);

const sourceOf = (fn: unknown): string => Function.prototype.toString.call(fn);
const isNative = (fn: unknown): boolean => /\{\s*\[native code\]\s*\}$/.test(sourceOf(fn));

/**
 * A `#name` where a private field or method can be declared or used: after a
 * dot, or where a class member starts.  A `#` just after a quote (a colour, a
 * URL fragment) does not count.  Space and comments may stand in between
 * (`this. #v`, a comment before `#v`).  A false hit only makes the answer
 * stricter.
 */
const GAP = String.raw`(?:\s|\/\*(?:[^*]|\*(?!\/))*\*\/|\/\/[^\n]*\n)`;
const PRIVATE_NAME = new RegExp(
  String.raw`(?:\.|[;{}]|^)${GAP}*(?:(?:static|async|get|set|accessor|\*)${GAP}*)*#[A-Za-z_$]`,
  "m",
);

/**
 * Whether something other than the platform chose what the tag says: the nearest
 * own `Symbol.toStringTag` is on the value itself, or on a prototype that is not
 * the platform's (a user class, or a bare object).
 */
function choseItsTag(value: object): boolean {
  for (let at: object | null = value; at !== null; at = Object.getPrototypeOf(at)) {
    if (!Object.hasOwn(at, Symbol.toStringTag)) continue;
    if (at === value) return true;
    const ctor: unknown = Object.getOwnPropertyDescriptor(at, "constructor")?.value;
    const platform =
      typeof ctor === "function" && ctor.prototype === at && (isNative(ctor) || Reflect.get(globalThis, ctor.name) === ctor);
    return !platform;
  }
  return false;
}

/**
 * `"[object Date]"` -> `"Date"`.  Unlike `instanceof`, works across realms.  A
 * chosen tag is replaced, so that no built-in branch believes it.
 */
function tagOf(value: object): string {
  if (Array.isArray(value)) return "Array";
  if (choseItsTag(value)) return "Object";
  const tag = Object.prototype.toString.call(value).slice(8, -1);
  return tag === "Array" ? "Object" : tag;
}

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
interface Run extends Budget, Trial {
  readonly assumed: Assumed;
  /** What could not be read, if anything: the first such kind of value. */
  unreadable?: string;
  /** The `toEqual`-style state of the matchers this comparison meets. */
  loose?: Walk;
}

export function strictEquals(actual: unknown, expected: unknown): boolean {
  const run: Run = { comparisons: 0, depth: 0, assumed: new Map(), journal: [] };
  const equal = bounded(() => same(actual, expected, run));
  // "Different" may only be an unreadable value talking.  "Equal" never is:
  // an unreadable pair counts as unequal on the way up.
  if (!equal && run.unreadable !== undefined) throw new UncomparableError(run.unreadable);
  return equal;
}

/** Matchers compare as `toEqual` does, but spend this comparison's budget. */
function ask(matcher: AsymmetricMatcher, other: unknown, run: Run): boolean {
  const loose = (run.loose ??= newWalk(run));
  loose.depth = run.depth;
  return matcher.asymmetricMatch(other, loose);
}

function same(a: unknown, e: unknown, run: Run): boolean {
  count(run);
  if (isAsymmetric(e)) return ask(e, a, run);
  if (isAsymmetric(a)) return ask(a, e, run);
  // Object.is: NaN equals NaN, -0 differs from +0, symbols and functions are
  // themselves only.
  if (Object.is(a, e)) return true;
  if (typeof a !== "object" || typeof e !== "object" || a === null || e === null) return false;

  // A pair met again is assumed equal (see `attempt` for why that is sound).
  if (!assume(run, run.assumed, a, e)) return true;
  const levels = descend(run, a);
  const result = sameObjects(a, e, run);
  run.depth -= levels;
  return result;
}

/** Two different objects: same prototype, same tag, then the same contents. */
function sameObjects(a: object, e: object, run: Run): boolean {
  if (Object.getPrototypeOf(a) !== Object.getPrototypeOf(e)) return false;
  const tag = tagOf(a);
  if (tag !== tagOf(e)) return false;

  const readable = sameContents(a, e, tag, run);
  // No built-in branch and not all keys: there is nothing here to compare.
  if (readable === undefined) return unreadable(tag, run);
  // What can be read agrees, but a subclass may still hide the difference.
  return readable && (hidesPrivateState(a) || hidesPrivateState(e) ? unreadable(tag, run) : true);
}

/** Not "equal", and remembered, so that "different" is not claimed either. */
function unreadable(tag: string, run: Run): boolean {
  run.unreadable ??= tag;
  return false;
}

/** Compare by what can be read; `undefined` when nothing can be. */
function sameContents(a: object, e: object, tag: string, run: Run): boolean | undefined {
  // Some built-ins keep their value in an internal slot that no key shows.
  if (tag === "Date") return Object.is((a as Date).getTime(), (e as Date).getTime()) && sameKeys(a, e, run);
  if (tag === "RegExp" || tag === "URL" || tag === "URLSearchParams") {
    // For these, the string form is the whole value (pattern and flags; href).
    return String(a) === String(e) && sameKeys(a, e, run);
  }
  if (BOXED.has(tag)) return Object.is(a.valueOf(), e.valueOf()) && sameKeys(a, e, run);
  if (tag === "ArrayBuffer" || tag === "SharedArrayBuffer") {
    return sameElements(new Uint8Array(a as ArrayBuffer), new Uint8Array(e as ArrayBuffer), run) && sameKeys(a, e, run);
  }
  if (ArrayBuffer.isView(a)) {
    const other = e as ArrayBufferView;
    if (tag === "DataView") {
      const bytes = (v: ArrayBufferView): Uint8Array => new Uint8Array(v.buffer, v.byteOffset, v.byteLength);
      return sameElements(bytes(a), bytes(other), run) && sameKeys(a, e, run);
    }
    // Typed arrays: elements first (cheap), then any extra named properties.
    return (
      sameElements(a as unknown as ArrayLike<unknown>, other as unknown as ArrayLike<unknown>, run) &&
      sameExtraKeys(a as unknown as Uint8Array, other as Uint8Array, run)
    );
  }
  if (tag === "Set") return sameMembers(a as Set<unknown>, e as Set<unknown>, run) && sameKeys(a, e, run);
  if (tag === "Map") return sameEntries(a as Map<unknown, unknown>, e as Map<unknown, unknown>, run) && sameKeys(a, e, run);
  // A DOMException's name and message are getters over an internal slot.
  if (tag === "Error" || tag === "DOMException") return sameError(a as Error, e as Error, run) && sameKeys(a, e, run);
  // Holes: `length` counts them, `Object.keys` skips them, so checking both
  // tells `[, 1]` from `[undefined, 1]`.
  if (tag === "Array") return (a as unknown[]).length === (e as unknown[]).length && sameKeys(a, e, run);
  // Keys alone decide only when the keys are the whole value.  ("Arguments" is
  // believed only because `tagOf` refuses a chosen tag.)
  return tag === "Arguments" || isDataObject(a) ? sameKeys(a, e, run) : undefined;
}

function sameKeys(a: object, e: object, run: Run, aKeys = ownKeys(a), eKeys = ownKeys(e)): boolean {
  if (aKeys.length !== eKeys.length) return false;
  const present = new Set(aKeys);
  return eKeys.every(
    (key) =>
      present.has(key) &&
      same((a as Record<string | symbol, unknown>)[key], (e as Record<string | symbol, unknown>)[key], run),
  );
}

/**
 * The properties a typed array has besides its elements.  `Reflect.ownKeys`
 * would build a string per element and then ask about each; `Object.keys` lists
 * the indices first, so the rest can be cut off far faster.  It still costs time
 * in proportion to the length, so it is counted.
 */
function extraKeys(view: Uint8Array, run: Run): (string | symbol)[] {
  count(run, Math.ceil(view.length / ELEMENTS_PER_COMPARISON));
  const symbols = Object.getOwnPropertySymbols(view).filter((key) =>
    Object.prototype.propertyIsEnumerable.call(view, key),
  );
  return [...Object.keys(view).slice(view.length), ...symbols];
}

const sameExtraKeys = (a: Uint8Array, e: Uint8Array, run: Run): boolean =>
  sameKeys(a, e, run, extraKeys(a, run), extraKeys(e, run));

/** `name`, `message`, `cause` and `errors` are usually not enumerable keys. */
function sameError(a: Error, e: Error, run: Run): boolean {
  for (const key of ERROR_FIELDS) {
    if (Object.hasOwn(a, key) !== Object.hasOwn(e, key)) return false;
    const read = (error: Error): unknown => (error as unknown as Record<string, unknown>)[key];
    if (!same(read(a), read(e), run)) return false;
  }
  return true;
}

/** Order does not matter in a Set; each member needs its own partner. */
function sameMembers(a: Set<unknown>, e: Set<unknown>, run: Run): boolean {
  if (a.size !== e.size) return false;
  return pairUp(Array.from(a), Array.from(e), run, (x, y) => attempt(run, () => same(x, y, run)));
}

/** Like `sameMembers`, over `[key, value]` pairs. */
function sameEntries(a: Map<unknown, unknown>, e: Map<unknown, unknown>, run: Run): boolean {
  if (a.size !== e.size) return false;
  return pairUp(Array.from(a), Array.from(e), run, (x, y) =>
    attempt(run, () => same(x[0], y[0], run) && same(x[1], y[1], run)),
  );
}
