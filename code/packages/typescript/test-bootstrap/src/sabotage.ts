/**
 * The `never-pass` sabotage mode (TF01a section 6, KILN22 §4.2, decision P19).
 *
 * A test suite that passes proves little until you have seen it fail.  Think of
 * a smoke alarm: you do not trust its silence until you have held a match under
 * it.  `never-pass` is that match.  Run a suite with `TF_SABOTAGE=never-pass`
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
 * them among the honest failures.  The third row additionally gets a TAP
 * diagnostic (`NO_ASSERTION_MARKER`) naming the test.
 *
 * The switch is read ONCE, when this module is first imported, so a test cannot
 * turn it off half way through a run.  Anything other than the exact string
 * `never-pass` leaves the harness in normal mode: a mistyped sabotage run then
 * passes, which a judge (who expects failure) rejects.
 *
 * Where an assertion does NOT fail: inside a hook (`before`, `beforeEach`, ...)
 * or directly inside a `describe` body.  Those are setup, not evidence.  If an
 * assertion in a `beforeEach` failed every test of its suite, one `expect` there
 * would make empty tests look as if they checked something.
 */
import { AsyncLocalStorage } from "node:async_hooks";
import process from "node:process";

/** True when this process runs under `TF_SABOTAGE=never-pass`. */
export const NEVER_PASS: boolean = process.env.TF_SABOTAGE === "never-pass";

/** Prefix of the TAP diagnostic for a test that reached no assertion. */
export const NO_ASSERTION_MARKER = "tf-never-pass: no-assertion";

/** Message of every failure that sabotage causes. */
export const NEVER_PASS_MESSAGE = "TF_SABOTAGE=never-pass: every assertion fails";

// `AsyncLocalStorage` attributes an assertion to the test (or hook) whose async
// chain made it.  A plain global counter would let a promise left over from one
// test be counted for the next, hiding that the next one asserts nothing.
interface Scope {
  readonly isTest: boolean;
  assertions: number;
}

const scopes = new AsyncLocalStorage<Scope>();

// `describe` bodies run synchronously, so a depth counter is enough for them and
// cannot leak into the tests they register (those run later).
let describeDepth = 0;

/**
 * Every assertion helper calls this once.  `true` means "throw now".
 * In normal mode it is a constant `false`.
 */
export function assertionMustFail(): boolean {
  if (!NEVER_PASS) return false;
  const scope = scopes.getStore();
  if (scope === undefined) return describeDepth === 0;
  if (!scope.isTest) return false;
  scope.assertions++;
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
 * Wrap a test body so that a run which reached no assertion says so.
 *
 * node:test decides between promise style and callback style by counting the
 * function's parameters, so the wrapper must keep that count.
 */
export function guardTestBody(body: AnyBody): AnyBody {
  const start = (t: TestContextLike): [Scope, () => void] => {
    const scope: Scope = { isTest: true, assertions: 0 };
    const report = (): void => {
      if (scope.assertions === 0) {
        // JSON quoting keeps a hostile test name on one line.
        t.diagnostic(`${NO_ASSERTION_MARKER} ${JSON.stringify(t.fullName ?? t.name)}`);
      }
    };
    return [scope, report];
  };

  if (body.length >= 2) {
    return function (this: unknown, t: TestContextLike, done: AnyBody): unknown {
      const [scope, report] = start(t);
      return scopes.run(scope, () =>
        body.call(this, t, (...args: unknown[]) => {
          report();
          done(...args);
        }),
      );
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
export function guardDescribeBody(body: AnyBody): AnyBody {
  return function (this: unknown, ...args: unknown[]): unknown {
    describeDepth++;
    try {
      return body.apply(this, args);
    } finally {
      describeDepth--;
    }
  };
}
