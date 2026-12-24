/**
 * Level 1 test-definition API on top of `node:test`.
 *
 * `describe` / `it` / `test` are node's own, wrapped so that they also offer
 * the Vitest/Jest conveniences real suites use:
 *
 *   it.each(rows)(title, fn)       parameterised tests (array rows, object rows,
 *   it.each`table`(title, fn)      tagged-template tables); also on test/describe
 *   it.skipIf(cond)(title, fn)     a skipped test is REPORTED as skipped
 *   it.runIf(cond)(title, fn)      (TAP "# SKIP"), never silently passed
 *   it(title, fn, timeoutMs)       Vitest-style timeout argument
 *
 * `it.skip`, `it.only` and `it.todo` are node's.
 */
import nodeTest from "node:test";
import { formatTitle, templateRows } from "./each.js";
import { fn, spyOn, vi } from "./mock.js";
import { guardDescribeBody, guardHookBody, guardTestBody, neverPass } from "./sabotage.js";

export { fn, spyOn, vi };
export type { Mock, MockFn, MockState, MockResult, AnyFunction } from "./mock.js";

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Body = (...args: any[]) => void | Promise<void>;
export interface TestOptions {
  timeout?: number;
  skip?: boolean | string;
  todo?: boolean | string;
  only?: boolean;
}
type Base = (name: string, options?: TestOptions | Body, fn?: Body) => unknown;
type Third = TestOptions | number | undefined;

function normalise(a?: Body | TestOptions, b?: Body | Third): [TestOptions, Body | undefined] {
  if (typeof a === "function") {
    const opts = typeof b === "number" ? { timeout: b } : ((b as TestOptions | undefined) ?? {});
    return [opts, a];
  }
  return [a ?? {}, b as Body | undefined];
}

/** Whether a definition is a group (`describe`) or a single test (`it`, `test`). */
type Kind = "suite" | "test";

/** In normal mode the body is untouched; under `never-pass` see sabotage.ts. */
function guard(kind: Kind, body: Body | undefined, optedOut: boolean): Body | undefined {
  if (!neverPass()) return body;
  if (kind === "suite") return body && (guardDescribeBody(body, optedOut) as Body);
  // A test without a body passes in node:test; give it one so it gets reported.
  return guardTestBody(body ?? (() => {}), optedOut) as Body;
}

/** node:test treats any `todo`/`skip` value but these two as set. */
const isSet = (flag: unknown): boolean => flag !== undefined && flag !== false;

function invoke(
  kind: Kind,
  base: Base,
  name: string,
  a?: Body | TestOptions,
  b?: Body | Third,
  declaredOut = false, // defined through `.skip` or `.todo`
): void {
  const [opts, given] = normalise(a, b);
  const body = guard(kind, given, declaredOut || isSet(opts.todo) || isSet(opts.skip));
  if (body === undefined) base(name, opts);
  else base(name, opts, body);
}

export interface EachFn {
  (name: string, fn: Body, timeout?: Third): void;
}

export interface Definer {
  (name: string, fn?: Body | TestOptions, third?: Body | Third): void;
  skip: (name: string, fn?: Body | TestOptions, third?: Body | Third) => void;
  only: (name: string, fn?: Body | TestOptions, third?: Body | Third) => void;
  todo: (name: string, fn?: Body | TestOptions, third?: Body | Third) => void;
  /** Run the test only when `condition` is falsy; otherwise report it as skipped. */
  skipIf(condition: unknown): (name: string, fn?: Body | TestOptions, third?: Body | Third) => void;
  /** Run the test only when `condition` is truthy; otherwise report it as skipped. */
  runIf(condition: unknown): (name: string, fn?: Body | TestOptions, third?: Body | Third) => void;
  each: {
    (rows: readonly unknown[]): EachFn;
    (strings: TemplateStringsArray, ...values: unknown[]): EachFn;
  };
}

function wrap(kind: Kind, node: Base & { skip: Base; only: Base; todo: Base }): Definer {
  const define = ((name, a, b) => invoke(kind, node, name, a, b)) as Definer;
  define.skip = (name, a, b) => invoke(kind, node.skip, name, a, b, true);
  define.only = (name, a, b) => invoke(kind, node.only, name, a, b);
  define.todo = (name, a, b) => invoke(kind, node.todo, name, a, b, true);
  define.skipIf = (cond) => (cond ? define.skip : define);
  define.runIf = (cond) => (cond ? define : define.skip);
  define.each = ((tableOrStrings: readonly unknown[] | TemplateStringsArray, ...values: unknown[]): EachFn => {
    const rows =
      Array.isArray(tableOrStrings) && "raw" in tableOrStrings
        ? templateRows(tableOrStrings as unknown as readonly string[], values)
        : (tableOrStrings as readonly unknown[]);
    return (name, body, third) => {
      rows.forEach((row, i) => {
        const args = Array.isArray(row) ? row : [row];
        invoke(kind, node, formatTitle(name, row, i), () => body(...args), third);
      });
    };
  }) as Definer["each"];
  return define;
}

export const describe: Definer = wrap("suite", nodeTest.describe as unknown as Parameters<typeof wrap>[1]);
export const it: Definer = wrap("test", nodeTest.it as unknown as Parameters<typeof wrap>[1]);
export const test: Definer = wrap("test", nodeTest.test as unknown as Parameters<typeof wrap>[1]);
// Hooks go straight to node:test in normal mode.  Under `never-pass` the body is
// wrapped so that an assertion used as a setup check does not fail every test
// beside it.  The mode is asked at registration, not at import.
function hook<H extends (fn: () => void | Promise<void>) => void>(register: H): H {
  const registerWith = register as unknown as (...args: unknown[]) => void;
  const wrapped = (body: Body, ...rest: unknown[]): void =>
    registerWith(neverPass() ? guardHookBody(body) : body, ...rest);
  return wrapped as unknown as H;
}

export const beforeEach = hook(nodeTest.beforeEach);
export const afterEach = hook(nodeTest.afterEach);
export const before = hook(nodeTest.before);
export const after = hook(nodeTest.after);
export const beforeAll = before;
export const afterAll = after;
