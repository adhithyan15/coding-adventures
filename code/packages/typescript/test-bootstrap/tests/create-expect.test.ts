/**
 * `createExpect` (BR05 §7.5): added matchers on a new `expect`, which cannot
 * weaken an assertion and changes nothing shared.
 */
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { AssertionError, createExpect, expect, Expectation } from "../dist/index.js";

const even = {
  toBeEven(this: { isNot: boolean }, actual: number) {
    return { pass: actual % 2 === 0, message: () => `expected ${actual}${this.isNot ? " not" : ""} to be even` };
  },
};
const added = createExpect(even);

describe("createExpect", () => {
  it("adds matchers beside the built-in ones", () => {
    added(2).toBeEven();
    added(3).not.toBeEven();
    added(3).toBe(3);
    assert.throws(() => added(3).toBeEven(), { name: "AssertionError", message: "expected 3 to be even" });
    assert.throws(() => added(2).not.toBeEven(), { message: "expected 2 not to be even" });
    assert.ok(added(1) instanceof Expectation);
    assert.deepEqual(added.any(Number), expect.any(Number));
    assert.throws(() => added.fail("no"), { message: "no" });
  });

  it("keeps them after .not, .resolves and .rejects", async () => {
    await added(Promise.resolve(2)).resolves.toBeEven();
    await added(Promise.resolve(3)).resolves.not.toBeEven();
    await added(Promise.reject(4)).rejects.toBeEven();
    await assert.rejects(added(Promise.resolve(3)).resolves.toBeEven() as unknown as Promise<void>, AssertionError);
    await assert.rejects(added(Promise.resolve(2)).not.resolves.toBeEven() as unknown as Promise<void>, AssertionError);
  });

  it("changes nothing shared", () => {
    assert.equal("toBeEven" in Expectation.prototype, false);
    assert.equal("toBeEven" in expect(1), false);
    assert.equal((expect(Promise.resolve(2)).resolves as unknown as Record<string, unknown>).toBeEven, undefined);
    assert.ok(Object.isFrozen(added));
    assert.ok(Object.isFrozen(Object.getPrototypeOf(added(1))));
  });

  it("refuses a name that is taken, inherited ones included (CWE-1321)", () => {
    const pass = () => ({ pass: true, message: "" });
    for (const name of ["toBe", "toEqual", "toString", "constructor", "__proto__", "not", "resolves", "rejects", "then",
      "any", "fail", "valueOf", "assert", "custom", "beEven"]) {
      const matchers = Object.create(null) as Record<string, unknown>;
      Object.defineProperty(matchers, name, { value: pass, enumerable: true });
      assert.throws(() => createExpect(matchers), TypeError, name);
    }
    assert.throws(() => createExpect({ toBeOne: 1 }), TypeError);
  });

  it("refuses an answer that .not would accept (CWE-754)", () => {
    for (const answer of [undefined, null, {}, { pass: 0 }, Promise.resolve({ pass: true })]) {
      const bad = createExpect({ toBeOdd: () => answer });
      assert.throws(() => bad(1).toBeOdd(), AssertionError);
      assert.throws(() => bad(1).not.toBeOdd(), AssertionError);
    }
  });

  it("gives a matcher what jest-dom reads", () => {
    const probe = createExpect({
      toProbe(this: any, actual: unknown, other: unknown) {
        const u = this.utils;
        const text = [u.RECEIVED_COLOR("r"), u.EXPECTED_COLOR("e"), u.stringify(1), u.printReceived(2),
          u.printExpected(3), u.matcherHint("toProbe"), u.matcherHint("x", "a", "b"), u.diff(1, 2)].join("|");
        return { pass: this.equals(actual, other), message: text };
      },
    });
    probe({ a: [1] }).toProbe({ a: [1] });
    assert.throws(() => probe(1).toProbe(2), { message: /^r\|e\|1\|2\|3\|expect\(received\)\.toProbe\(expected\)/ });
  });
});
