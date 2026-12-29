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
 * Primitive leaves are always delegated back to
 * `valuesEqual(toValue(a), toValue(b))`, so there is exactly one definition of
 * "equal" for them.  Once a comparison has to walk (a matcher is involved), it
 * walks all the way down itself: objects, arrays, `Set`s and `Map`s are never
 * handed to `toValue`, which would recurse with no limit and loop on a cycle.
 * `Set` members and `Map` entries are paired one by one (`pairUp`, which
 * `toStrictEqual` uses as well).
 */
import { valuesEqual, toValue } from "./deep_equal.js";

/** Base class of every asymmetric matcher; tests use `expect.any()` etc. */
export abstract class AsymmetricMatcher {
  /**
   * `within` is the comparison that met this matcher.  A matcher that compares
   * values passes it on, so that the work counts against the same limits.
   */
  abstract asymmetricMatch(actual: unknown, within?: Walk): boolean;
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
  asymmetricMatch(actual: unknown, within?: Walk): boolean {
    if (typeof actual !== "object" || actual === null) return false;
    // Like Jest, a containing-match accepts inherited properties (`k in`), so
    // a class instance matches on its getters. Exact `toEqual` uses own keys.
    return Object.keys(this.sample).every(
      (k) => k in (actual as object) && equalsWithin(within, (actual as Record<string, unknown>)[k], this.sample[k]),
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
  asymmetricMatch(actual: unknown, within?: Walk): boolean {
    return (
      Array.isArray(actual) &&
      this.sample.every((s) => actual.some((a) => equalsWithin(within, a, s)))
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

/** Units of work one comparison may do (a few seconds). */
export const MAX_COMPARISONS = 10_000_000;
/**
 * Levels of nesting one comparison may descend.
 *
 * The comparison recurses, so this cap is only honest if it is reached BEFORE
 * the native call stack runs out; otherwise a value just under the cap throws
 * anyway (fail-closed, but a lie about where the limit is).  The cap is set by
 * measurement, not by guess:
 *
 *   | path (cold code, Node 22, arm64 macOS) | stack per level |
 *   |----------------------------------------|-----------------|
 *   | `toStrictEqual`, plain objects          | ~1,030 bytes    |
 *   | `toStrictEqual` / `toEqual`, `Set` (2)  | ~990 bytes      |
 *   | `toEqual` with a matcher                | ~780 bytes      |
 *   | `toMatchObject`                         | ~680 bytes      |
 *
 * "Cold" matters: the first comparison runs in the interpreter, whose frames
 * are the largest, and a test usually compares a deep value exactly once.  V8
 * gives JavaScript about 984 KB of stack on every 64-bit platform, so the old
 * cap of 1,000 levels needed ~1 MB and could never be reached on this machine.
 * 400 levels cost at most ~412 KB: under half of V8's stack, which leaves the
 * other half for the test runner and user code above the assertion and for
 * platforms whose frames are larger.  `tests/equality-limits.test.ts` checks
 * exactly that, in a fresh process with half the stack.
 */
export const MAX_COMPARE_DEPTH = 400;
/** Matchers that may be direct members of one `Set` or `Map` (a search cost, not a stack cost). */
export const MAX_MATCHER_MEMBERS = 1000;
/** Typed-array elements that cost one unit: they are far cheaper than a pair of values. */
export const ELEMENTS_PER_COMPARISON = 16;

/** Thrown rather than guessing: neither a matcher nor its `.not` may pass. */
export class ComparisonLimitError extends Error {
  constructor(what: string) {
    super(`comparison gave up: ${what}.  Compare smaller parts of the value.`);
    this.name = "ComparisonLimitError";
  }
}
Object.freeze(ComparisonLimitError.prototype);
Object.freeze(ComparisonLimitError);

/**
 * The other way of having no answer: two values keep state that no code here can
 * read.  Saying "different" would let `.not.toStrictEqual` pass for two values
 * that may well be the same, so this is thrown instead.
 */
export class UncomparableError extends Error {
  constructor(what: string) {
    super(`uncomparable: two different ${what} values keep state that cannot be read.  Compare what they expose.`);
    this.name = "UncomparableError";
  }
}
Object.freeze(UncomparableError.prototype);
Object.freeze(UncomparableError);

/** The work one comparison has done so far. */
export interface Budget {
  comparisons: number;
}

export function count(budget: Budget, units = 1): void {
  budget.comparisons += units;
  if (budget.comparisons > MAX_COMPARISONS) {
    throw new ComparisonLimitError(`more than ${MAX_COMPARISONS} comparisons`);
  }
}

/**
 * Run a whole comparison.  Recursion can exhaust the call stack before the
 * depth limit does (the caller may already be deep, or a value without matchers
 * may be cyclic); that is a limit like any other, so it is reported as one.
 */
export function bounded<T>(compare: () => T): T {
  try {
    return compare();
  } catch (error) {
    if (error instanceof RangeError && /call stack/i.test(error.message)) {
      throw new ComparisonLimitError("the value is nested too deeply, or is cyclic, for the call stack");
    }
    throw error;
  }
}

/**
 * Pairs taken as equal while comparing.  A cycle or a repeat ends at them: a
 * real difference will be found on the path that is already open.
 */
export type Assumed = Map<object, Set<object>>;

/** What any comparison remembers: its depth, and its assumptions in order. */
export interface Trial {
  depth: number;
  readonly journal: [Assumed, object, object][];
}

/** Assume `a` equals `e`; `false` means that this was assumed already. */
export function assume(state: Trial, assumed: Assumed, a: object, e: object): boolean {
  let partners = assumed.get(a);
  if (partners === undefined) assumed.set(a, (partners = new Set()));
  else if (partners.has(e)) return false;
  partners.add(e);
  state.journal.push([assumed, a, e]);
  return true;
}

/** Descend, or give up.  A Set or Map costs two levels: it takes more stack. */
export function descend(state: Trial, value: object): number {
  const levels = value instanceof Set || value instanceof Map ? 2 : 1;
  state.depth += levels;
  if (state.depth > MAX_COMPARE_DEPTH) throw new ComparisonLimitError(`nested more than ${MAX_COMPARE_DEPTH} levels`);
  return levels;
}

/**
 * A comparison that is allowed to fail, such as one trial pairing of two Set
 * members.  A failure takes back every assumption it made, because any of them
 * may have rested on the guess that was wrong.  A success keeps them: any real
 * failure above reaches either an enclosing trial (which takes them back too) or
 * the top, where everything is thrown away.  This is what makes a comparison of
 * cyclic graphs both sound and linear in the number of distinct pairs.
 */
export function attempt(state: Trial, compare: () => boolean): boolean {
  const mark = state.journal.length;
  const depth = state.depth;
  const result = compare();
  if (!result) {
    for (const [assumed, a, e] of state.journal.splice(mark)) assumed.get(a)!.delete(e);
  }
  state.depth = depth;
  return result;
}

/** The state of one `toEqual`-style walk, shared with the matchers it meets. */
export interface Walk extends Trial {
  readonly budget: Budget;
  /** Exact and subset equality are different claims, so they are kept apart. */
  readonly exact: Assumed;
  readonly subset: Assumed;
}

export function newWalk(budget: Budget): Walk {
  return { budget, depth: 0, exact: new Map(), subset: new Map(), journal: [] };
}

/** What a matcher calls to compare two values, inside `within` if it has one. */
function equalsWithin(within: Walk | undefined, actual: unknown, expected: unknown): boolean {
  const state = within ?? newWalk({ comparisons: 0 });
  const compare = (): boolean => attempt(state, () => walk(actual, expected, false, state));
  return within === undefined ? bounded(compare) : compare();
}

/** Own enumerable keys, symbols included.  Nothing inherited. */
export function ownKeys(value: object): (string | symbol)[] {
  return Reflect.ownKeys(value).filter((key) => Object.prototype.propertyIsEnumerable.call(value, key));
}

/** Element by element (`Object.is`), counted so that large arrays stay bounded. */
export function sameElements(a: ArrayLike<unknown>, e: ArrayLike<unknown>, budget: Budget): boolean {
  if (a.length !== e.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (i % ELEMENTS_PER_COMPARISON === 0) count(budget);
    if (!Object.is(a[i], e[i])) return false;
  }
  return true;
}

/** An error keeps these where `Object.keys` does not look. */
export const ERROR_FIELDS = ["name", "message", "cause", "errors"] as const;

const isError = (v: object): boolean =>
  v instanceof Error || Object.prototype.toString.call(v) === "[object Error]";

/**
 * Whether an asymmetric matcher is reachable anywhere inside `value`: in own
 * keys, `Set` members, `Map` keys and values, and an error's fields.  It walks
 * with its own stack, once per object, so a deep or cyclic value without
 * matchers costs linear time and never hits a limit here.
 */
export function holdsMatcher(value: unknown): boolean {
  const seen = new Set<object>();
  const pending: unknown[] = [value];
  while (pending.length > 0) {
    const item = pending.pop();
    if (isAsymmetric(item)) return true;
    if (typeof item !== "object" || item === null || seen.has(item)) continue;
    seen.add(item);
    if (item instanceof Map) {
      for (const [key, held] of item) pending.push(key, held);
    } else if (item instanceof Set) {
      for (const member of item) pending.push(member);
    } else if (!ArrayBuffer.isView(item)) {
      const fields = item as Record<string | symbol, unknown>;
      for (const key of ownKeys(item)) pending.push(fields[key]);
      if (isError(item)) {
        for (const key of ERROR_FIELDS) pending.push(fields[key]);
      }
    }
  }
  return false;
}

/** A Set member is its own key; a Map entry is found by its key. */
const keyOf = (item: unknown): unknown => (Array.isArray(item) && item.length === 2 ? item[0] : item);

/** Whether a Set member, or a Map entry's key or value, is itself a matcher. */
const isMatcherMember = (item: unknown): boolean =>
  isAsymmetric(item) || (Array.isArray(item) && item.some(isAsymmetric));

/**
 * Give every expected item (of a Set or a Map) its own actual item.  The lists
 * are equally long.  This is bipartite matching: an edge joins an actual and an
 * expected item that compare equal.
 *
 * Equality with matchers is not an equivalence (`any(Number)` accepts both 1 and
 * 2, and a matcher can tell plain-equal values apart, `Buffer` from
 * `Uint8Array`), so no early choice is final:
 *
 *   1. a starting assignment: the identical value, else the first free equal one;
 *   2. for each item still unplaced, an augmenting path over ALL actual items
 *      (Kuhn's algorithm): take a partner, and give its holder another one.
 *
 * Step 2 finds a complete pairing whenever there is one; when no path exists for
 * an item, none will later, so the answer is "no".  The search is a loop, not a
 * recursion, and every step of it is counted against the budget.
 *
 * `equal` is asked about pairs that may well differ, so it must not remember
 * anything from a comparison that failed.
 */
export function pairUp<T>(actual: T[], expected: T[], budget: Budget, equal: (a: T, e: T) => boolean): boolean {
  if (expected.filter(isMatcherMember).length > MAX_MATCHER_MEMBERS) {
    throw new ComparisonLimitError(`more than ${MAX_MATCHER_MEMBERS} matcher members need searching`);
  }
  const size = actual.length;
  const owner = new Array<number>(size).fill(-1); // actual index -> expected index
  const match = new Array<number>(size).fill(-1); // expected index -> actual index
  const free = new Set(actual.keys());
  const give = (i: number, j: number): void => {
    owner[i] = j;
    match[j] = i;
    free.delete(i);
  };
  const edge = (i: number, j: number): boolean => {
    count(budget);
    return equal(actual[i], expected[j]);
  };

  const position = new Map<unknown, number>(actual.map((item, i) => [keyOf(item), i]));
  expected.forEach((wanted, j) => {
    const at = position.get(keyOf(wanted));
    if (at !== undefined && free.has(at) && edge(at, j)) return give(at, j);
    for (const i of free) {
      if (edge(i, j)) return give(i, j);
    }
  });

  // Edges asked for more than once are remembered, from here on only.
  const known = new Map<number, boolean>();
  const remembered = (i: number, j: number): boolean => {
    count(budget);
    let answer = known.get(i * size + j);
    if (answer === undefined) known.set(i * size + j, (answer = equal(actual[i], expected[j])));
    return answer;
  };

  /** Breadth-first search for an augmenting path from the unplaced `root`. */
  const augment = (root: number): boolean => {
    const from = new Map<number, number>(); // actual index -> expected index that reached it
    const queue = [root];
    for (let head = 0; head < queue.length; head++) {
      const j = queue[head];
      for (let i = 0; i < size; i++) {
        // The starting pass already found `root` unequal to every free item.
        if (from.has(i) || (j === root && owner[i] === -1) || !remembered(i, j)) continue;
        from.set(i, j);
        if (owner[i] !== -1) {
          queue.push(owner[i]);
          continue;
        }
        // A free actual item: shift every pairing along the path by one.
        for (let at = i; at !== -1; ) {
          const taker = from.get(at)!;
          const previous = match[taker];
          give(at, taker);
          at = previous;
        }
        return true;
      }
    }
    return false;
  };
  return match.every((at, j) => at !== -1 || augment(j));
}

/**
 * Structural equality with asymmetric matchers.
 *
 * `subset = false` is `toEqual`; `subset = true` is `toMatchObject` (every key
 * of the expected plain object must match, extra actual keys are ignored;
 * arrays must still have equal length and match element-wise as subsets).
 */
export function equalsDeep(actual: unknown, expected: unknown, subset: boolean): boolean {
  return bounded(() => {
    if (!subset && !holdsMatcher(expected) && !holdsMatcher(actual)) {
      return valuesEqual(toValue(actual), toValue(expected));
    }
    return walk(actual, expected, subset, newWalk({ comparisons: 0 }));
  });
}

const isObject = (v: unknown): v is object => typeof v === "object" && v !== null;

function walk(a: unknown, e: unknown, subset: boolean, state: Walk): boolean {
  count(state.budget);
  const matcher = isAsymmetric(e) ? e : isAsymmetric(a) ? a : undefined;
  const other = matcher === e ? a : e;

  if (!isObject(a) || !isObject(e)) {
    if (matcher !== undefined) return matcher.asymmetricMatch(other, state);
    // The same value needs no encoding, which is by far the common case.
    if (Object.is(a, e)) return true;
    // An object never equals a primitive or a function; do not encode it.
    return !isObject(a) && !isObject(e) && valuesEqual(toValue(a), toValue(e));
  }

  // Cycle guard: a pair already being compared is assumed equal.  Matchers are
  // guarded too: a sample may contain the matcher that holds it.
  if (!assume(state, subset ? state.subset : state.exact, a, e)) return true;
  const levels = descend(state, e);
  const result =
    matcher !== undefined ? matcher.asymmetricMatch(other, state) : walkObjects(a, e, subset, state);
  state.depth -= levels;
  return result;
}

function walkObjects(a: object, e: object, subset: boolean, state: Walk): boolean {
  // A Set or Map is compared exactly, also inside `toMatchObject`.
  const pair = <T>(left: T[], right: T[], equal: (x: T, y: T) => boolean): boolean =>
    left.length === right.length && pairUp(left, right, state.budget, (x, y) => attempt(state, () => equal(x, y)));
  if (a instanceof Set && e instanceof Set) {
    return pair<unknown>([...a], [...e], (x, y) => walk(x, y, false, state));
  }
  if (a instanceof Map && e instanceof Map) {
    return pair<[unknown, unknown]>(
      [...(a as Map<unknown, unknown>)],
      [...(e as Map<unknown, unknown>)],
      (x, y) => walk(x[0], y[0], false, state) && walk(x[1], y[1], false, state),
    );
  }
  if (Array.isArray(e)) {
    if (!Array.isArray(a) || a.length !== e.length) return false;
    // By index: `every` would skip a hole in `e` and accept anything there.
    for (let i = 0; i < e.length; i++) {
      if (!walk(a[i], e[i], subset, state)) return false;
    }
    return true;
  }
  if (Array.isArray(a)) return false;
  const rec = a as Record<string, unknown>;
  const exp = e as Record<string, unknown>;
  if (subset && isPlainObject(e)) return Object.keys(e).every((k) => k in rec && walk(rec[k], exp[k], true, state));
  // From here the two must be of one kind: `{}` is not a Set, a Map or bytes.
  if (a instanceof Set || e instanceof Set || a instanceof Map || e instanceof Map) return false;
  if (a instanceof Uint8Array || e instanceof Uint8Array) {
    return a instanceof Uint8Array && e instanceof Uint8Array && sameElements(a, e, state.budget);
  }
  const eKeys = Object.keys(e);
  if (Object.keys(a).length !== eKeys.length) return false;
  // Exact equality compares own keys only. `k in rec` would also accept an
  // inherited key such as `constructor`, so `{x: 1}` would equal
  // `{constructor: expect.anything()}` (same own-key count, inherited match).
  return eKeys.every((k) => Object.hasOwn(rec, k) && walk(rec[k], exp[k], false, state));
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
