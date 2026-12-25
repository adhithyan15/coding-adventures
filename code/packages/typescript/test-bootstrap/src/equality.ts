/**
 * Level 1 structural comparison helpers: asymmetric matchers, subset matching
 * and a readable value formatter.
 *
 * Plain `toEqual` keeps using the TF01 `Value` pipeline (`toValue` +
 * `valuesEqual`).  This module only takes over when a test needs something
 * the pipeline cannot express:
 *
 *   * an asymmetric matcher somewhere inside the expected value
 *     (`expect.any(Number)`, `expect.objectContaining({...})`, ...), or
 *   * subset semantics (`toMatchObject`, `toHaveBeenCalledWith`'s arguments).
 *
 * Leaves (numbers, strings, bytes...) are always delegated back to
 * `valuesEqual(toValue(a), toValue(b))`, so there is exactly one definition of
 * "equal" for leaves.  A `Set` or `Map` is a leaf too, unless it holds a
 * matcher: then its members are paired one by one (`pairUp`, which
 * `toStrictEqual` uses as well).
 */
import { valuesEqual, toValue } from "./deep_equal.js";

/** Base class of every asymmetric matcher; tests use `expect.any()` etc. */
export abstract class AsymmetricMatcher {
  abstract asymmetricMatch(actual: unknown): boolean;
  abstract describe(): string;
}

export function isAsymmetric(v: unknown): v is AsymmetricMatcher {
  return v instanceof AsymmetricMatcher;
}

class AnyOf extends AsymmetricMatcher {
  constructor(private readonly ctor: unknown) {
    super();
  }
  asymmetricMatch(actual: unknown): boolean {
    const c = this.ctor;
    if (c === String) return typeof actual === "string" || actual instanceof String;
    if (c === Number) return typeof actual === "number" || actual instanceof Number;
    if (c === Boolean) return typeof actual === "boolean" || actual instanceof Boolean;
    if (c === BigInt) return typeof actual === "bigint";
    if (c === Symbol) return typeof actual === "symbol";
    if (c === Function) return typeof actual === "function";
    if (c === Object) return typeof actual === "object" && actual !== null;
    return typeof c === "function" && actual instanceof (c as abstract new (...a: never[]) => unknown);
  }
  describe(): string {
    return `Any<${(this.ctor as { name?: string }).name ?? "?"}>`;
  }
}

class Anything extends AsymmetricMatcher {
  asymmetricMatch(actual: unknown): boolean {
    return actual !== null && actual !== undefined;
  }
  describe(): string {
    return "Anything";
  }
}

class ObjectContaining extends AsymmetricMatcher {
  constructor(private readonly sample: Record<string, unknown>) {
    super();
  }
  asymmetricMatch(actual: unknown): boolean {
    if (typeof actual !== "object" || actual === null) return false;
    // Like Jest, a containing-match accepts inherited properties (`k in`), so
    // a class instance matches on its getters. Exact `toEqual` uses own keys.
    return Object.keys(this.sample).every(
      (k) => k in (actual as object) && equalsDeep((actual as Record<string, unknown>)[k], this.sample[k], false),
    );
  }
  describe(): string {
    return `ObjectContaining ${formatValue(this.sample)}`;
  }
}

class ArrayContaining extends AsymmetricMatcher {
  constructor(private readonly sample: readonly unknown[]) {
    super();
  }
  asymmetricMatch(actual: unknown): boolean {
    return (
      Array.isArray(actual) &&
      this.sample.every((s) => actual.some((a) => equalsDeep(a, s, false)))
    );
  }
  describe(): string {
    return `ArrayContaining ${formatValue(this.sample)}`;
  }
}

class StringContaining extends AsymmetricMatcher {
  constructor(private readonly needle: string) {
    super();
  }
  asymmetricMatch(actual: unknown): boolean {
    return typeof actual === "string" && actual.includes(this.needle);
  }
  describe(): string {
    return `StringContaining ${JSON.stringify(this.needle)}`;
  }
}

class StringMatching extends AsymmetricMatcher {
  private readonly re: RegExp;
  constructor(pattern: string | RegExp) {
    super();
    // A fresh RegExp so a /g flag on the caller's pattern cannot make
    // successive `test` calls stateful.
    this.re = new RegExp(pattern);
  }
  asymmetricMatch(actual: unknown): boolean {
    return typeof actual === "string" && this.re.test(actual);
  }
  describe(): string {
    return `StringMatching ${String(this.re)}`;
  }
}

/** Constructors behind `expect.any` & friends. */
export const asymmetric = {
  any: (ctor: unknown): AsymmetricMatcher => new AnyOf(ctor),
  anything: (): AsymmetricMatcher => new Anything(),
  objectContaining: (sample: Record<string, unknown>): AsymmetricMatcher => new ObjectContaining(sample),
  arrayContaining: (sample: readonly unknown[]): AsymmetricMatcher => new ArrayContaining(sample),
  stringContaining: (needle: string): AsymmetricMatcher => new StringContaining(needle),
  stringMatching: (pattern: string | RegExp): AsymmetricMatcher => new StringMatching(pattern),
};

// CI-S16 R5: freeze the asymmetric matcher classes and the constructor table
// (`expect.any` & friends are copied from `asymmetric` into `expect`).
for (const ctor of [AsymmetricMatcher, AnyOf, Anything, ObjectContaining, ArrayContaining, StringContaining, StringMatching]) {
  Object.freeze(ctor.prototype);
  Object.freeze(ctor);
}
Object.freeze(asymmetric);

function isPlainObject(v: unknown): v is Record<string, unknown> {
  if (typeof v !== "object" || v === null) return false;
  const proto = Object.getPrototypeOf(v);
  return proto === Object.prototype || proto === null;
}

// --- Limits and the matcher search (shared with strict_equal.ts) ------------

/** Pairs of values one comparison may examine (a few seconds of work). */
export const MAX_COMPARISONS = 10_000_000;
/** Levels of nesting one comparison may descend. */
export const MAX_COMPARE_DEPTH = 1000;

/** Thrown rather than guessing: neither a matcher nor its `.not` may pass. */
export class ComparisonLimitError extends Error {
  constructor(what: string) {
    super(`comparison gave up: ${what}.  Compare smaller parts of the value.`);
    this.name = "ComparisonLimitError";
  }
}
Object.freeze(ComparisonLimitError.prototype);
Object.freeze(ComparisonLimitError);

/** The work one comparison has done so far. */
export interface Budget {
  comparisons: number;
}

export function count(budget: Budget): void {
  if (++budget.comparisons > MAX_COMPARISONS) {
    throw new ComparisonLimitError(`more than ${MAX_COMPARISONS} comparisons`);
  }
}

/** Own enumerable keys, symbols included.  Nothing inherited. */
export function ownKeys(value: object): (string | symbol)[] {
  return Reflect.ownKeys(value).filter((key) => Object.prototype.propertyIsEnumerable.call(value, key));
}

/**
 * Whether an asymmetric matcher is reachable anywhere inside `value`: in own
 * keys, `Set` members, and `Map` keys and values.  It walks with its own stack,
 * once per object, so a deep or cyclic value without matchers costs linear time
 * and never hits a limit here.
 */
export function holdsMatcher(value: unknown, budget?: Budget): boolean {
  const seen = new Set<object>();
  const pending: unknown[] = [value];
  while (pending.length > 0) {
    const item = pending.pop();
    if (isAsymmetric(item)) return true;
    if (typeof item !== "object" || item === null || seen.has(item)) continue;
    seen.add(item);
    if (budget !== undefined) count(budget);
    if (item instanceof Map) {
      for (const [key, held] of item) pending.push(key, held);
    } else if (item instanceof Set) {
      for (const member of item) pending.push(member);
    } else if (!ArrayBuffer.isView(item)) {
      for (const key of ownKeys(item)) pending.push((item as Record<string | symbol, unknown>)[key]);
    }
  }
  return false;
}

/** A Set member is its own key; a Map entry is found by its key. */
const keyOf = (item: unknown): unknown => (Array.isArray(item) && item.length === 2 ? item[0] : item);

/**
 * Give every expected item (of a Set or a Map) its own actual item.  The lists
 * are equally long.
 *
 * Plain equality is an equivalence: any equal partner is as good as another, so
 * taking the first one is safe.  A matcher is not: `any(Number)` accepts both 1
 * and 2, and taking 1 for it leaves the expected 1 with nothing.  So the items
 * without matchers are settled first, and the rest are matched by augmenting
 * paths (Kuhn's algorithm), which revisits earlier choices and therefore finds
 * a complete pairing whenever there is one, in polynomial time.
 *
 * `equal` is asked about pairs that may well differ, so it must not remember
 * anything from a comparison that failed.
 */
export function pairUp<T>(actual: T[], expected: T[], budget: Budget, equal: (a: T, e: T) => boolean): boolean {
  const unmatched = new Set(actual.keys());
  let rest = expected;
  if (!actual.some((item) => holdsMatcher(item, budget))) {
    // The identical value, if present, saves the search.
    const position = new Map<unknown, number>(actual.map((item, i) => [keyOf(item), i]));
    rest = expected.filter((wanted) => {
      if (holdsMatcher(wanted, budget)) return true;
      const at = position.get(keyOf(wanted));
      if (at !== undefined && unmatched.has(at) && equal(actual[at], wanted)) return !unmatched.delete(at);
      for (const i of unmatched) {
        if (equal(actual[i], wanted)) return !unmatched.delete(i);
      }
      return true;
    });
    // A matcher-free item left over has no partner at all.
    if (rest.some((wanted) => !holdsMatcher(wanted, budget))) return false;
  }
  if (rest.length > MAX_COMPARE_DEPTH) throw new ComparisonLimitError(`more than ${MAX_COMPARE_DEPTH} members need searching`);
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
  return rest.every((wanted) => place(wanted, new Set()));
}

/**
 * Structural equality with asymmetric matchers.
 *
 * `subset = false` is `toEqual`; `subset = true` is `toMatchObject` (every key
 * of the expected plain object must match, extra actual keys are ignored;
 * arrays must still have equal length and match element-wise as subsets).
 */
export function equalsDeep(actual: unknown, expected: unknown, subset: boolean): boolean {
  if (!subset && !holdsMatcher(expected) && !holdsMatcher(actual)) {
    return valuesEqual(toValue(actual), toValue(expected));
  }
  return walk(actual, expected, subset, { comparisons: 0, depth: 0, assumed: new Map(), journal: [] });
}

/** The state of one `walk`. */
interface Walk extends Budget {
  depth: number;
  /** Pairs taken as equal: a cycle or a repeat ends at them. */
  readonly assumed: Map<object, Set<object>>;
  /** The same pairs in order, so that a failed guess can take its own back. */
  readonly journal: [object, object][];
}

/** `walk` as a guess that may fail, for the Set and Map search. */
function attempt(a: unknown, e: unknown, state: Walk): boolean {
  const mark = state.journal.length;
  const depth = state.depth;
  const result = walk(a, e, false, state);
  if (!result) {
    for (const [left, right] of state.journal.splice(mark)) state.assumed.get(left)!.delete(right);
  }
  state.depth = depth;
  return result;
}

function walk(a: unknown, e: unknown, subset: boolean, state: Walk): boolean {
  count(state);
  if (isAsymmetric(e)) return e.asymmetricMatch(a);
  if (isAsymmetric(a)) return a.asymmetricMatch(e);

  const bothObjects = typeof a === "object" && a !== null && typeof e === "object" && e !== null;
  if (!bothObjects) return valuesEqual(toValue(a), toValue(e));

  // Cycle guard: a pair already being compared is assumed equal.
  let partners = state.assumed.get(a as object);
  if (partners?.has(e as object)) return true;
  if (partners === undefined) state.assumed.set(a as object, (partners = new Set()));
  partners.add(e as object);
  state.journal.push([a as object, e as object]);

  if (++state.depth > MAX_COMPARE_DEPTH) throw new ComparisonLimitError(`nested more than ${MAX_COMPARE_DEPTH} levels`);
  const result = walkObjects(a as object, e as object, subset, state);
  state.depth--;
  return result;
}

function walkObjects(a: object, e: object, subset: boolean, state: Walk): boolean {
  // A Set or Map is compared exactly, also inside `toMatchObject`.
  const paired = (e instanceof Set && a instanceof Set) || (e instanceof Map && a instanceof Map);
  if (paired && (holdsMatcher(e) || holdsMatcher(a))) {
    const left = a as Set<unknown> | Map<unknown, unknown>;
    const right = e as Set<unknown> | Map<unknown, unknown>;
    if (left.size !== right.size) return false;
    if (e instanceof Set) {
      return pairUp([...(a as Set<unknown>)], [...e], state, (x, y) => attempt(x, y, state));
    }
    return pairUp<[unknown, unknown]>(
      [...(a as Map<unknown, unknown>)],
      [...(e as Map<unknown, unknown>)],
      state,
      (x, y) => attempt(x[0], y[0], state) && attempt(x[1], y[1], state),
    );
  }
  if (Array.isArray(e)) {
    if (!Array.isArray(a) || a.length !== e.length) return false;
    return e.every((x, i) => walk(a[i], x, subset, state));
  }
  if (isPlainObject(e)) {
    if (typeof a !== "object" || a === null || Array.isArray(a)) return false;
    const rec = a as Record<string, unknown>;
    const eKeys = Object.keys(e);
    if (subset) return eKeys.every((k) => k in rec && walk(rec[k], e[k], subset, state));
    const aKeys = Object.keys(rec);
    if (aKeys.length !== eKeys.length) return false;
    // Exact equality compares own keys only. `k in rec` would also accept an
    // inherited key such as `constructor`, so `{x: 1}` would equal
    // `{constructor: expect.anything()}` (same own-key count, inherited match).
    return eKeys.every((k) => Object.hasOwn(rec, k) && walk(rec[k], e[k], subset, state));
  }
  return valuesEqual(toValue(a), toValue(e));
}

/** `String(v)`, which throws for some objects (a hostile or borrowed `toString`). */
function safeString(v: unknown): string {
  try {
    return String(v);
  } catch {
    return "[unprintable]";
  }
}

/** Short, never-throwing rendering of any value for assertion messages. */
export function formatValue(v: unknown): string {
  if (isAsymmetric(v)) return v.describe();
  let text: string;
  try {
    const seen = new WeakSet<object>();
    text =
      JSON.stringify(v, (_k, x) => {
        if (typeof x === "bigint") return `${x}n`;
        if (typeof x === "function") return `[Function ${x.name || "anonymous"}]`;
        if (typeof x === "symbol") return String(x);
        if (x instanceof Set) return { "[Set]": Array.from(x) };
        if (x instanceof Map) return { "[Map]": Array.from(x) };
        if (x instanceof RegExp || x instanceof Error) return String(x);
        if (typeof x === "object" && x !== null) {
          if (seen.has(x)) return "[Circular]";
          seen.add(x);
        }
        return x;
      }) ?? safeString(v);
  } catch {
    text = safeString(v);
  }
  return text.length > 300 ? `${text.slice(0, 297)}...` : text;
}
