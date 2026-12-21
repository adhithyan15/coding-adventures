/**
 * CI-S16 R5: test-bootstrap's public objects are frozen, so a consumer that
 * patches them fails at the patch site.  This file is the negative control
 * (every patch shape must throw) plus a positive control (normal use works).
 *
 * ES modules are strict, so a write to a frozen object throws TypeError.
 */
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  expect,
  Expectation,
  AssertionError,
  asymmetric,
  AsymmetricMatcher,
  vi,
  fn,
  spyOn,
  Ctx,
  Suite,
  LBool,
} from "../dist/index.js";

// Patch shapes are written through `any` so the file type-checks; the point
// is the runtime refusal.
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const P = Expectation.prototype as any;
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const E = expect as any;
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const V = vi as any;

describe("frozen public objects (CI-S16 R5)", () => {
  it("Object.isFrozen is true for each public object", () => {
    const anyMatcher = expect.any(Number);
    const subclassProto = Object.getPrototypeOf(anyMatcher);
    const frozen: [string, object][] = [
      ["Expectation", Expectation],
      ["Expectation.prototype", Expectation.prototype],
      ["expect", expect],
      ["asymmetric", asymmetric],
      ["AsymmetricMatcher", AsymmetricMatcher],
      ["AsymmetricMatcher.prototype", AsymmetricMatcher.prototype],
      ["AnyOf.prototype", subclassProto],
      ["AnyOf", subclassProto.constructor],
      ["vi", vi],
      ["AssertionError", AssertionError],
      ["AssertionError.prototype", AssertionError.prototype],
      ["Ctx", Ctx],
      ["Ctx.prototype", Ctx.prototype],
      ["Suite", Suite],
      ["Suite.prototype", Suite.prototype],
      ["LBool", LBool],
    ];
    for (const [name, obj] of frozen) {
      assert.equal(Object.isFrozen(obj), true, `${name} must be frozen`);
    }
    for (const make of [
      () => expect.anything(),
      () => expect.objectContaining({}),
      () => expect.arrayContaining([]),
      () => expect.stringContaining("x"),
      () => expect.stringMatching("x"),
    ]) {
      const m = make();
      assert.equal(Object.isFrozen(Object.getPrototypeOf(m)), true);
      assert.equal(Object.isFrozen(Object.getPrototypeOf(m).constructor), true);
    }
  });

  it("assigning Expectation.prototype.rejects throws", () => {
    assert.throws(() => {
      P.rejects = function () {
        return undefined;
      };
    }, TypeError);
  });

  it("overwriting an existing matcher throws", () => {
    assert.throws(() => {
      P.toBe = () => undefined;
    }, TypeError);
  });

  it("adding a new matcher to Expectation.prototype throws", () => {
    assert.throws(() => {
      P.newMatcher = () => undefined;
    }, TypeError);
  });

  it("adding a property to expect throws", () => {
    assert.throws(() => {
      E.foo = 1;
    }, TypeError);
    assert.throws(() => {
      E.any = () => undefined;
    }, TypeError);
  });

  it("replacing vi.fn throws", () => {
    assert.throws(() => {
      V.fn = () => undefined;
    }, TypeError);
  });

  it("Object.defineProperty on Expectation.prototype throws", () => {
    assert.throws(
      () => Object.defineProperty(Expectation.prototype, "rejects", { value: 1 }),
      TypeError,
    );
    assert.throws(
      () => Object.defineProperty(Expectation.prototype, "extra", { value: 1 }),
      TypeError,
    );
  });

  it("Object.setPrototypeOf on Expectation.prototype throws", () => {
    assert.throws(() => Object.setPrototypeOf(Expectation.prototype, {}), TypeError);
  });

  it("deleting from frozen objects throws", () => {
    assert.throws(() => {
      delete P.toBe;
    }, TypeError);
  });

  it("patching AssertionError, Ctx, Suite, asymmetric and LBool throws", () => {
    assert.throws(() => {
      (AssertionError.prototype as unknown as Record<string, unknown>).extra = 1;
    }, TypeError);
    assert.throws(() => {
      (Ctx.prototype as unknown as Record<string, unknown>).deepEqual = () => undefined;
    }, TypeError);
    assert.throws(() => {
      (Suite.prototype as unknown as Record<string, unknown>).add = () => undefined;
    }, TypeError);
    assert.throws(() => {
      (asymmetric as unknown as Record<string, unknown>).any = () => undefined;
    }, TypeError);
    assert.throws(() => {
      (LBool as unknown as Record<string, unknown>).True = 5;
    }, TypeError);
    assert.throws(() => {
      (AsymmetricMatcher.prototype as unknown as Record<string, unknown>).describe = () => "";
    }, TypeError);
  });
});

describe("normal use still works with frozen objects (positive control)", () => {
  it("matchers, .not and asymmetric matchers", () => {
    expect(1).toBe(1);
    expect(1).not.toBe(2);
    expect({ a: 1, b: [2] }).toEqual({ a: expect.any(Number), b: expect.arrayContaining([2]) });
    assert.throws(() => expect(1).toBe(2), AssertionError);
  });

  it("AssertionError instances keep their name, actual and expected", () => {
    const e = new AssertionError("boom", 1, 2);
    assert.equal(e.name, "AssertionError");
    assert.equal(e.actual, 1);
    assert.equal(e.expected, 2);
    assert.ok(e instanceof Error);
    assert.ok(e instanceof AssertionError);
  });

  it(".resolves and .rejects", async () => {
    await expect(Promise.resolve(3)).resolves.toBe(3);
    await expect(Promise.reject(new Error("bad"))).rejects.toThrow("bad");
    await assert.rejects(expect(Promise.resolve(1)).rejects.toThrow("x"), AssertionError);
  });

  it("fn() and spyOn() objects remain configurable per instance", () => {
    const f = fn((x: number) => x + 1);
    f.mockReturnValueOnce(10);
    assert.equal(f(1), 10);
    assert.equal(f(1), 2);
    f.extra = 1 as never; // per-instance objects are not frozen
    assert.equal(Object.isFrozen(f), false);
    assert.equal(Object.isFrozen(f.mock), false);

    const target = { go: (n: number) => n * 2 };
    const spy = spyOn(target, "go");
    assert.equal(target.go(2), 4);
    spy.mockImplementation(() => 99);
    assert.equal(target.go(2), 99);
    spy.mockRestore();
    assert.equal(target.go(2), 4);
    assert.equal(vi.fn().mock.calls.length, 0);
  });

  it("Ctx and Suite instances still work", async () => {
    const ctx = new Ctx(1n, false);
    assert.equal(ctx.seed, 1n);
    const suite = new Suite();
    suite.add("a/b", () => undefined);
    assert.ok(suite);
  });
});
