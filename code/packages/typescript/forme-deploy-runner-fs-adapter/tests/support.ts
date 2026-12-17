/**
 * Test support: promise matchers and a fault-injecting filesystem port.
 *
 * `@coding-adventures/test-bootstrap` supplies `describe`/`it`/`expect` but no
 * `rejects`/`resolves`/`toMatchObject` helpers, so this file adds the few the
 * suite relies on. It also replaces the old `vi.mock("node:fs/promises")`
 * module mocking: faults are injected by WRAPPING a real `FilesystemPort`, so
 * the publisher is exercised through exactly the contract it ships with.
 */
import { expect as bootstrapExpect, it } from "@coding-adventures/test-bootstrap";
import type { Expectation } from "@coding-adventures/test-bootstrap";
import type { FilesystemPort } from "../src/index.js";
import { createNodeFilesystemPort } from "../src/node-fs-port.js";

function subsetMismatch(actual: unknown, expected: unknown, path: string): string | undefined {
  if (typeof expected === "object" && expected !== null) {
    if (typeof actual !== "object" || actual === null) return `${path}: expected an object, got ${String(actual)}`;
    for (const [key, value] of Object.entries(expected)) {
      const problem = subsetMismatch((actual as Record<string, unknown>)[key], value, `${path}.${key}`);
      if (problem !== undefined) return problem;
    }
    return undefined;
  }
  return Object.is(actual, expected) ? undefined : `${path}: expected ${String(expected)}, got ${String(actual)}`;
}

function toMatchObject(actual: unknown, expected: unknown): void {
  const problem = subsetMismatch(actual, expected, "$");
  if (problem !== undefined) throw new Error(`toMatchObject failed -- ${problem}`);
}

async function settle(promise: Promise<unknown>): Promise<{ ok: true; value: unknown } | { ok: false; error: unknown }> {
  try {
    return { ok: true, value: await promise };
  } catch (error) {
    return { ok: false, error };
  }
}

export interface AsyncExpectation<T> extends Expectation<T> {
  readonly rejects: {
    toMatchObject<U = unknown>(expected: U): Promise<void>;
    toThrow(expected?: RegExp | string): Promise<void>;
  };
  readonly resolves: {
    toEqual(expected: unknown): Promise<void>;
  };
  toMatchObject(expected: unknown): void;
}

export function expect<T>(actual: T): AsyncExpectation<T> {
  const base = bootstrapExpect(actual);
  const rejected = async (): Promise<unknown> => {
    const outcome = await settle(actual as Promise<unknown>);
    if (outcome.ok) throw new Error("expected the promise to reject, but it resolved");
    return outcome.error;
  };
  return Object.assign(base, {
    toMatchObject: (expected: unknown) => toMatchObject(actual, expected),
    rejects: {
      toMatchObject: async <U>(expected: U) => toMatchObject(await rejected(), expected),
      toThrow: async (expected?: RegExp | string) => {
        const error = await rejected();
        if (expected === undefined) return;
        const text = error instanceof Error ? error.message : String(error);
        const matches = typeof expected === "string" ? text.includes(expected) : expected.test(text);
        if (!matches) throw new Error(`rejection ${JSON.stringify(text)} does not match ${String(expected)}`);
      },
    },
    resolves: {
      toEqual: async (expected: unknown) => {
        const outcome = await settle(actual as Promise<unknown>);
        if (!outcome.ok) throw outcome.error;
        bootstrapExpect(outcome.value).toEqual(expected);
      },
    },
  }) as AsyncExpectation<T>;
}

/** `it` unless `condition`, in which case the case is registered as skipped. */
export function itSkipIf(condition: boolean): typeof it {
  return (condition ? it.skip : it) as typeof it;
}

/**
 * Fault plans: DATA describing which port operation misbehaves, how, and when.
 *
 * This is a deliberately small stand-in for the simulated host's fault plans
 * that the D21a generated capability lane will provide (interim bridge; see
 * filesystem-port.ts). It lives only under tests/ -- shipped code has no
 * switch that can select a fake or a faulting backend.
 *
 * A rule fires on calls to `op` whose first path argument satisfies `match`
 * (substring), skipping the first `afterCalls` matching calls, then at most
 * `times` times. `fail` throws an errno-coded error; `before`/`after` run an
 * async race-window action around the real call and are consumed when they
 * return true (the old callback semantics).
 */
export type FaultOp = keyof FilesystemPort;

export interface FaultRule {
  readonly op: FaultOp;
  /** Substring the first path argument must contain; "" matches everything. */
  readonly match?: string;
  /** Matching calls to let through before the rule starts firing. */
  readonly afterCalls?: number;
  /** How many times to fire (default 1 for `fail`, unlimited until consumed for callbacks). */
  times?: number;
  readonly fail?: { readonly code: string; readonly message: string };
  readonly before?: (path: string) => Promise<boolean>;
  readonly after?: (path: string) => Promise<boolean>;
  /** Internal counter of matching calls seen so far. */
  seen?: number;
}

export interface FaultPlan {
  rules: FaultRule[];
}

export function emptyFaults(): FaultPlan {
  return { rules: [] };
}

/** EBUSY on the next `times` removeTree calls whose path contains `match`. */
export const failRemoveTree = (match: string, times = 1): FaultRule =>
  ({ op: "removeTree", match, times, fail: { code: "EBUSY", message: "injected rm failure" } });

/** EBUSY on the next `times` rename calls whose source contains `match`. */
export const failRename = (match: string, times = 1): FaultRule =>
  ({ op: "rename", match, times, fail: { code: "EBUSY", message: "injected rename failure" } });

/**
 * A port that delegates to `inner` (the real node binding by default) and
 * consults the plan around every operation.
 */
export function createFaultingPort(plan: FaultPlan, inner: FilesystemPort = createNodeFilesystemPort()): FilesystemPort {
  const applicable = (op: FaultOp, path: string): FaultRule[] =>
    plan.rules.filter(rule => {
      if (rule.op !== op || !path.includes(rule.match ?? "")) return false;
      rule.seen = (rule.seen ?? 0) + 1;
      return rule.seen > (rule.afterCalls ?? 0) && (rule.times === undefined || rule.times > 0);
    });
  const consume = (rule: FaultRule): void => {
    if (rule.times !== undefined) rule.times -= 1;
    if (rule.times === undefined || rule.times <= 0) plan.rules.splice(plan.rules.indexOf(rule), 1);
  };
  const guarded = async <T>(op: FaultOp, path: string, run: () => Promise<T>): Promise<T> => {
    const rules = applicable(op, path);
    for (const rule of rules) {
      if (rule.fail !== undefined) {
        consume(rule);
        throw Object.assign(new Error(rule.fail.message), { code: rule.fail.code });
      }
      if (rule.before !== undefined && await rule.before(path)) consume(rule);
    }
    const result = await run();
    for (const rule of rules) {
      if (rule.after !== undefined && plan.rules.includes(rule) && await rule.after(path)) consume(rule);
    }
    return result;
  };
  return {
    ...inner,
    lstat: path => guarded("lstat", path, () => inner.lstat(path)),
    realpath: path => guarded("realpath", path, () => inner.realpath(path)),
    removeTree: path => guarded("removeTree", path, () => inner.removeTree(path)),
    rename: (from, to) => guarded("rename", from, () => inner.rename(from, to)),
  };
}
