/**
 * Edge cases and verdict honesty (VER05 §7.1).
 *
 * The conformance corpus pins the happy paths.  These tests pin what happens at
 * the edges: a property that never ran, a shrinker that lies, an exception that
 * quotes a secret, and each branch of the two shrinkers.
 */
import { describe, it } from "node:test";
import * as assert from "node:assert/strict";

import {
  SplitMix64,
  Gen,
  FID_COUNTEREXAMPLE,
  FID_EXHAUSTED,
  FID_PANIC,
  assertProperty,
  boundedU64,
  checkProperty,
  shrinkInt,
  shrinkList,
  simulateReplay,
  type PbtOptions,
  type Verdict,
} from "../dist/index.js";

/** The message of a verdict that must be a failure with the given id. */
function failure(verdict: Verdict, id: string): string {
  assert.equal(verdict.status, "fail");
  if (verdict.status !== "fail") return "";
  assert.equal(verdict.failureId, id);
  return verdict.message;
}

describe("a property that never ran is not a pass", () => {
  for (const numTests of [0, -1, 0.5, Number.NaN]) {
    it(`numTests=${numTests} fails as exhausted without evaluating`, () => {
      let calls = 0;
      const verdict = checkProperty(1n, { numTests }, () => 1, () => {
        calls++;
        return true;
      });
      assert.match(failure(verdict, FID_EXHAUSTED), /no cases were evaluated/);
      assert.equal(calls, 0);
    });
  }

  it("assertProperty throws for numTests=0", () => {
    assert.throws(
      () => assertProperty(Gen.bool(), () => true, { numTests: 0 }),
      /\[property-exhausted\] no cases were evaluated/,
    );
  });

  it("numTests defaults to 100", () => {
    let calls = 0;
    const verdict = checkProperty(1n, {}, () => 1, () => {
      calls++;
      return true;
    });
    assert.equal(verdict.status, "pass");
    assert.equal(calls, 100);
  });
});

describe("the reported witness is re-checked against the property", () => {
  const options: PbtOptions = { numTests: 1, isCi: false };
  const small = (x: number): boolean => x < 10;

  it("keeps a shrunk value that still falsifies", () => {
    const verdict = checkProperty(1n, options, () => 100, small, () => [10, 3]);
    assert.match(failure(verdict, FID_COUNTEREXAMPLE), /minimal=10 after 3 shrink steps/);
  });

  it("rejects a shrunk value that passes", () => {
    const verdict = checkProperty(1n, options, () => 100, small, () => [0, 7]);
    assert.match(failure(verdict, FID_COUNTEREXAMPLE), /initial=100, minimal=100 after 0 shrink steps/);
  });

  it("rejects a shrunk value on which the property throws", () => {
    const prop = (x: number): boolean => {
      if (x === 0) throw new Error("boom");
      return x < 10;
    };
    const verdict = checkProperty(1n, options, () => 100, prop, () => [0, 7]);
    assert.match(failure(verdict, FID_COUNTEREXAMPLE), /minimal=100 after 0 shrink steps/);
  });

  it("falls back to the original when the shrinker itself throws", () => {
    const verdict = checkProperty(1n, options, () => 100, small, () => {
      throw new Error("shrinker broke");
    });
    assert.match(failure(verdict, FID_COUNTEREXAMPLE), /minimal=100 after 0 shrink steps/);
  });

  it("passes maxShrinkSteps to the shrinker, 1000 by default", () => {
    const seen: (number | undefined)[] = [];
    const shrink = (v: number, _p: unknown, maxSteps?: number): [number, number] => {
      seen.push(maxSteps);
      return [v, 0];
    };
    checkProperty(1n, options, () => 100, small, shrink);
    checkProperty(1n, { ...options, maxShrinkSteps: 5 }, () => 100, small, shrink);
    assert.deepEqual(seen, [1000, 5]);
  });
});

describe("CI mode says nothing that was thrown", () => {
  // A thrown error often quotes the input (a failed assertion does), so its
  // text is as sensitive as the counterexample that CI mode already redacts.
  const secret = "secret-input-4242";
  const throwing = (): never => {
    throw new Error(secret);
  };

  it("redacts a property panic", () => {
    const verdict = checkProperty(1n, { isCi: true }, () => 1, throwing);
    assert.equal(failure(verdict, FID_PANIC), "property evaluation panicked at iteration 1");
  });

  it("redacts a generator error", () => {
    const verdict = checkProperty(1n, { isCi: true }, throwing, () => true);
    assert.equal(failure(verdict, FID_EXHAUSTED), "generator error at iteration 1");
  });

  it("keeps the text outside CI, for Errors and for other thrown values", () => {
    const options: PbtOptions = { isCi: false };
    const prop = checkProperty(1n, options, () => 1, () => {
      throw "a bare string";
    });
    assert.equal(failure(prop, FID_PANIC), "property evaluation panicked at iteration 1: a bare string");
    const gen = checkProperty(1n, options, () => {
      throw 7;
    }, () => true);
    assert.equal(failure(gen, FID_EXHAUSTED), "generator error at iteration 1: 7");
  });
});

describe("CI mode defaults from the CI environment variable", () => {
  /** Run one failing check while `globalThis.process` is replaced. */
  function messageWith(host: unknown): string {
    const original = Object.getOwnPropertyDescriptor(globalThis, "process")!;
    Object.defineProperty(globalThis, "process", { value: host, configurable: true, writable: true });
    try {
      return failure(checkProperty(1n, {}, () => 100, () => false), FID_COUNTEREXAMPLE);
    } finally {
      Object.defineProperty(globalThis, "process", original);
    }
  }

  it("redacts when CI is set", () => {
    const message = messageWith({ env: { CI: "true" } });
    assert.match(message, /repro-fnv: [0-9a-f]{16}/);
    assert.doesNotMatch(message, /100/);
  });

  it("shows the witness when CI is unset", () => {
    assert.match(messageWith({ env: {} }), /minimal=100/);
  });

  it("shows the witness on a host with no process object", () => {
    assert.match(messageWith(undefined), /minimal=100/);
  });
});

describe("reporting a value that cannot be serialised", () => {
  it("still returns a verdict", () => {
    // A cycle defeats JSON.stringify, and a null prototype defeats String().
    const value = Object.create(null) as Record<string, unknown>;
    value.self = value;
    const verdict = checkProperty(1n, { isCi: false }, () => value, () => false);
    assert.match(failure(verdict, FID_COUNTEREXAMPLE), /initial=\[unserializable\]/);
  });

  it("writes bigints as decimal strings", () => {
    const verdict = checkProperty(1n, { isCi: false }, () => [5n], () => false);
    assert.match(failure(verdict, FID_COUNTEREXAMPLE), /initial=\["5"\]/);
  });
});

describe("assertProperty defaults", () => {
  it("uses seed 42 and treats a void result as a pass", () => {
    const seen: bigint[] = [];
    assertProperty(Gen.u64(), (x) => {
      seen.push(x);
    });
    const rng = new SplitMix64(42n);
    assert.deepEqual(seen, Array.from({ length: 100 }, () => rng.nextU64()));
  });

  it("treats a false result as a failure", () => {
    assert.throws(() => assertProperty(Gen.bool(), () => false), /\[property-counterexample\]/);
  });
});

describe("shrinker branches", () => {
  const without99 = (xs: bigint[]): boolean => !xs.includes(99n);

  it("boundedU64 uses the 32-bit draw for a small bound", () => {
    const a = new SplitMix64(7n);
    const b = new SplitMix64(7n);
    for (let i = 0; i < 20; i++) assert.equal(boundedU64(a, 10n), BigInt(b.bounded(10)));
  });

  it("shrinkInt takes no step when it starts at the target", () => {
    assert.deepEqual(shrinkInt(5n, 5n, 0n, 10n, () => false), [5n, 0]);
  });

  it("shrinkList bisects to the left half", () => {
    assert.deepEqual(shrinkList([99n, 1n, 2n, 3n], 0n, without99), [[99n], 2]);
  });

  it("shrinkList bisects to the right half", () => {
    assert.deepEqual(shrinkList([1n, 2n, 3n, 99n], 0n, without99), [[99n], 2]);
  });

  it("shrinkList raises negative elements towards the target", () => {
    // -10 -> -5 by halving, then -4 by one step; -3 would pass.
    assert.deepEqual(shrinkList([-10n], 0n, (xs) => xs.every((x) => x > -4n)), [[-4n], 2]);
  });

  it("simulateReplay refuses a property nothing falsifies", () => {
    assert.throws(() => simulateReplay(1n, () => true), /not falsified within 1000 draws/);
  });
});
