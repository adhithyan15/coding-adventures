// Stand-in for @coding-adventures/test-bootstrap's runner: `describe`, `it` and
// `test` bound to node:test, with the body wrapper of KILN23 section 3.1 behind
// a once-only seam.  Without an observer it behaves as node:test does.
import * as nodeTest from "node:test";

let observer;

export const connected = () => observer !== undefined;

export function connectCurrentTest(next) {
  if (observer !== undefined) throw new Error("current-test seam already taken");
  observer = next;
}

// node picks the `done` style by the body's parameter count, so keep it.
function observed(body) {
  if (body.length >= 2) {
    return function (context, done) {
      return observer.run(context, (finish) => body.call(this, context, (...args) => { finish(); done(...args); }), true);
    };
  }
  return function (context) {
    return observer.run(context, () => body.call(this, context), false);
  };
}

// While the seam is taken, a test or suite may ask for no concurrency but 1 or
// false.  The refusal is written down as well as thrown: a test can catch a throw.
function register(base, wrapBody, name, options, body) {
  if (typeof options === "function") [options, body] = [undefined, options];
  const wanted = options?.concurrency;
  if (observer !== undefined && wanted !== undefined && wanted !== 1 && wanted !== false) {
    observer.violation("concurrency-option");
    throw new Error("concurrency is not allowed in an evidence action");
  }
  const wrapped = wrapBody && observer !== undefined && body !== undefined ? observed(body) : body;
  if (wrapped === undefined) return base(name, options ?? {});
  return base(name, options ?? {}, wrapped);
}

export const it = (name, options, body) => register(nodeTest.it, true, name, options, body);
export const test = (name, options, body) => register(nodeTest.test, true, name, options, body);
export const describe = (name, options, body) => register(nodeTest.describe, false, name, options, body);
