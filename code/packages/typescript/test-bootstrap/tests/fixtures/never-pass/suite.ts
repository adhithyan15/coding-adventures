/**
 * Specimen suite for tests/never-pass.test.ts, which runs it in a child process
 * both normally and under TF_SABOTAGE=never-pass.  The name prefix says what
 * each test must report:
 *
 *   asserts:  ok normally, not ok under sabotage
 *   empty:    ok both times, and named by the no-assertion diagnostic
 *   swallows: ok both times (the judge's all-must-fail rule catches it)
 *
 * It is not run by BUILD directly.
 */
import {
  after,
  assertProperty,
  beforeEach,
  describe,
  expect,
  expectCallOrder,
  fn,
  Gen,
  it,
  test,
} from "../../../dist/index.js";

describe("specimens", () => {
  // Setup checks must not fail the tests beside them.
  expect(1).toBe(1);
  beforeEach(() => expect(1).toBe(1));
  after(() => expect(1).toBe(1));
  beforeEach((_t: unknown, done: () => void) => {
    expect(1).toBe(1);
    done();
  });

  it("asserts: equality", () => expect(1).toBe(1));
  test("asserts: negated", () => expect(1).not.toBe(2));
  it("asserts: async", async () => {
    await Promise.resolve();
    expect([1]).toEqual([1]);
  });
  it("asserts: resolves", async () => await expect(Promise.resolve(1)).resolves.toBe(1));
  it("asserts: rejects", async () => await expect(Promise.reject(new Error("no"))).rejects.toThrow("no"));
  it("asserts: throws", () =>
    expect(() => {
      throw new Error("no");
    }).toThrow("no"));
  it("asserts: call order", () => {
    const a = fn();
    const b = fn();
    a();
    b();
    expectCallOrder(a, b);
  });
  it("asserts: property", () => assertProperty(new Gen((rng) => Number(rng.nextU64() % 8n)), (n) => n < 8));
  it("asserts: callback style", (_t: unknown, done: () => void) => {
    expect(1).toBe(1);
    done();
  });
  it.each([1, 2])("asserts: each %d", (n: number) => expect(n).toBeGreaterThan(0));

  it("empty: nothing", () => {});
  it("empty: only calls expect()", () => {
    expect(1);
  });
  it("empty: no body");
  it("empty: callback style", (_t: unknown, done: () => void) => done());

  it("swallows: the failure", () => {
    try {
      expect(1).toBe(1);
    } catch {
      // A test like this can never fail, so it proves nothing.
    }
  });
});
