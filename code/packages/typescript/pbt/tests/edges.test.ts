/**
 * Edge cases and verdict honesty (VER05 §7.1).
 *
 * The conformance corpus pins the happy paths.  These tests pin what happens at
 * the edges: a property that never ran, a shrinker that lies, an exception that
 * quotes a secret, and each branch of the two shrinkers.
 */
import { describe, it } from "node:test";
import * as assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as vm from "node:vm";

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
import { INTRINSICS, createOptionReader } from "../dist/pbt.js";

// Captured when this file loads, to compare the production record against.
const originalHasOwn = Object.hasOwn;

/** The message of a verdict that must be a failure with the given id. */
function failure(verdict: Verdict, id: string): string {
  assert.equal(verdict.status, "fail");
  if (verdict.status !== "fail") return "";
  assert.equal(verdict.failureId, id);
  return verdict.message;
}

describe("a property that never ran is not a pass", () => {
  const rejected: [string, unknown, string][] = [
    ["0", 0, "got 0"],
    ["-1", -1, "got -1"],
    ["0.5", 0.5, "got 0.5"],
    ["1.5", 1.5, "got 1.5"],
    ["NaN", Number.NaN, "got NaN"],
    ["Infinity", Number.POSITIVE_INFINITY, "got Infinity"],
    ["2^53", 2 ** 53, "got 9007199254740992"],
    ["the string 5", "5", "got of type string"],
    ["true", true, "got of type boolean"],
    ["null", null, "got of type object"],
    ["a bigint", 5n, "got of type bigint"],
    ["a symbol", Symbol("five"), "got of type symbol"],
  ];
  for (const [name, numTests, got] of rejected) {
    it(`numTests=${name} fails as exhausted without generating or evaluating`, () => {
      let calls = 0;
      const verdict = checkProperty(
        1n,
        { numTests } as PbtOptions,
        () => ++calls,
        () => {
          calls++;
          return true;
        },
      );
      assert.equal(
        failure(verdict, FID_EXHAUSTED),
        `no cases were evaluated: numTests must be a safe integer of at least 1, ${got}`,
      );
      assert.equal(calls, 0);
    });
  }

  it("numTests=1 evaluates exactly once", () => {
    let calls = 0;
    const verdict = checkProperty(1n, { numTests: 1 }, () => ++calls, () => true);
    assert.equal(verdict.status, "pass");
    assert.equal(calls, 1);
  });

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

describe("CI mode is injected and fails closed (VER05a §6.1)", () => {
  /** The failure message of a falsified property under `options`. */
  const message = (options: PbtOptions): string =>
    failure(checkProperty(1n, options, () => 100, () => false), FID_COUNTEREXAMPLE);

  /**
   * Evaluate the built engine in a context this test creates, where `process`
   * is a getter that counts its reads.  The engine has no imports, so its
   * source runs as a script once the `export` keywords are removed.
   */
  function sandboxed() {
    let reads = 0;
    const sandbox = Object.defineProperty({}, "process", {
      get() {
        reads++;
        return { env: { CI: "" } };
      },
    });
    const context = vm.createContext(sandbox);
    const built = readFileSync(new URL("../dist/pbt.js", import.meta.url), "utf-8");
    assert.doesNotMatch(built, /^import\b/m);
    const engine = vm.runInContext(
      `${built.replace(/^export (?=const |class |function )/gm, "")}\n;({ checkProperty })`,
      context,
    ) as { checkProperty: typeof checkProperty };
    return { engine, context, reads: () => reads };
  }

  const REDACTED = "property falsified after 1 iterations (shrunk in 0 steps)";

  it("shows the witness only when isCi is false", () => {
    assert.match(message({ isCi: false }), /minimal=100/);
  });

  for (const isCi of [true, undefined, null, 0, "false"]) {
    it(`redacts when isCi is ${JSON.stringify(isCi) ?? "absent"}`, () => {
      const text = message({ isCi } as PbtOptions);
      assert.equal(text, REDACTED);
    });
  }

  it("ignores an inherited isCi", () => {
    // Prototype chains this test builds: one level, and two.
    const near = Object.create({ isCi: false }) as PbtOptions;
    const far = Object.create(Object.create({ isCi: false })) as PbtOptions;
    for (const options of [{}, near, far]) {
      assert.equal(message(options), REDACTED);
    }
  });

  it("never reads the host environment", () => {
    const { engine, context, reads } = sandboxed();
    const run = (options: PbtOptions): string =>
      (engine.checkProperty(1n, options, () => 100, () => false) as { message: string }).message;
    const text = run({});
    assert.match(run({ isCi: false }), /minimal=100/);
    assert.equal(reads(), 0);
    assert.equal(text, REDACTED);
    // Negative control: the counter does see a read.
    vm.runInContext("process; globalThis.process", context);
    assert.equal(reads(), 2);
  });
});

describe("a hostile thrown value still yields a verdict (VER05a §6.3)", () => {
  const hostile: [string, () => unknown][] = [
    [
      "a Proxy whose getPrototypeOf trap throws",
      () =>
        new Proxy(
          {},
          {
            getPrototypeOf() {
              throw new Error("trap-secret");
            },
          },
        ),
    ],
    ["an object with no prototype", () => Object.create(null)],
    [
      "an Error whose message getter throws",
      () =>
        Object.defineProperty(new Error(), "message", {
          get() {
            throw new Error("getter-secret");
          },
        }),
    ],
  ];

  for (const [name, make] of hostile) {
    for (const isCi of [true, false]) {
      const suffix = isCi ? "" : ": [unprintable thrown value]";

      it(`from a generator: ${name}, isCi=${isCi}`, () => {
        const verdict = checkProperty(1n, { isCi }, () => {
          throw make();
        }, () => true);
        assert.equal(failure(verdict, FID_EXHAUSTED), `generator error at iteration 1${suffix}`);
      });

      it(`from a property: ${name}, isCi=${isCi}`, () => {
        const verdict = checkProperty(1n, { isCi }, () => 1, () => {
          throw make();
        });
        assert.equal(failure(verdict, FID_PANIC), `property evaluation panicked at iteration 1${suffix}`);
      });
    }
  }
});

describe("the shrink step count is checked before it is printed", () => {
  const secret = "secret-steps-7777";
  for (const steps of [secret, 1.5, Number.NaN, Number.POSITIVE_INFINITY, undefined]) {
    for (const isCi of [true, false]) {
      it(`prints 0 for ${String(steps)}, isCi=${isCi}`, () => {
        const verdict = checkProperty(
          1n,
          { numTests: 1, isCi },
          () => 100,
          () => false,
          () => [10, steps as number],
        );
        const text = failure(verdict, FID_COUNTEREXAMPLE);
        assert.match(text, isCi ? /shrunk in 0 steps/ : /after 0 shrink steps/);
        assert.ok(!text.includes(secret));
      });
    }
  }
});

describe("the shrink step count is clamped to the limit (VER05a §6.4)", () => {
  const cases: [number | undefined, number, number][] = [
    // maxShrinkSteps, reported by the shrinker, printed
    [undefined, 4242, 1000],
    [undefined, -7, 0],
    [undefined, 1000, 1000],
    [5, 4242, 5],
    [5, 3, 3],
    [0, 3, 0],
    [2000, 1500, 1500],
    [Number.NaN, 4242, 1000],
    [-1, 4242, 1000],
    [Number.POSITIVE_INFINITY, 4242, 1000],
  ];
  for (const [maxShrinkSteps, reported, printed] of cases) {
    for (const isCi of [true, false]) {
      it(`limit ${maxShrinkSteps}, reported ${reported}, isCi=${isCi}`, () => {
        const verdict = checkProperty(
          1n,
          { numTests: 1, isCi, maxShrinkSteps },
          () => 100,
          () => false,
          () => [10, reported],
        );
        const words = isCi ? `shrunk in ${printed} steps` : `after ${printed} shrink steps`;
        assert.ok(failure(verdict, FID_COUNTEREXAMPLE).includes(words));
      });
    }
  }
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

describe("every option is an own property (VER05a §6.5)", () => {
  /** Options that inherit `inherited` and own only what `own` lists. */
  const inheriting = (inherited: PbtOptions, own: PbtOptions = {}): PbtOptions =>
    Object.assign(Object.create(inherited) as PbtOptions, own);

  const calls = (options: PbtOptions): number => {
    let count = 0;
    checkProperty(1n, options, () => ++count, () => true);
    return count;
  };

  it("ignores an inherited numTests", () => {
    assert.equal(calls(inheriting({ numTests: 3 })), 100);
    assert.equal(calls(inheriting(inheriting({ numTests: 7 }))), 100);
    assert.equal(calls(inheriting({ numTests: 3 }, { numTests: 5 })), 5);
  });

  it("does not let an inherited maxShrinkSteps widen the step count or reach the shrinker", () => {
    let given: number | undefined;
    const options = inheriting({ maxShrinkSteps: 1_000_000 }, { numTests: 1 });
    const verdict = checkProperty(1n, options, () => 100, () => false, (_value, _prop, maxSteps) => {
      given = maxSteps;
      return [10, 999_999];
    });
    assert.equal(given, 1000);
    assert.match(failure(verdict, FID_COUNTEREXAMPLE), /shrunk in 1000 steps/);
  });

  it("ignores an inherited seed in assertProperty", () => {
    const seen: bigint[] = [];
    assertProperty(Gen.u64(), (x) => {
      seen.push(x);
    }, inheriting({ seed: 7n }));
    assert.equal(seen[0], new SplitMix64(42n).nextU64());
  });

  it("uses an own seed in assertProperty", () => {
    const seen: bigint[] = [];
    assertProperty(Gen.u64(), (x) => {
      seen.push(x);
    }, { seed: 7n, numTests: 1 });
    assert.deepEqual(seen, [new SplitMix64(7n).nextU64()]);
  });
});

describe("the own-property check is the one captured at load (VER05a §6.5)", () => {
  it("asks only the record it is given", () => {
    const asked: PropertyKey[] = [];
    const trusting = createOptionReader({
      hasOwn: (_target, name) => {
        asked.push(name);
        return true;
      },
    });
    assert.equal(trusting(Object.create({ numTests: 3 }) as PbtOptions, "numTests"), 3);
    const refusing = createOptionReader({ hasOwn: () => false });
    assert.equal(refusing({ numTests: 3 }, "numTests"), undefined);
    assert.deepEqual(asked, ["numTests"]);
  });

  it("defaults to Object.hasOwn as it was at load, in a frozen record", () => {
    assert.equal(Object.isFrozen(INTRINSICS), true);
    assert.deepEqual(Object.keys(INTRINSICS), ["hasOwn"]);
    assert.equal(INTRINSICS.hasOwn, originalHasOwn);
    assert.equal(createOptionReader()(Object.create({ numTests: 3 }) as PbtOptions, "numTests"), undefined);
  });
});

describe("a throwing maxShrinkSteps getter (VER05a §6.4)", () => {
  for (const isCi of [true, false]) {
    it(`still returns a verdict and shrinks with 1000, isCi=${isCi}`, () => {
      const options: PbtOptions = {
        numTests: 1,
        isCi,
        get maxShrinkSteps(): number {
          throw new Error("getter-secret");
        },
      };
      let given: number | undefined;
      const verdict = checkProperty(1n, options, () => 100, () => false, (_value, _prop, maxSteps) => {
        given = maxSteps;
        return [10, 4242];
      });
      assert.equal(given, 1000);
      const text = failure(verdict, FID_COUNTEREXAMPLE);
      assert.ok(text.includes(isCi ? "shrunk in 1000 steps" : "minimal=10 after 1000 shrink steps"));
      assert.ok(!text.includes("getter-secret"));
    });
  }
});

describe("every option is read before the property runs (VER05a §6.5)", () => {
  it("does not let the property widen maxShrinkSteps", () => {
    const options: PbtOptions = { numTests: 1 };
    let given: number | undefined;
    const property = (): boolean => {
      options.maxShrinkSteps = 1_000_000_000;
      return false;
    };
    checkProperty(1n, options, () => 100, property, (_value, _prop, maxSteps) => {
      given = maxSteps;
      return [10, 1];
    });
    assert.equal(given, 1000);
  });

  it("reads each option exactly once, also when the property passes", () => {
    const reads: string[] = [];
    const options = {
      get numTests() {
        reads.push("numTests");
        return 3;
      },
      get isCi() {
        reads.push("isCi");
        return true;
      },
      get maxShrinkSteps() {
        reads.push("maxShrinkSteps");
        return 5;
      },
    };
    checkProperty(1n, options, () => 100, () => true);
    assert.deepEqual(reads, ["numTests", "isCi", "maxShrinkSteps"]);
  });
});

describe("the CI report never serialises the input (VER05a §6.6)", () => {
  it("does not call toJSON", () => {
    let serialised = 0;
    const value = { toJSON: () => ++serialised };
    checkProperty(1n, { numTests: 1, isCi: true }, () => value, () => false);
    assert.equal(serialised, 0);
  });
});
