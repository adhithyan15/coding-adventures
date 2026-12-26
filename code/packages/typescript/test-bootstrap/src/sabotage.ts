/**
 * The `never-pass` sabotage mode (TF01a section 6, KILN22 §4.2, decision P19).
 *
 * A test suite that passes proves little until you have seen it fail.  Think of
 * a smoke alarm: you do not trust its silence until you have held a match under
 * it.  `never-pass` is that match.  Run a suite with
 * `node --import @coding-adventures/test-bootstrap/never-pass --test ...`
 * and every assertion this package offers fails, whatever the values are:
 *
 *   | test body                        | normal run | never-pass run          |
 *   |----------------------------------|------------|-------------------------|
 *   | asserts something true           | ok         | not ok                  |
 *   | asserts something false          | not ok     | not ok                  |
 *   | asserts nothing                  | ok         | ok  + no-assertion line |
 *   | catches its assertion's error    | ok         | ok                      |
 *
 * The last two rows are the tests that prove nothing.  They are deliberately
 * left `ok`: a judge requires EVERY test name to report `not ok` under
 * sabotage, so an `ok` is what gives them away.  Failing them here would hide
 * them among the honest failures.
 *
 * `not ok` alone is not proof either: a broken hook fails an empty test too.  So
 * each test says for itself, in a TAP diagnostic, whether its OWN body reached
 * an assertion (`ASSERTED_MARKER`) or not (`NO_ASSERTION_MARKER`).  A judge
 * requires the first; a missing marker must never count as a pass.  Work done by
 * subtests and their hooks is not the body's own.  A `todo` or `skip` test is
 * never reported as asserted.
 *
 * The mode is INJECTED, not read from the host: this module looks at no
 * environment variable.  The preload entry (never-pass.ts) calls `armSabotage`
 * before any test module is loaded, and the mode can be set only once, so a
 * test cannot turn it off.  A run that forgets the preload passes, which a judge
 * (who expects failure) rejects.
 *
 * Where an assertion does NOT fail: inside a hook (`before`, `beforeEach`, ...)
 * or directly inside a `describe` body.  Those are setup, not evidence.  If an
 * assertion in a `beforeEach` failed every test of its suite, one `expect` there
 * would make empty tests look as if they checked something.
 */
export type SabotageMode = "none" | "never-pass";

/** A value that follows one async call chain (node's `AsyncLocalStorage`). */
export interface ScopeStore<T> {
  getStore(): T | undefined;
  run<R>(store: T, callback: () => R): R;
}

/**
 * The host service that `never-pass` needs, and nothing more.  This module
 * never imports it: sabotage.host.ts provides node's, and the preload
 * (never-pass.ts) hands it to `armSabotage`.  A normal run needs none.
 */
export interface AsyncHost {
  createStore<T>(): ScopeStore<T>;
  /** The id of the async resource whose callback is running. */
  executionId(): number;
  /** Call `init` for every async resource created from now on. */
  onResource(init: (id: number, type: string) => void): void;
}

// One-shot state.  `fixed` turns true on the first `armSabotage` call, or the
// first time anything asks which mode is in force (the first test definition,
// hook or assertion), whichever comes first.
// `armed` holds the stores and exists only under never-pass.
let armed: Armed | undefined;
let fixed = false;

/**
 * Choose the mode, once.  Internal to the package: `index.ts` does not export it
 * and the `./sabotage` subpath is closed.
 */
export function armSabotage(mode: SabotageMode, host?: AsyncHost): void {
  if (mode !== "none" && mode !== "never-pass") {
    throw new TypeError("armSabotage: the mode is none or never-pass");
  }
  if (fixed) {
    throw new Error("armSabotage: the sabotage mode is already fixed");
  }
  if (mode === "never-pass") {
    // Refused before the mode is fixed: a run cannot be half sabotaged.
    if (host === undefined) throw new TypeError("armSabotage: never-pass needs the async host");
    armed = arm(host);
  }
  fixed = true;
}

/** Which mode is in force.  Asking fixes it. */
export function neverPass(): boolean {
  fixed = true;
  return armed !== undefined;
}

/** Prefix of the TAP diagnostic for a test whose own body reached an assertion. */
export const ASSERTED_MARKER = "tf-never-pass: asserted";

/** Prefix of the TAP diagnostic for a test that reached no assertion. */
export const NO_ASSERTION_MARKER = "tf-never-pass: no-assertion";

/** Message of every failure that sabotage causes. */
export const NEVER_PASS_MESSAGE = "sabotage never-pass: every assertion fails";

// An async-chain store attributes an assertion to the test (or hook) whose
// chain made it.  A plain global counter would let a promise left over from one
// test be counted for the next, hiding that the next one asserts nothing.
interface Scope {
  readonly isTest: boolean;
  assertions: number;
}

interface Armed {
  readonly host: AsyncHost;
  readonly scopes: ScopeStore<Scope>;
  /** Set while a `todo` or `skip` suite's body runs, so its tests inherit that. */
  readonly optedOutSuite: ScopeStore<boolean>;
  readonly subtestWork: Set<number>;
}

// A subtest (`t.test`) and a subtest hook (`t.beforeEach`, ...) inherit the
// parent test's scope, so their assertions would look like the parent's own.
// node:test runs each of them as an async resource of type "Test".  Remember
// every such resource created inside a test, and everything it starts.
function arm(host: AsyncHost): Armed {
  const scopes = host.createStore<Scope>();
  const subtestWork = new Set<number>();
  host.onResource((id, type) => {
    if (subtestWork.has(host.executionId()) || (type === "Test" && scopes.getStore()?.isTest)) {
      subtestWork.add(id);
    }
  });
  return { host, scopes, optedOutSuite: host.createStore<boolean>(), subtestWork };
}

/** The guards below exist only for a sabotaged run. */
function sabotagedRun(): Armed {
  if (armed === undefined) throw new Error("sabotage: the body guards need never-pass");
  return armed;
}

// `describe` bodies run synchronously, so a depth counter is enough for them and
// cannot leak into the tests they register (those run later).
let describeDepth = 0;

/**
 * Every assertion helper calls this once.  `true` means "throw now".
 * In normal mode it is a constant `false`.
 */
export function assertionMustFail(): boolean {
  if (!neverPass()) return false;
  const { host, scopes, subtestWork } = sabotagedRun();
  const scope = scopes.getStore();
  if (scope === undefined) return describeDepth === 0;
  if (!scope.isTest) return false;
  if (!subtestWork.has(host.executionId())) scope.assertions++;
  return true;
}

/** The part of node's `TestContext` that the report needs. */
interface TestContextLike {
  readonly name: string;
  readonly fullName?: string;
  diagnostic(message: string): void;
}

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type AnyBody = (...args: any[]) => any;

/**
 * A test name as it appears in a marker: a JSON string that is also one line for
 * readers that treat U+2028 and U+2029 as line breaks (JSON.stringify does not
 * escape those two).
 */
function quoteName(name: string): string {
  return JSON.stringify(name).replace(/\u2028/g, "\\u2028").replace(/\u2029/g, "\\u2029");
}

/** Call `seen` whenever the test calls `t.todo()` or `t.skip()`. */
function watchOptOut(t: TestContextLike, method: "todo" | "skip", seen: () => void): void {
  const original = (t as unknown as Record<string, unknown>)[method];
  if (typeof original !== "function") return;
  Object.defineProperty(t, method, {
    value: (...args: unknown[]): unknown => {
      seen();
      return (original as AnyBody).apply(t, args);
    },
  });
}

/**
 * Wrap a test body so that the run says whether the body reached an assertion.
 * `optedOut` is true for a test declared `todo` or `skip`.
 *
 * node:test decides between promise style and callback style by counting the
 * function's parameters, so the wrapper must keep that count.
 */
export function guardTestBody(body: AnyBody, optedOut = false): AnyBody {
  const { scopes, optedOutSuite } = sabotagedRun();
  const inherited = optedOut || optedOutSuite.getStore() === true;

  const start = (t: TestContextLike): [Scope, () => void] => {
    // Take what the report needs BEFORE the body can replace it on `t`.
    const diagnostic = t.diagnostic.bind(t);
    const name = quoteName(t.fullName ?? t.name);
    let out = inherited;
    watchOptOut(t, "todo", () => (out = true));
    watchOptOut(t, "skip", () => (out = true));

    const scope: Scope = { isTest: true, assertions: 0 };
    let reported = false;
    const report = (): void => {
      if (reported) return;
      reported = true;
      if (scope.assertions === 0) diagnostic(`${NO_ASSERTION_MARKER} ${name}`);
      else if (!out) diagnostic(`${ASSERTED_MARKER} ${name}`);
    };
    return [scope, report];
  };

  if (body.length >= 2) {
    return function (this: unknown, t: TestContextLike, done: AnyBody): unknown {
      const [scope, report] = start(t);
      return scopes.run(scope, () => {
        try {
          return body.call(this, t, (...args: unknown[]) => {
            report();
            done(...args);
          });
        } catch (error) {
          report(); // thrown before `done`, typically by a failing assertion
          throw error;
        }
      });
    };
  }
  return async function (this: unknown, t: TestContextLike): Promise<void> {
    const [scope, report] = start(t);
    try {
      await scopes.run(scope, () => body.call(this, t));
    } finally {
      report();
    }
  };
}

/** Wrap a hook: assertions inside it keep their real verdict. */
export function guardHookBody(body: AnyBody): AnyBody {
  const { scopes } = sabotagedRun();
  const run = (self: unknown, args: unknown[]): unknown =>
    scopes.run({ isTest: false, assertions: 0 }, () => body.apply(self, args));
  if (body.length >= 2) {
    return function (this: unknown, t: unknown, done: unknown): unknown {
      return run(this, [t, done]);
    };
  }
  return function (this: unknown, ...args: unknown[]): unknown {
    return run(this, args);
  };
}

/** Wrap a `describe` body: same rule as a hook, for its synchronous part. */
export function guardDescribeBody(body: AnyBody, optedOut = false): AnyBody {
  const { optedOutSuite } = sabotagedRun();
  return function (this: unknown, ...args: unknown[]): unknown {
    describeDepth++;
    try {
      const run = (): unknown => body.apply(this, args);
      return optedOut ? optedOutSuite.run(true, run) : run();
    } finally {
      describeDepth--;
    }
  };
}
