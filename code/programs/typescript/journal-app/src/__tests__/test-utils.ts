/**
 * test-utils.ts — Vitest-compatible adapter over @coding-adventures/test-bootstrap
 * and Node's built-in `node:test` runner (`mock.timers`).
 *
 * Keeps test suites completely free of third-party test runners while preserving
 * familiar `describe` / `it` / `expect` / `vi` ergonomics across unit and React
 * component tests.
 */

import { mock } from "node:test";
import {
  describe,
  it,
  beforeEach,
  afterEach,
  expect as bootstrapExpect,
  AssertionError,
} from "@coding-adventures/test-bootstrap";

export { describe, it, beforeEach, afterEach };

// ── Spy / Mock Functions ────────────────────────────────────────────────────

export interface MockCallRecord<Args extends unknown[] = unknown[]> {
  calls: Args[];
  clear(): void;
  reset(): void;
}

export interface SpyFn<Args extends unknown[] = any[], Return = any> {
  (...args: Args): Return;
  mock: MockCallRecord<Args>;
  mockReturnValue(value: Return): SpyFn<Args, Return>;
  mockResolvedValue(value: Awaited<Return>): SpyFn<Args, Return>;
  mockImplementation(impl: (...args: Args) => Return): SpyFn<Args, Return>;
  mockClear(): SpyFn<Args, Return>;
  mockReset(): SpyFn<Args, Return>;
}

const activeMocks = new Set<SpyFn<any[], any>>();

function createSpy<Args extends unknown[] = any[], Return = any>(
  initialImpl?: (...args: Args) => Return,
): SpyFn<Args, Return> {
  let currentImpl = initialImpl;
  const calls: Args[] = [];

  const spy = function (...args: Args): Return {
    calls.push(args);
    return currentImpl ? currentImpl(...args) : (undefined as Return);
  } as SpyFn<Args, Return>;

  spy.mock = {
    calls,
    clear() {
      calls.length = 0;
    },
    reset() {
      calls.length = 0;
      currentImpl = initialImpl;
    },
  };

  spy.mockReturnValue = (value: Return) => {
    currentImpl = () => value;
    return spy;
  };

  spy.mockResolvedValue = (value: Awaited<Return>) => {
    currentImpl = () => Promise.resolve(value) as Return;
    return spy;
  };

  spy.mockImplementation = (impl: (...args: Args) => Return) => {
    currentImpl = impl;
    return spy;
  };

  spy.mockClear = () => {
    spy.mock.clear();
    return spy;
  };

  spy.mockReset = () => {
    spy.mock.reset();
    return spy;
  };

  activeMocks.add(spy);
  return spy;
}

// ── Global Stubs & Fake Timers ──────────────────────────────────────────────

const savedGlobals = new Map<string, PropertyDescriptor | undefined>();
let fakeTimersActive = false;

function stubGlobal(name: string, value: unknown): void {
  if (!savedGlobals.has(name)) {
    savedGlobals.set(name, Object.getOwnPropertyDescriptor(globalThis, name));
  }
  Object.defineProperty(globalThis, name, {
    value,
    writable: true,
    configurable: true,
  });
}

function unstubAllGlobals(): void {
  for (const [name, descriptor] of savedGlobals.entries()) {
    if (descriptor === undefined) {
      delete (globalThis as Record<string, unknown>)[name];
    } else {
      Object.defineProperty(globalThis, name, descriptor);
    }
  }
  savedGlobals.clear();
}

function useFakeTimers(): void {
  if (fakeTimersActive) {
    mock.timers.reset();
  }
  mock.timers.enable({ apis: ["Date"] });
  fakeTimersActive = true;
}

function setSystemTime(date: Date | number): void {
  if (!fakeTimersActive) {
    useFakeTimers();
  }
  mock.timers.setTime(typeof date === "number" ? date : date.getTime());
}

function useRealTimers(): void {
  if (fakeTimersActive) {
    mock.timers.reset();
    fakeTimersActive = false;
  }
}

async function waitFor(
  assertion: () => void | Promise<void>,
  timeoutMs = 1000,
): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  let lastError: unknown;
  while (true) {
    try {
      await assertion();
      return;
    } catch (err) {
      lastError = err;
      if (Date.now() >= deadline) {
        throw lastError;
      }
      await new Promise((resolve) => setTimeout(resolve, 5));
    }
  }
}

export const vi = {
  fn: createSpy,
  mocked<T extends (...args: any[]) => any>(fn: T): SpyFn<Parameters<T>, ReturnType<T>> {
    return fn as unknown as SpyFn<Parameters<T>, ReturnType<T>>;
  },
  clearAllMocks(): void {
    for (const spy of activeMocks) {
      spy.mockClear();
    }
  },
  stubGlobal,
  unstubAllGlobals,
  useFakeTimers,
  setSystemTime,
  useRealTimers,
  waitFor,
};

// ── Extended Expectations over @coding-adventures/test-bootstrap ─────────────

function isSpy(value: unknown): value is SpyFn<unknown[], unknown> {
  return (
    typeof value === "function" &&
    typeof (value as SpyFn).mock === "object" &&
    Array.isArray((value as SpyFn).mock?.calls)
  );
}

const ASYMMETRIC_MATCHER = Symbol("asymmetricMatcher");

interface AsymmetricMatcher {
  [ASYMMETRIC_MATCHER]: (actual: unknown) => boolean;
}

function isAsymmetricMatcher(value: unknown): value is AsymmetricMatcher {
  return (
    typeof value === "object" &&
    value !== null &&
    ASYMMETRIC_MATCHER in value &&
    typeof (value as AsymmetricMatcher)[ASYMMETRIC_MATCHER] === "function"
  );
}

function deepMatch(actual: unknown, expected: unknown): boolean {
  if (isAsymmetricMatcher(expected)) {
    return expected[ASYMMETRIC_MATCHER](actual);
  }
  if (Array.isArray(actual) && Array.isArray(expected)) {
    return actual.length === expected.length && expected.every((item, i) => deepMatch(actual[i], item));
  }
  if (
    typeof actual === "object" &&
    actual !== null &&
    typeof expected === "object" &&
    expected !== null &&
    Object.values(expected).some(isAsymmetricMatcher)
  ) {
    const aObj = actual as Record<string, unknown>;
    const eObj = expected as Record<string, unknown>;
    const keys = Object.keys(eObj);
    return (
      Object.keys(aObj).length === keys.length &&
      keys.every((k) => k in aObj && deepMatch(aObj[k], eObj[k]))
    );
  }
  try {
    bootstrapExpect(actual).toEqual(expected);
    return true;
  } catch {
    return false;
  }
}

function deepArgsMatch(actual: unknown[], expected: unknown[]): boolean {
  return actual.length === expected.length && expected.every((exp, i) => deepMatch(actual[i], exp));
}

export class ExtendedExpectation<T = unknown> {
  private readonly isNot: boolean;

  constructor(private readonly actual: T, isNot = false) {
    this.isNot = isNot;
  }

  private get base() {
    const exp = bootstrapExpect(this.actual);
    return this.isNot ? exp.not : exp;
  }

  private check(pass: boolean, message: string): void {
    const ok = this.isNot ? !pass : pass;
    if (!ok) {
      throw new AssertionError(this.isNot ? `not ${message}` : message);
    }
  }

  get not(): ExtendedExpectation<T> {
    return new ExtendedExpectation(this.actual, !this.isNot);
  }

  toBe(expected: unknown): void { this.base.toBe(expected); }
  toEqual(expected: unknown): void {
    if (isAsymmetricMatcher(expected)) {
      this.check(expected[ASYMMETRIC_MATCHER](this.actual), "expected value to match asymmetric matcher");
      return;
    }
    this.base.toEqual(expected);
  }
  toStrictEqual(expected: unknown): void { this.base.toStrictEqual(expected); }
  toBeTruthy(): void { this.base.toBeTruthy(); }
  toBeFalsy(): void { this.base.toBeFalsy(); }
  toBeNull(): void { this.base.toBeNull(); }
  toBeUndefined(): void { this.base.toBeUndefined(); }
  toBeDefined(): void { this.base.toBeDefined(); }
  toBeInstanceOf(cls: new (...args: unknown[]) => unknown): void { this.base.toBeInstanceOf(cls); }
  toBeNaN(): void { this.base.toBeNaN(); }
  toBeGreaterThan(n: number | bigint): void { this.base.toBeGreaterThan(n); }
  toBeGreaterThanOrEqual(n: number | bigint): void { this.base.toBeGreaterThanOrEqual(n); }
  toBeLessThan(n: number | bigint): void { this.base.toBeLessThan(n); }
  toBeLessThanOrEqual(n: number | bigint): void { this.base.toBeLessThanOrEqual(n); }
  toBeCloseTo(expected: number, precision?: number): void { this.base.toBeCloseTo(expected, precision); }
  toContain(item: unknown): void { this.base.toContain(item); }
  toHaveLength(expectedLength: number): void { this.base.toHaveLength(expectedLength); }
  toThrow(expected?: string | RegExp | Error | (new (...args: unknown[]) => Error)): void {
    this.base.toThrow(expected);
  }

  toBeTypeOf(expectedType: string): void {
    const actualType = typeof this.actual;
    this.check(actualType === expectedType, `expected typeof ${actualType} to be ${expectedType}`);
  }

  toMatch(pattern: RegExp | string): void {
    const str = String(this.actual);
    const pass = typeof pattern === "string" ? str.includes(pattern) : pattern.test(str);
    this.check(pass, `expected ${JSON.stringify(str)} to match ${String(pattern)}`);
  }

  toHaveProperty(key: string, expectedValue?: unknown): void {
    const obj = this.actual as Record<string, unknown> | null | undefined;
    const hasKey = obj != null && (key in obj);
    if (arguments.length < 2) {
      this.check(hasKey, `expected object to have property ${JSON.stringify(key)}`);
      return;
    }
    const matchesValue = hasKey && deepArgsMatch([obj![key]], [expectedValue]);
    this.check(
      matchesValue,
      `expected property ${JSON.stringify(key)} to equal ${JSON.stringify(expectedValue)}`,
    );
  }

  toBeInTheDocument(): void {
    const node = this.actual as { isConnected?: boolean } | null | undefined;
    const pass = Boolean(node && node.isConnected);
    this.check(pass, "expected element to be in the document");
  }

  toHaveBeenCalled(): void {
    if (!isSpy(this.actual)) {
      throw new AssertionError("toHaveBeenCalled() requires a mock function");
    }
    this.check(this.actual.mock.calls.length > 0, "expected spy to have been called");
  }

  toHaveBeenCalledOnce(): void {
    if (!isSpy(this.actual)) {
      throw new AssertionError("toHaveBeenCalledOnce() requires a mock function");
    }
    const count = this.actual.mock.calls.length;
    this.check(count === 1, `expected spy to have been called once, got ${count}`);
  }

  toHaveBeenCalledWith(...expectedArgs: unknown[]): void {
    if (!isSpy(this.actual)) {
      throw new AssertionError("toHaveBeenCalledWith() requires a mock function");
    }
    const pass = this.actual.mock.calls.some((call) => deepArgsMatch(call, expectedArgs));
    this.check(
      pass,
      `expected spy to have been called with ${JSON.stringify(expectedArgs)}`,
    );
  }
}

export function expect<T>(actual: T): ExtendedExpectation<T> {
  return new ExtendedExpectation(actual);
}

expect.objectContaining = function objectContaining(
  subset: Record<string, unknown>,
): AsymmetricMatcher {
  return {
    [ASYMMETRIC_MATCHER](actual: unknown): boolean {
      if (typeof actual !== "object" || actual === null) return false;
      const record = actual as Record<string, unknown>;
      return Object.keys(subset).every(
        (key) => key in record && deepMatch(record[key], subset[key]),
      );
    },
  };
};

expect.arrayContaining = function arrayContaining(
  expectedItems: unknown[],
): AsymmetricMatcher {
  return {
    [ASYMMETRIC_MATCHER](actual: unknown): boolean {
      if (!Array.isArray(actual)) return false;
      return expectedItems.every((item) => actual.some((entry) => deepMatch(entry, item)));
    },
  };
};
