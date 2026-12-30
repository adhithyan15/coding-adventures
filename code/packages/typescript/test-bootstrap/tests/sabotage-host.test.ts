/**
 * The sabotaged core (src/sabotage.ts) on an in-memory `AsyncHost`.  `node
 * --test` runs each file in its own process, so arming here affects no other
 * file.  never-pass.test.ts proves the same rules on the real node host.
 */
import { describe, it } from "node:test";
import { throws } from "node:assert/strict";
import { expect } from "../dist/matchers.js";
import {
  armSabotage,
  assertionMustFail,
  guardDescribeBody,
  guardHookBody,
  guardTestBody,
  ASSERTED_MARKER,
  NO_ASSERTION_MARKER,
  type AsyncHost,
} from "../dist/sabotage.js";

/** A synchronous stand-in: the current store is whatever `run` is inside. */
let executing = 0;
let announce: (id: number, type: string) => void = () => {};
const host: AsyncHost = {
  createStore<T>() {
    let current: T | undefined;
    return {
      getStore: () => current,
      run<R>(store: T, callback: () => R): R {
        const before = current;
        current = store;
        try {
          return callback();
        } finally {
          current = before;
        }
      },
    };
  },
  executionId: () => executing,
  onResource: (init) => {
    announce = init;
  },
};

// Assertions made by `expect` fail once armed, so the armed checks are recorded
// first and asserted by node's own throw.
const must = (condition: boolean, what: string): void => {
  if (!condition) throw new Error(what);
};

const context = (names: { name: string; fullName?: string }) => {
  const notes: string[] = [];
  return { ...names, notes, todo: () => "todo", diagnostic: (note: string) => void notes.push(note) };
};

describe("never-pass on an injected host", () => {
  it("counts only the body's own assertions", async () => {
    throws(() => armSabotage("never-pass"), { message: "armSabotage: never-pass needs the async host" });
    armSabotage("never-pass", host);

    const asserted = context({ name: "a" });
    await guardTestBody(() => must(assertionMustFail(), "must fail in a test"))(asserted);
    must(asserted.notes[0] === `${ASSERTED_MARKER} "a"`, "asserted marker");

    // Work done by a subtest, and by everything it starts, is not the body's.
    const sub = context({ name: "s", fullName: "suite > s" });
    await guardTestBody(() => {
      announce(1, "Test");
      executing = 1;
      announce(2, "Promise");
      executing = 2;
      assertionMustFail();
      executing = 0;
    })(sub);
    must(sub.notes[0] === `${NO_ASSERTION_MARKER} "suite > s"`, "subtest work counted");

    // A callback-style body that reports once even if `done` is called twice.
    const twice = context({ name: "d" });
    guardTestBody((_t: unknown, done: () => void) => {
      assertionMustFail();
      done();
      done();
    })(twice, () => {});
    must(twice.notes.length === 1, "one report");

    // `todo` suites opt their tests out; a context without `skip` is fine.
    const todo = context({ name: "o" });
    let inner: (t: unknown) => unknown = () => {};
    guardDescribeBody(() => {
      inner = guardTestBody(() => void assertionMustFail());
    }, true)();
    await inner(todo);
    must(todo.notes.length === 0, "an opted-out test is never asserted");

    must(assertionMustFail(), "outside any body, an assertion fails");
    must(!guardHookBody(() => assertionMustFail())(), "a hook keeps its verdict");
    guardHookBody((_t: unknown, done: () => void) => done())({}, () => {});
    must(!guardDescribeBody(() => assertionMustFail())(), "a describe body keeps its verdict");
  });

  it("leaves the matchers failing", () => {
    let threw = false;
    try {
      expect(1).toBe(1);
    } catch {
      threw = true;
    }
    must(threw, "expect must fail");
  });
});
