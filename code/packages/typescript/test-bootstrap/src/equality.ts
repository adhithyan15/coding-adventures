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
 * Leaves (numbers, strings, Sets, Maps, bytes...) are always delegated back to
 * `valuesEqual(toValue(a), toValue(b))`, so there is exactly one definition of
 * "equal" for leaves.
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

/** True when an asymmetric matcher is reachable through arrays, plain objects or Map values. */
function containsAsymmetric(v: unknown, seen = new Set<object>()): boolean {
  if (isAsymmetric(v)) return true;
  if (typeof v !== "object" || v === null || seen.has(v)) return false;
  seen.add(v);
  if (Array.isArray(v)) return v.some((x) => containsAsymmetric(x, seen));
  if (v instanceof Map) return Array.from(v.values()).some((x) => containsAsymmetric(x, seen));
  if (isPlainObject(v)) return Object.values(v).some((x) => containsAsymmetric(x, seen));
  return false;
}

/**
 * Structural equality with asymmetric matchers.
 *
 * `subset = false` is `toEqual`; `subset = true` is `toMatchObject` (every key
 * of the expected plain object must match, extra actual keys are ignored;
 * arrays must still have equal length and match element-wise as subsets).
 */
export function equalsDeep(actual: unknown, expected: unknown, subset: boolean): boolean {
  if (!subset && !containsAsymmetric(expected) && !containsAsymmetric(actual)) {
    return valuesEqual(toValue(actual), toValue(expected));
  }
  return walk(actual, expected, subset, new Map());
}

function walk(
  a: unknown,
  e: unknown,
  subset: boolean,
  inProgress: Map<object, Set<object>>,
): boolean {
  if (isAsymmetric(e)) return e.asymmetricMatch(a);
  if (isAsymmetric(a)) return a.asymmetricMatch(e);

  const bothObjects = typeof a === "object" && a !== null && typeof e === "object" && e !== null;
  if (bothObjects) {
    // Cycle guard: a pair already being compared is assumed equal.
    const seenE = inProgress.get(a as object);
    if (seenE?.has(e as object)) return true;
    if (seenE) seenE.add(e as object);
    else inProgress.set(a as object, new Set([e as object]));
  }

  if (Array.isArray(e)) {
    if (!Array.isArray(a) || a.length !== e.length) return false;
    return e.every((x, i) => walk(a[i], x, subset, inProgress));
  }
  if (e instanceof Map && a instanceof Map && !subset) {
    if (a.size !== e.size) return false;
    for (const [k, ev] of e) {
      if (!a.has(k)) return false;
      if (!walk(a.get(k), ev, subset, inProgress)) return false;
    }
    return true;
  }
  if (isPlainObject(e)) {
    if (typeof a !== "object" || a === null || Array.isArray(a)) return false;
    const rec = a as Record<string, unknown>;
    const eKeys = Object.keys(e);
    if (subset) return eKeys.every((k) => k in rec && walk(rec[k], e[k], subset, inProgress));
    const aKeys = Object.keys(rec);
    if (aKeys.length !== eKeys.length) return false;
    // Exact equality compares own keys only. `k in rec` would also accept an
    // inherited key such as `constructor`, so `{x: 1}` would equal
    // `{constructor: expect.anything()}` (same own-key count, inherited match).
    return eKeys.every((k) => Object.hasOwn(rec, k) && walk(rec[k], e[k], subset, inProgress));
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
