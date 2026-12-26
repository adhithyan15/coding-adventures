/**
 * Level 1 test-definition API on top of an injected test host.
 *
 * `describe` / `it` / `test` are the host's own (node:test, in runner.host.ts),
 * wrapped so that they also offer the Vitest/Jest conveniences real suites use:
 *
 *   it.each(rows)(title, fn)       parameterised tests (array rows, object rows,
 *   it.each`table`(title, fn)      tagged-template tables); also on test/describe
 *   it.skipIf(cond)(title, fn)     a skipped test is REPORTED as skipped
 *   it.runIf(cond)(title, fn)      (TAP "# SKIP"), never silently passed
 *   it(title, fn, timeoutMs)       Vitest-style timeout argument
 *
 * `it.skip`, `it.only` and `it.todo` are the host's.
 *
 * A `describe` body that throws (or rejects) fails the run.  node:test alone
 * only prints `not ok` for the suite, counts no failed test, and exits 0 when
 * the throw came before the first test was registered, so a missing fixture
 * silently drops a whole suite.  The wrapper catches the throw and registers a
 * failing test in that suite (TF01a section 8.5).
 *
 * This file imports no host module: `createRunner` receives the host.
 */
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

/** The name of the test that stands for a `describe` body that threw. */
export const DESCRIBE_THREW = "describe body threw";

/** Register, inside the suite being built, the failure its body caused. */
type SuiteFailure = (error: unknown) => void;

function failOnThrow(body: Body, failed: SuiteFailure): Body {
  return function (this: unknown, ...args: unknown[]): void | Promise<void> {
    try {
      const result = body.apply(this, args);
      if (typeof (result as PromiseLike<void> | undefined)?.then !== "function") return result;
      return (result as Promise<void>).then(undefined, failed);
    } catch (error) {
      failed(error);
    }
  };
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
  failed?: SuiteFailure, // given for a suite only
): void {
  const [opts, given] = normalise(a, b);
  const guarded = guard(kind, given, declaredOut || isSet(opts.todo) || isSet(opts.skip));
  const body = failed !== undefined && guarded !== undefined ? failOnThrow(guarded, failed) : guarded;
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

function wrap(kind: Kind, node: HostDefiner, failed?: SuiteFailure): Definer {
  const define = ((name, a, b) => invoke(kind, node, name, a, b, false, failed)) as Definer;
  define.skip = (name, a, b) => invoke(kind, node.skip, name, a, b, true, failed);
  define.only = (name, a, b) => invoke(kind, node.only, name, a, b, false, failed);
  define.todo = (name, a, b) => invoke(kind, node.todo, name, a, b, true, failed);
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
        invoke(kind, node, formatTitle(name, row, i), () => body(...args), third, false, failed);
      });
    };
  }) as Definer["each"];
  return define;
}

/** A definition function of the host, with its three variants. */
export type HostDefiner = Base & { skip: Base; only: Base; todo: Base };

export interface HookOptions {
  timeout?: number;
  signal?: AbortSignal;
}
/**
 * A hook may return anything (`afterEach(() => Object.assign(limits, saved))`)
 * and may take node's `(context, done)`, so its type is as wide as node's.
 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type HookBody = (...args: any[]) => unknown;
export type Hook = (fn: HookBody, options?: HookOptions) => void;

/** Everything the runner needs from a test framework (node:test has it all). */
export interface TestHost {
  describe: HostDefiner;
  it: HostDefiner;
  test: HostDefiner;
  beforeEach: Hook;
  afterEach: Hook;
  before: Hook;
  after: Hook;
}

export interface Runner {
  describe: Definer;
  it: Definer;
  test: Definer;
  beforeEach: Hook;
  afterEach: Hook;
  before: Hook;
  after: Hook;
}

// Hooks go straight to the host in normal mode.  Under `never-pass` the body is
// wrapped so that an assertion used as a setup check does not fail every test
// beside it.  The mode is asked at registration, not at construction.
function hook(register: Hook): Hook {
  const registerWith = register as unknown as (...args: unknown[]) => void;
  return (body, ...rest) => registerWith(neverPass() ? (guardHookBody(body) as HookBody) : body, ...rest);
}

/** Build the test-definition API on the host that the caller provides. */
export function createRunner(host: TestHost): Runner {
  // Unguarded on purpose: under `never-pass` it fails with no marker, which a
  // judge counts against the suite.  `only` keeps it under `--test-only`.
  const failed: SuiteFailure = (error) =>
    void host.it(DESCRIBE_THREW, { only: true }, () => {
      throw error instanceof Error ? error : new Error("a describe body threw a non-Error", { cause: error });
    });
  return {
    describe: wrap("suite", host.describe, failed),
    it: wrap("test", host.it),
    test: wrap("test", host.test),
    beforeEach: hook(host.beforeEach),
    afterEach: hook(host.afterEach),
    before: hook(host.before),
    after: hook(host.after),
  };
}
