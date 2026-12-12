import {
  AssertionError,
  afterAll,
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect as baseExpect,
  it,
  test,
  vi as baseVi,
  valuesEqual,
  toValue,
  type MockFn,
} from "@coding-adventures/test-bootstrap";

export { afterAll, afterEach, beforeAll, beforeEach, describe, it, test };

interface AsymmetricMatcher {
  readonly __asymmetricMatcher: true;
  matches(actual: unknown): boolean;
  describe(): string;
}

function isAsymmetricMatcher(value: unknown): value is AsymmetricMatcher {
  return (
    typeof value === "object" &&
    value !== null &&
    (value as Partial<AsymmetricMatcher>).__asymmetricMatcher === true
  );
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function matchSubset(actual: unknown, expected: unknown): boolean {
  if (isAsymmetricMatcher(expected)) {
    return expected.matches(actual);
  }
  if (Array.isArray(expected)) {
    if (!Array.isArray(actual) || actual.length !== expected.length) return false;
    for (let i = 0; i < expected.length; i += 1) {
      if (!matchSubset(actual[i], expected[i])) return false;
    }
    return true;
  }
  if (isPlainObject(expected)) {
    if (typeof actual !== "object" || actual === null || Array.isArray(actual)) return false;
    const record = actual as Record<string, unknown>;
    for (const [key, value] of Object.entries(expected)) {
      if (!matchSubset(record[key], value)) return false;
    }
    return true;
  }
  return valuesEqual(toValue(actual), toValue(expected));
}

function matchValue(actual: unknown, expected: unknown): boolean {
  if (isAsymmetricMatcher(expected)) {
    return expected.matches(actual);
  }
  return valuesEqual(toValue(actual), toValue(expected));
}

function formatThrown(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

class CompatExpectation<T = unknown> {
  private readonly actual: T;
  private readonly isNot: boolean;

  constructor(actual: T, isNot = false) {
    this.actual = actual;
    this.isNot = isNot;
  }

  get not(): CompatExpectation<T> {
    return new CompatExpectation(this.actual, !this.isNot);
  }

  private get base() {
    const inner = baseExpect(this.actual);
    return this.isNot ? inner.not : inner;
  }

  private assert(pass: boolean, message: string): void {
    const ok = this.isNot ? !pass : pass;
    if (!ok) {
      throw new AssertionError(this.isNot ? `not ${message}` : message, this.actual);
    }
  }

  toBe(expected: unknown): void { this.base.toBe(expected); }
  toEqual(expected: unknown): void { this.base.toEqual(expected); }
  toStrictEqual(expected: unknown): void { this.base.toStrictEqual(expected); }
  toBeTruthy(): void { this.base.toBeTruthy(); }
  toBeFalsy(): void { this.base.toBeFalsy(); }
  toBeNull(): void { this.base.toBeNull(); }
  toBeUndefined(): void { this.base.toBeUndefined(); }
  toBeDefined(): void { this.base.toBeDefined(); }
  toBeInstanceOf(cls: new (...args: never[]) => unknown): void {
    this.base.toBeInstanceOf(cls as unknown as new (...args: unknown[]) => unknown);
  }
  toBeNaN(): void { this.base.toBeNaN(); }
  toBeGreaterThan(n: number | bigint): void { this.base.toBeGreaterThan(n); }
  toBeGreaterThanOrEqual(n: number | bigint): void { this.base.toBeGreaterThanOrEqual(n); }
  toBeLessThan(n: number | bigint): void { this.base.toBeLessThan(n); }
  toBeLessThanOrEqual(n: number | bigint): void { this.base.toBeLessThanOrEqual(n); }
  toBeCloseTo(expected: number, precision = 2): void { this.base.toBeCloseTo(expected, precision); }
  toContain(item: unknown): void { this.base.toContain(item); }
  toHaveLength(expectedLength: number): void { this.base.toHaveLength(expectedLength); }
  toThrow(expected?: string | RegExp | Error | (new (...args: never[]) => Error)): void {
    this.base.toThrow(expected as string | RegExp | Error | (new (...args: unknown[]) => Error));
  }

  toMatch(pattern: string | RegExp): void {
    const text = String(this.actual);
    const pass = typeof pattern === "string" ? text.includes(pattern) : pattern.test(text);
    this.assert(pass, `expected ${JSON.stringify(text)} to match ${String(pattern)}`);
  }

  toMatchObject(expected: Record<string, unknown> | readonly unknown[]): void {
    const pass = matchSubset(this.actual, expected);
    this.assert(pass, `expected value to match object ${JSON.stringify(expected)}`);
  }

  private calls(): unknown[][] {
    const fn = this.actual as Partial<MockFn<unknown[], unknown>>;
    if (typeof fn !== "function" || !fn.mock || !Array.isArray(fn.mock.calls)) {
      throw new AssertionError("expected a mock function created via vi.fn / vi.spyOn", this.actual);
    }
    return fn.mock.calls;
  }

  toHaveBeenCalled(): void {
    const count = this.calls().length;
    this.assert(count > 0, `expected mock to have been called, got ${count} calls`);
  }

  toHaveBeenCalledTimes(expectedCount: number): void {
    const count = this.calls().length;
    this.assert(count === expectedCount, `expected ${expectedCount} calls, got ${count}`);
  }

  toHaveBeenCalledOnce(): void {
    this.toHaveBeenCalledTimes(1);
  }

  toHaveBeenCalledWith(...expectedArgs: unknown[]): void {
    const matched = this.calls().some(callArgs =>
      callArgs.length === expectedArgs.length &&
      expectedArgs.every((expectedArg, index) => matchValue(callArgs[index], expectedArg)),
    );
    this.assert(matched, `expected mock to have been called with matching arguments`);
  }

  get rejects() {
    const promise = Promise.resolve(this.actual);
    return {
      async toBe(expected: unknown): Promise<void> {
        let caught: unknown;
        let threw = false;
        try { await promise; } catch (err) { threw = true; caught = err; }
        baseExpect(threw).toBe(true);
        baseExpect(caught).toBe(expected);
      },
      async toEqual(expected: unknown): Promise<void> {
        let caught: unknown;
        let threw = false;
        try { await promise; } catch (err) { threw = true; caught = err; }
        baseExpect(threw).toBe(true);
        baseExpect(caught).toEqual(expected);
      },
      async toBeInstanceOf(cls: new (...args: never[]) => unknown): Promise<void> {
        let caught: unknown;
        let threw = false;
        try { await promise; } catch (err) { threw = true; caught = err; }
        baseExpect(threw).toBe(true);
        baseExpect(caught).toBeInstanceOf(cls as unknown as new (...args: unknown[]) => unknown);
      },
      async toThrow(expected?: string | RegExp | (new (...args: never[]) => Error)): Promise<void> {
        let caught: unknown;
        let threw = false;
        try { await promise; } catch (err) { threw = true; caught = err; }
        baseExpect(threw).toBe(true);
        if (expected === undefined) return;
        if (typeof expected === "string") {
          baseExpect(formatThrown(caught)).toContain(expected);
        } else if (expected instanceof RegExp) {
          baseExpect(expected.test(formatThrown(caught))).toBe(true);
        } else {
          baseExpect(caught instanceof expected).toBe(true);
        }
      },
    };
  }

  get resolves() {
    const promise = Promise.resolve(this.actual);
    return {
      async toBe(expected: unknown): Promise<void> {
        baseExpect(await promise).toBe(expected);
      },
      async toEqual(expected: unknown): Promise<void> {
        baseExpect(await promise).toEqual(expected);
      },
      async toBeUndefined(): Promise<void> {
        baseExpect(await promise).toBeUndefined();
      },
      async toBeNull(): Promise<void> {
        baseExpect(await promise).toBeNull();
      },
      async toMatchObject(expected: Record<string, unknown> | readonly unknown[]): Promise<void> {
        new CompatExpectation(await promise).toMatchObject(expected);
      },
    };
  }
}

export interface ExpectFn {
  <T>(actual: T): CompatExpectation<T>;
  stringMatching(pattern: string | RegExp): AsymmetricMatcher;
  stringContaining(substr: string): AsymmetricMatcher;
  objectContaining(expected: Record<string, unknown>): AsymmetricMatcher;
}

const expectImpl = (<T>(actual: T) => new CompatExpectation(actual)) as ExpectFn;

expectImpl.stringMatching = (pattern: string | RegExp): AsymmetricMatcher => ({
  __asymmetricMatcher: true,
  matches: (actual: unknown) =>
    typeof actual === "string" &&
    (typeof pattern === "string" ? actual.includes(pattern) : pattern.test(actual)),
  describe: () => `stringMatching(${String(pattern)})`,
});

expectImpl.stringContaining = (substr: string): AsymmetricMatcher => ({
  __asymmetricMatcher: true,
  matches: (actual: unknown) => typeof actual === "string" && actual.includes(substr),
  describe: () => `stringContaining(${JSON.stringify(substr)})`,
});

expectImpl.objectContaining = (expected: Record<string, unknown>): AsymmetricMatcher => ({
  __asymmetricMatcher: true,
  matches: (actual: unknown) => matchSubset(actual, expected),
  describe: () => `objectContaining(...)`,
});

export const expect = expectImpl;

function spyOn<T extends object, K extends keyof T>(
  target: T,
  methodName: K,
): MockFn<unknown[], unknown> {
  const original = target[methodName];
  if (typeof original !== "function") {
    throw new TypeError(`Cannot spy on non-function property ${String(methodName)}`);
  }
  const spy = baseVi.fn((...args: unknown[]) =>
    (original as (...a: unknown[]) => unknown).apply(target, args),
  );
  (target as Record<PropertyKey, unknown>)[methodName] = spy;
  return spy;
}

async function waitFor<T>(
  callback: () => T | Promise<T>,
  options: { timeout?: number; interval?: number } = {},
): Promise<T> {
  const timeout = options.timeout ?? 2000;
  const interval = options.interval ?? 5;
  const deadline = Date.now() + timeout;
  let lastError: unknown;
  while (true) {
    try {
      return await callback();
    } catch (err) {
      lastError = err;
      if (Date.now() >= deadline) {
        throw lastError;
      }
      await new Promise(resolve => setTimeout(resolve, interval));
    }
  }
}

export const vi = {
  fn: baseVi.fn,
  spyOn,
  waitFor,
};
