import { valuesEqual, toValue } from "./deep_equal.js";
import { asymmetric, equalsDeep, formatValue, isAsymmetric, type AsymmetricMatcher } from "./equality.js";
import { callOrderOk, isMockFunction, type Mock } from "./mock.js";
import { strictEquals } from "./strict_equal.js";
import { assertionMustFail, NEVER_PASS_MESSAGE } from "./sabotage.js";

export class AssertionError extends Error {
  readonly actual: unknown;
  readonly expected: unknown;

  constructor(message: string, actual?: unknown, expected?: unknown) {
    super(message);
    this.name = "AssertionError";
    this.actual = actual;
    this.expected = expected;
  }
}

/**
 * Constructor type accepted by `toBeInstanceOf` and `toThrow`.
 *
 * Constructor parameter positions are contravariant under `strict: true`
 * (`strictFunctionTypes`). Typing parameters as `...args: unknown[]` rejects
 * constructors with narrower parameter lists (such as `RangeError(message?: string)`
 * or `CustomError(code: number, detail: string)`), because `unknown` is not
 * assignable to `string | undefined` or `number`. Using `...args: never[]`
 * matches every parameter list (since `never` is assignable to every type), and
 * `abstract` allows abstract base classes in `instanceof` assertions as well as
 * concrete constructors.
 */
export type Constructor<T = unknown> = abstract new (...args: never[]) => T;

export interface MatcherResult {
  pass: boolean;
  message: string;
  actual?: unknown;
  expected?: unknown;
}

/** A result whose message is written only if it is needed. */
type Pending = Omit<MatcherResult, "message"> & { message: string | (() => string); worded?: boolean };

/** What a matcher added by {@link createExpect} may read from `this`. */
export interface MatcherContext {
  readonly isNot: boolean;
  readonly promise: string;
  equals(a: unknown, b: unknown): boolean;
  readonly utils: typeof MATCHER_UTILS;
}

export type CustomMatcher = (this: MatcherContext, actual: any, ...args: any[]) => any;

/** The few message helpers that jest-dom's matchers call when they fail. */
const describe = (value: unknown): string => formatValue(value);
const asIs = (text: string): string => text;
const MATCHER_UTILS = Object.freeze({
  RECEIVED_COLOR: asIs,
  EXPECTED_COLOR: asIs,
  stringify: describe,
  printReceived: describe,
  printExpected: describe,
  matcherHint: (name: string, received = "received", expected = "expected"): string =>
    `expect(${received}).${name}(${expected})`,
  diff: (expected: unknown, received: unknown): string => `expected ${describe(expected)}, got ${describe(received)}`,
});

export class Expectation<T = unknown> {
  private readonly isNot: boolean;

  constructor(protected readonly actual: T, isNot = false) {
    this.isNot = isNot;
  }

  get not(): Expectation<T> {
    // The same class, so that `createExpect`'s matchers stay after `.not`.
    const Same = this.constructor as typeof Expectation;
    return new Same(this.actual, !this.isNot);
  }

  /** Await the promise, then apply the next matcher to its fulfilment value. */
  get resolves(): AsyncMatchers<T> {
    return makeAsync(this.constructor as typeof Expectation, this.actual, "resolves", this.isNot) as AsyncMatchers<T>;
  }

  /** Await the promise's rejection, then apply the next matcher to the reason. */
  get rejects(): AsyncMatchers<T> {
    return makeAsync(this.constructor as typeof Expectation, this.actual, "rejects", this.isNot) as AsyncMatchers<T>;
  }

  // `message` may be a function: describing a value runs its getters and
  // `toJSON`, which a passing assertion must not do.
  private assert(result: Pending): void {
    // Sabotage beats the real verdict, negated or not (see sabotage.ts).
    if (assertionMustFail()) {
      throw new AssertionError(NEVER_PASS_MESSAGE, result.actual, result.expected);
    }
    const passed = this.isNot ? !result.pass : result.pass;
    if (!passed) {
      const text = typeof result.message === "function" ? result.message() : result.message;
      const msg = this.isNot && result.worded !== true ? `not ${text}` : text;
      throw new AssertionError(msg, result.actual, result.expected);
    }
  }

  /**
   * Run a matcher added by {@link createExpect}. Its answer goes through the
   * same verdict path as a built-in matcher's, so sabotage and `.not` apply.
   */
  protected custom(matcher: CustomMatcher, args: readonly unknown[]): void {
    const context = Object.freeze({ isNot: this.isNot, promise: "", equals: (a: unknown, b: unknown): boolean => equalsDeep(a, b, false), utils: MATCHER_UTILS });
    const result = matcher.call(context, this.actual, ...args);
    // An asynchronous or malformed answer has no `pass`, which `.not` would
    // take for a failed match and accept.
    if (isThenable(result) || typeof result?.pass !== "boolean") {
      throw new AssertionError("a custom matcher must return { pass: boolean, message } at once", this.actual);
    }
    this.assert({
      pass: result.pass,
      // A custom matcher words its own negation, so none is added here.
      worded: true,
      message: () => `${typeof result.message === "function" ? result.message() : result.message}`,
      actual: this.actual,
      expected: args[0],
    });
  }

  toBe(expected: unknown): void {
    const pass = Object.is(this.actual, expected);
    this.assert({
      pass,
      message: () => `expected ${String(this.actual)} to be ${String(expected)}`,
      actual: this.actual,
      expected,
    });
  }

  toEqual(expected: unknown): void {
    // equalsDeep == valuesEqual(toValue(..)) unless an asymmetric matcher is involved.
    const pass = equalsDeep(this.actual, expected, false);
    this.assert({
      pass,
      message: () => `expected ${formatValue(this.actual)} to equal ${formatValue(expected)}`,
      actual: this.actual,
      expected,
    });
  }

  /** Like `toEqual`, but type, prototype, holes and `undefined` all count (strict_equal.ts). */
  toStrictEqual(expected: unknown): void {
    this.assert({
      pass: strictEquals(this.actual, expected),
      message: () => `expected ${formatValue(this.actual)} to strictly equal ${formatValue(expected)}`,
      actual: this.actual,
      expected,
    });
  }

  toBeTruthy(): void {
    const pass = Boolean(this.actual);
    this.assert({
      pass,
      message: () => `expected ${String(this.actual)} to be truthy`,
      actual: this.actual,
    });
  }

  toBeFalsy(): void {
    const pass = !this.actual;
    this.assert({
      pass,
      message: () => `expected ${String(this.actual)} to be falsy`,
      actual: this.actual,
    });
  }

  toBeNull(): void {
    const pass = this.actual === null;
    this.assert({
      pass,
      message: () => `expected ${String(this.actual)} to be null`,
      actual: this.actual,
      expected: null,
    });
  }

  toBeUndefined(): void {
    const pass = this.actual === undefined;
    this.assert({
      pass,
      message: () => `expected ${String(this.actual)} to be undefined`,
      actual: this.actual,
      expected: undefined,
    });
  }

  toBeDefined(): void {
    const pass = this.actual !== undefined;
    this.assert({
      pass,
      message: () => `expected value to be defined`,
      actual: this.actual,
    });
  }

  toBeInstanceOf(cls: Constructor): void {
    const pass = this.actual instanceof cls;
    this.assert({
      pass,
      message: () => `expected value to be instance of ${(cls as { name?: string }).name ?? "Function"}`,
      actual: this.actual,
    });
  }

  toBeNaN(): void {
    const pass = typeof this.actual === "number" && Number.isNaN(this.actual);
    this.assert({
      pass,
      message: () => `expected ${String(this.actual)} to be NaN`,
      actual: this.actual,
    });
  }

  toBeGreaterThan(n: number | bigint): void {
    const pass = (this.actual as number | bigint) > n;
    this.assert({
      pass,
      message: () => `expected ${String(this.actual)} > ${String(n)}`,
      actual: this.actual,
      expected: n,
    });
  }

  toBeGreaterThanOrEqual(n: number | bigint): void {
    const pass = (this.actual as number | bigint) >= n;
    this.assert({
      pass,
      message: () => `expected ${String(this.actual)} >= ${String(n)}`,
      actual: this.actual,
      expected: n,
    });
  }

  toBeLessThan(n: number | bigint): void {
    const pass = (this.actual as number | bigint) < n;
    this.assert({
      pass,
      message: () => `expected ${String(this.actual)} < ${String(n)}`,
      actual: this.actual,
      expected: n,
    });
  }

  toBeLessThanOrEqual(n: number | bigint): void {
    const pass = (this.actual as number | bigint) <= n;
    this.assert({
      pass,
      message: () => `expected ${String(this.actual)} <= ${String(n)}`,
      actual: this.actual,
      expected: n,
    });
  }

  toBeCloseTo(expected: number, precision = 2): void {
    const tolerance = Math.pow(10, -precision) / 2;
    const pass = Math.abs((this.actual as number) - expected) < tolerance;
    this.assert({
      pass,
      message: () => `expected ${String(this.actual)} to be close to ${String(expected)} within tolerance ${tolerance}`,
      actual: this.actual,
      expected,
    });
  }

  toContain(item: unknown): void {
    let pass = false;
    if (typeof this.actual === "string" && typeof item === "string") {
      pass = this.actual.includes(item);
    } else if (Array.isArray(this.actual)) {
      const itemVal = toValue(item);
      pass = this.actual.some((x) => valuesEqual(toValue(x), itemVal));
    } else if (this.actual instanceof Set) {
      const itemVal = toValue(item);
      pass = Array.from(this.actual).some((x) => valuesEqual(toValue(x), itemVal));
    } else if (this.actual instanceof Map) {
      const itemVal = toValue(item);
      pass = Array.from(this.actual.keys()).some((k) => valuesEqual(toValue(k), itemVal));
    }
    this.assert({
      pass,
      message: () => `expected collection to contain ${String(item)}`,
      actual: this.actual,
      expected: item,
    });
  }

  toHaveLength(expectedLength: number): void {
    const actualLen = (this.actual as { length?: number })?.length;
    const pass = actualLen === expectedLength;
    this.assert({
      pass,
      message: () => `expected length ${expectedLength}, got ${actualLen}`,
      actual: actualLen,
      expected: expectedLength,
    });
  }

  toThrow(expected?: string | RegExp | Error | AsymmetricMatcher | Constructor<Error>): void {
    if (typeof this.actual !== "function") {
      throw new AssertionError("toThrow() requires a function", this.actual);
    }
    let threw = false;
    let caught: unknown = null;
    try {
      (this.actual as () => void)();
    } catch (err) {
      threw = true;
      caught = err;
    }

    if (!threw) {
      this.assert({
        pass: false,
        message: "expected function to throw an error, but it returned normally",
      });
      return;
    }

    if (expected === undefined) {
      this.assert({ pass: true, message: "function threw an error" });
      return;
    }

    const errMessage = caught instanceof Error ? caught.message : String(caught);

    if (typeof expected === "string") {
      const pass = errMessage.includes(expected);
      this.assert({
        pass,
        message: () => `expected error message to include ${JSON.stringify(expected)}, got ${JSON.stringify(errMessage)}`,
        actual: errMessage,
        expected,
      });
    } else if (expected instanceof RegExp) {
      const pass = expected.test(errMessage);
      this.assert({
        pass,
        message: () => `expected error message to match ${String(expected)}, got ${JSON.stringify(errMessage)}`,
        actual: errMessage,
        expected: String(expected),
      });
    } else if (typeof expected === "function") {
      const pass = caught instanceof expected;
      this.assert({
        pass,
        message: () => `expected error to be instance of ${(expected as { name?: string }).name ?? "Error"}`,
        actual: caught,
      });
    } else if (isAsymmetric(expected)) {
      this.assert({
        pass: expected.asymmetricMatch(caught),
        message: () => `expected thrown value to match ${expected.describe()}, got ${formatValue(caught)}`,
        actual: caught,
      });
    } else if (expected instanceof Error) {
      // Vitest compares the message of the thrown error with the given error.
      const pass = caught instanceof Error && caught.message === expected.message;
      this.assert({
        pass,
        message: () => `expected error message ${JSON.stringify(expected.message)}, got ${JSON.stringify(errMessage)}`,
        actual: errMessage,
        expected: expected.message,
      });
    } else {
      throw new AssertionError(`toThrow() does not understand argument ${formatValue(expected)}`);
    }
  }

  /** Alias of `toThrow`, as in Vitest/Jest. */
  toThrowError(expected?: string | RegExp | Error | AsymmetricMatcher | Constructor<Error>): void {
    this.toThrow(expected);
  }

  // ---- Added for Vitest/Jest parity (TF01a section 7) ----

  toMatch(expected: string | RegExp): void {
    const isStr = typeof this.actual === "string";
    const pass =
      isStr &&
      (typeof expected === "string"
        ? (this.actual as string).includes(expected)
        : new RegExp(expected).test(this.actual as string));
    this.assert({
      pass,
      message: () => isStr
        ? `expected ${formatValue(this.actual)} to match ${String(expected)}`
        : `expected a string for toMatch, got ${formatValue(this.actual)}`,
      actual: this.actual,
      expected: String(expected),
    });
  }

  toMatchObject(expected: object): void {
    const pass =
      typeof this.actual === "object" && this.actual !== null && equalsDeep(this.actual, expected, true);
    this.assert({
      pass,
      message: () => `expected ${formatValue(this.actual)} to match object ${formatValue(expected)}`,
      actual: this.actual,
      expected,
    });
  }

  toContainEqual(item: unknown): void {
    const items = Array.isArray(this.actual)
      ? this.actual
      : this.actual instanceof Set
        ? Array.from(this.actual)
        : null;
    const pass = items !== null && items.some((x) => equalsDeep(x, item, false));
    this.assert({
      pass,
      message: () => `expected ${formatValue(this.actual)} to contain an item equal to ${formatValue(item)}`,
      actual: this.actual,
      expected: item,
    });
  }

  /** `path` is `"a.b[0].c"` or `["a", "b", 0, "c"]`; an optional value is compared like `toEqual`. */
  toHaveProperty(path: string | readonly (string | number)[], ...value: [] | [unknown]): void {
    const keys = typeof path === "string" ? parsePath(path) : path.map(String);
    let cur: unknown = this.actual;
    let found = cur !== null && cur !== undefined;
    for (const k of keys) {
      if (!found || (typeof cur !== "object" && typeof cur !== "function" && typeof cur !== "string")) {
        found = false;
        break;
      }
      if (!(k in Object(cur))) {
        found = false;
        break;
      }
      cur = (cur as Record<string, unknown>)[k];
    }
    const pass = found && (value.length === 0 || equalsDeep(cur, value[0], false));
    this.assert({
      pass,
      message: () => found && value.length > 0
        ? `expected property ${keys.join(".")} to equal ${formatValue(value[0])}, got ${formatValue(cur)}`
        : `expected ${formatValue(this.actual)} to have property ${keys.join(".")}`,
      actual: found ? cur : undefined,
      expected: value[0],
    });
  }

  toBeTypeOf(type: "string" | "number" | "bigint" | "boolean" | "symbol" | "undefined" | "object" | "function"): void {
    this.assert({
      pass: typeof this.actual === type,
      message: () => `expected typeof ${formatValue(this.actual)} to be ${type}`,
      actual: typeof this.actual,
      expected: type,
    });
  }

  // ---- Mock-call matchers (see mock.ts) ----

  private mockState(name: string): Mock["mock"] {
    if (!isMockFunction(this.actual)) {
      throw new AssertionError(`${name}() requires a mock function created by fn() or spyOn()`, this.actual);
    }
    return this.actual.mock;
  }

  toHaveBeenCalled(): void {
    const n = this.mockState("toHaveBeenCalled").calls.length;
    this.assert({ pass: n > 0, message: () => `expected mock to have been called (called ${n} times)`, actual: n });
  }

  toHaveBeenCalledTimes(times: number): void {
    const n = this.mockState("toHaveBeenCalledTimes").calls.length;
    this.assert({
      pass: n === times,
      message: () => `expected mock to have been called ${times} times, got ${n}`,
      actual: n,
      expected: times,
    });
  }

  toHaveBeenCalledOnce(): void {
    this.toHaveBeenCalledTimes(1);
  }

  toHaveBeenCalledWith(...args: unknown[]): void {
    const calls = this.mockState("toHaveBeenCalledWith").calls;
    const pass = calls.some((c) => equalsDeep(c, args, false));
    this.assert({
      pass,
      message: () => `expected mock to have been called with ${formatValue(args)}; calls: ${formatValue(calls)}`,
      actual: calls,
      expected: args,
    });
  }

  toHaveBeenLastCalledWith(...args: unknown[]): void {
    const calls = this.mockState("toHaveBeenLastCalledWith").calls;
    const last = calls[calls.length - 1];
    this.assert({
      pass: last !== undefined && equalsDeep(last, args, false),
      message: () => `expected last call to be ${formatValue(args)}, got ${formatValue(last)}`,
      actual: last,
      expected: args,
    });
  }

  /** `n` is 1-based, as in Vitest. */
  toHaveBeenNthCalledWith(n: number, ...args: unknown[]): void {
    const calls = this.mockState("toHaveBeenNthCalledWith").calls;
    const nth = calls[n - 1];
    this.assert({
      pass: nth !== undefined && equalsDeep(nth, args, false),
      message: () => `expected call ${n} to be ${formatValue(args)}, got ${formatValue(nth)}`,
      actual: nth,
      expected: args,
    });
  }

  /** The first call of this spy happened before the first call of `other` (global invocation order). */
  toHaveBeenCalledBefore(other: Mock): void {
    this.mockState("toHaveBeenCalledBefore");
    const r = callOrderOk([this.actual as Mock, other]);
    this.assert({ pass: r.ok, message: () => `expected spy to have been called before the other spy (${r.detail})` });
  }
}

function parsePath(path: string): string[] {
  const keys: string[] = [];
  for (const part of path.split(".")) {
    const m = /^([^[\]]*)((?:\[\d+\])*)$/.exec(part);
    if (m === null) {
      keys.push(part);
      continue;
    }
    if (m[1] !== "") keys.push(m[1]);
    for (const idx of m[2].matchAll(/\[(\d+)\]/g)) keys.push(idx[1]);
  }
  return keys;
}

// ---- .resolves / .rejects ----

/** Is `name` a matcher of this class, built in or added? */
function isMatcher(kind: typeof Expectation, name: string): boolean {
  if (!name.startsWith("to")) return false;
  return Object.hasOwn(Expectation.prototype, name) || Object.hasOwn(kind.prototype, name);
}

type MatcherName = Exclude<{ [K in keyof Expectation]: K }[keyof Expectation], "not" | "resolves" | "rejects">;

/** The matchers of `Expectation`, each returning a promise (await it!). */
export type AsyncMatchers<T = unknown> = {
  [K in MatcherName]: (...args: Parameters<Expectation<T>[K]>) => Promise<void>;
} & { readonly not: AsyncMatchers<T> };

function isThenable(v: unknown): v is PromiseLike<unknown> {
  return typeof v === "object" && v !== null && typeof (v as { then?: unknown }).then === "function";
}

function makeAsync(
  kind: typeof Expectation,
  actual: unknown,
  mode: "resolves" | "rejects",
  isNot: boolean,
): AsyncMatchers {
  return new Proxy({} as AsyncMatchers, {
    get(_t, prop) {
      if (prop === "not") return makeAsync(kind, actual, mode, !isNot);
      if (typeof prop !== "string" || !isMatcher(kind, prop)) return undefined;
      return async (...args: unknown[]): Promise<void> => {
        if (!isThenable(actual)) {
          throw new AssertionError(`.${mode} requires a promise, got ${formatValue(actual)}`, actual);
        }
        let settled: unknown;
        if (mode === "resolves") {
          try {
            settled = await actual;
          } catch (err) {
            throw new AssertionError(`expected promise to resolve, but it rejected with ${formatValue(err)}`, err);
          }
        } else {
          let resolved = false;
          try {
            settled = await actual;
            resolved = true;
          } catch (err) {
            settled = err;
          }
          if (resolved) {
            throw new AssertionError(`expected promise to reject, but it resolved with ${formatValue(settled)}`, settled);
          }
          if (prop === "toThrow" || prop === "toThrowError") {
            // For `.rejects`, the rejection reason plays the role of the thrown value.
            const reason = settled;
            settled = () => {
              throw reason;
            };
          }
        }
        const target = new kind(settled, isNot) as unknown as Record<string, (...a: unknown[]) => void>;
        target[prop](...args);
      };
    },
  });
}

export interface ExpectFunction {
  <T>(actual: T): Expectation<T>;
  /** Matches any value of that constructor/primitive type (`expect.any(Number)`). */
  any(ctor: unknown): AsymmetricMatcher;
  anything(): AsymmetricMatcher;
  objectContaining(sample: Record<string, unknown>): AsymmetricMatcher;
  arrayContaining(sample: readonly unknown[]): AsymmetricMatcher;
  stringContaining(needle: string): AsymmetricMatcher;
  stringMatching(pattern: string | RegExp): AsymmetricMatcher;
  /** Fail the current test with a message. */
  fail(message?: string): never;
}

function expectFor<E>(make: (actual: unknown) => Expectation): E {
  return Object.assign((actual: unknown): Expectation => make(actual), asymmetric, {
    fail(message?: string): never {
      assertionMustFail(); // always throws anyway; counted as an assertion
      throw new AssertionError(message ?? "expect.fail()");
    },
  }) as E;
}

export const expect: ExpectFunction = expectFor((actual) => new Expectation(actual));

/** The added matchers as methods: the received value is already bound. */
export type Added<M> = {
  [K in keyof M]: M[K] extends (actual: any, ...args: infer A) => any ? (...args: A) => void : never;
};

export type ExtendedExpect<M> = {
  <T>(actual: T): Expectation<T> & Added<M> & { readonly not: Expectation<T> & Added<M> };
} & ExpectFunction;

/** Names a matcher may not take: they would replace or bypass an assertion. */
const RESERVED: readonly string[] = ["not", "resolves", "rejects", "then", "constructor", "__proto__"];

/**
 * A new, frozen `expect` that also has `matchers`, such as those of
 * `@testing-library/jest-dom/matchers`. Nothing shared is changed: the
 * matchers go on a new subclass of `Expectation` (CI-S16 R6).
 *
 * ```ts
 * import * as dom from "@testing-library/jest-dom/matchers";
 * const expect = createExpect(dom);
 * ```
 *
 * A name that `Expectation` or `expect` already has, inherited ones included,
 * is refused, so that an added matcher cannot weaken an assertion.
 */
export function createExpect<M extends object>(matchers: M): ExtendedExpect<M> {
  class Extended<T> extends Expectation<T> {}
  for (const name of Object.keys(matchers)) {
    const matcher = (matchers as Record<string, unknown>)[name];
    if (RESERVED.includes(name) || name in Expectation.prototype || name in expect || !name.startsWith("to")) {
      throw new TypeError(`createExpect: the name ${JSON.stringify(name)} is not free for a matcher`);
    }
    if (typeof matcher !== "function") throw new TypeError(`createExpect: ${name} is not a function`);
    Object.defineProperty(Extended.prototype, name, {
      value: function (this: Extended<unknown>, ...args: unknown[]): void {
        this.custom(matcher as CustomMatcher, args);
      },
      enumerable: false,
    });
  }
  Object.freeze(Extended.prototype);
  Object.freeze(Extended);
  return Object.freeze(expectFor<ExtendedExpect<M>>((actual) => new Extended(actual)));
}

// CI-S16 R5: the owner defends its public objects.  A consumer that assigns
// `Expectation.prototype.x = ...` or `expect.x = ...` now fails at the patch
// site (TypeError in strict mode) instead of breaking later when this file
// changes.  Add the matcher here, or write a standalone helper.  Constructors
// AND prototypes are frozen explicitly: `Object.freeze(Ctor)` does not freeze
// `Ctor.prototype`.
Object.freeze(AssertionError.prototype);
Object.freeze(AssertionError);
Object.freeze(Expectation.prototype);
Object.freeze(Expectation);
Object.freeze(expect);
Object.freeze(createExpect);

/**
 * Assert that the spies were first called in the given order, using the
 * process-wide invocation counter recorded by `fn()`/`spyOn()`.  This is the
 * tool for "component A calls component B before C" wiring tests.
 */
export function expectCallOrder(...spiesInOrder: Mock[]): void {
  const r = callOrderOk(spiesInOrder);
  if (assertionMustFail()) throw new AssertionError(NEVER_PASS_MESSAGE);
  if (!r.ok) throw new AssertionError(`expected spies to be called in order: ${r.detail}`);
}
