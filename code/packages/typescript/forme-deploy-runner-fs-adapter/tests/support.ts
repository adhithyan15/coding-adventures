/**
 * Test support: a fault-injecting filesystem port.
 *
 * `expect` is re-exported straight from `@coding-adventures/test-bootstrap`,
 * which now ships `.rejects`, `.resolves` and `toMatchObject` itself (TF01a
 * parity). This file used to bolt its own copies of those matchers onto each
 * expectation; once test-bootstrap made `rejects`/`resolves` getters, that
 * `Object.assign` threw "Cannot set property rejects ... which has only a
 * getter", so the shim is gone rather than patched.
 *
 * It also replaces the old `vi.mock("node:fs/promises")` module mocking:
 * faults are injected by WRAPPING a real `FilesystemPort`, so the publisher
 * is exercised through exactly the contract it ships with.
 */
import { it } from "@coding-adventures/test-bootstrap";
import type { FilesystemPort } from "../src/index.js";
import { createNodeFilesystemPort } from "../src/node-fs-port.js";

export { expect } from "@coding-adventures/test-bootstrap";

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
