/**
 * Campaign and mutator edge cases.
 *
 * The conformance corpus pins single mutations.  These tests pin the campaign:
 * what is admitted, how crashes are deduplicated, and what the minimiser keeps.
 */
import { describe, it } from "node:test";
import * as assert from "node:assert/strict";

import {
  MAX_RECORDED_CRASHES,
  bitFlip,
  byteFlip,
  formatTapFailure,
  boundaryInsert,
  byteArithmetic,
  crashSignature,
  fuzzTarget,
  minimizeCrashingInput,
  type CoverageBitmap,
  type FuzzOutcome,
} from "../dist/index.js";

const PASS: FuzzOutcome = { status: "pass" };
const crash = (kind: string): FuzzOutcome => ({ status: "crash", kind, frames: ["f"] });
const bytes = (...values: number[]): Uint8Array => new Uint8Array(values);

describe("width-2 arithmetic and boundary values", () => {
  it("carries across the two bytes in each byte order", () => {
    assert.deepEqual(byteArithmetic(bytes(0xff, 0x00), 0, 1, 2, "little"), bytes(0x00, 0x01));
    assert.deepEqual(byteArithmetic(bytes(0x00, 0xff), 0, 1, 2, "big"), bytes(0x01, 0x00));
  });

  it("writes a two-byte boundary value in each byte order", () => {
    assert.deepEqual(boundaryInsert(bytes(0, 0, 9), 0, 2, 0x1234, "little"), bytes(0x34, 0x12, 9));
    assert.deepEqual(boundaryInsert(bytes(0, 0, 9), 0, 2, 0x1234, "big"), bytes(0x12, 0x34, 9));
  });

  it("wraps below zero and leaves the source unchanged", () => {
    const source = bytes(0, 0);
    assert.deepEqual(byteArithmetic(source, 0, -1, 2), bytes(0xff, 0xff));
    assert.deepEqual(source, bytes(0, 0));
  });
});

describe("minimizeCrashingInput byte zeroing", () => {
  it("does not retry a byte that is already zero", () => {
    const tried: number[][] = [];
    const result = minimizeCrashingInput(bytes(0), crashSignature("A", ["f"]), (input) => {
      tried.push([...input]);
      return crash("A");
    });
    assert.deepEqual(result, bytes(0));
    assert.deepEqual(tried, []);
  });

  it("zeroes a byte that the crash does not depend on", () => {
    const result = minimizeCrashingInput(bytes(5), crashSignature("A", ["f"]), () => crash("A"));
    assert.deepEqual(result, bytes(0));
  });

  it("restores a byte whose zeroing turns it into a different crash", () => {
    const result = minimizeCrashingInput(bytes(5), crashSignature("A", ["f"]), (input) =>
      crash(input[0] === 0 ? "B" : "A"),
    );
    assert.deepEqual(result, bytes(5));
  });
});

describe("fuzzTarget campaign", () => {
  /** Every input a campaign hands to its target, as arrays. */
  function record(
    corpus: Uint8Array[],
    opts: Parameters<typeof fuzzTarget>[1],
    target: (input: Uint8Array, cov: CoverageBitmap, call: number) => FuzzOutcome,
  ) {
    const inputs: number[][] = [];
    const report = fuzzTarget(corpus, opts, (input, cov) => {
      inputs.push([...input]);
      return target(input, cov, inputs.length);
    });
    return { inputs, report };
  }
  const oneEdge = (_input: Uint8Array, cov: CoverageBitmap): FuzzOutcome => {
    cov.recordEdge(1);
    return PASS;
  };

  it("defaults to 1000 iterations, seed 42, 4096 bytes and energy 10", () => {
    const implicit = record([bytes(1, 2)], undefined, oneEdge);
    const explicit = record([bytes(1, 2)], { maxIterations: 1000, seed: 42, maxInputLen: 4096, baseEnergy: 10 }, oneEdge);
    assert.equal(implicit.report.iterations, 1000);
    assert.deepEqual(implicit.inputs, explicit.inputs);
  });

  it("starts from one zero byte when the corpus is empty", () => {
    const { inputs, report } = record([], { maxIterations: 1 }, oneEdge);
    assert.deepEqual(inputs[0], [0]);
    assert.equal(report.iterations, 1);
    assert.equal(report.admittedSeeds, 1);
  });

  it("does not admit a second seed that adds no coverage", () => {
    const { report } = record([bytes(1), bytes(2)], { maxIterations: 0 }, oneEdge);
    assert.equal(report.admittedSeeds, 1);
    assert.equal(report.totalEdges, 1);
  });

  it("admits a mutant that reaches a new edge", () => {
    const { report } = record([bytes(1)], { maxIterations: 5 }, (_input, cov, call) => {
      cov.recordEdge(call);
      return PASS;
    });
    assert.equal(report.admittedSeeds, 6);
    assert.equal(report.totalEdges, 6);
  });

  it("admits neither coverage nor seed from a mutant that times out or runs out of memory", () => {
    const { report } = record([bytes(1)], { maxIterations: 20 }, (_input, cov, call) => {
      cov.recordEdge(call);
      if (call === 1) return PASS;
      return call % 2 === 0 ? { status: "timeout" } : { status: "oom" };
    });
    assert.equal(report.iterations, 20);
    assert.equal(report.admittedSeeds, 1);
    assert.equal(report.totalEdges, 1);
    assert.deepEqual(report.crashes, []);
  });

  it("truncates mutants, but not initial seeds, to maxInputLen", () => {
    const { inputs } = record([bytes(1, 2, 3, 4)], { maxIterations: 50, maxInputLen: 2 }, oneEdge);
    assert.equal(inputs[0].length, 4);
    assert.ok(inputs.slice(1).every((input) => input.length <= 2));
    assert.ok(inputs.slice(1).some((input) => input.length === 2));
  });

  it("keeps the shortest input seen for a repeated mutant crash", () => {
    const seed = bytes(1, 2, 3, 4, 5, 6, 7, 8);
    const { inputs, report } = record([seed], { maxIterations: 200 }, (_input, cov, call) => {
      cov.recordEdge(1);
      return call === 1 ? PASS : crash("Always");
    });
    const lengths = inputs.slice(1).map((input) => input.length);
    assert.equal(report.crashes.length, 1);
    assert.equal(report.crashes[0].hits, 200);
    assert.equal(report.crashes[0].minimalInput.length, Math.min(...lengths));
    assert.ok(Math.min(...lengths) < lengths[0], "the campaign must find a shorter input after the first");
  });

  it("reports crashing initial seeds with one signature once", () => {
    const { report } = record([bytes(9, 9, 9), bytes(9), bytes(9, 9)], { maxIterations: 5 }, () => crash("Init"));
    assert.equal(report.iterations, 0);
    assert.equal(report.crashes.length, 1);
    assert.equal(report.crashes[0].hits, 3);
    assert.deepEqual(report.crashes[0].minimalInput, bytes(9));
  });
});

describe("every returned outcome is accounted (VER06b §9.1)", () => {
  const TIMEOUT: FuzzOutcome = { status: "timeout" };
  const OOM: FuzzOutcome = { status: "oom" };
  const NONE = { calls: 0, pass: 0, crash: 0, timeout: 0, oom: 0 };
  const edgePass = (cov: CoverageBitmap): FuzzOutcome => {
    cov.recordEdge(7);
    return PASS;
  };
  /** A target whose n-th call (from 1) is decided by `plan`. */
  const planned = (plan: (call: number, cov: CoverageBitmap) => FuzzOutcome) => {
    let call = 0;
    return (_input: Uint8Array, cov: CoverageBitmap): FuzzOutcome => plan(++call, cov);
  };

  for (const outcome of [TIMEOUT, OOM]) {
    const field = outcome.status as "timeout" | "oom";

    it(`a target that always returns ${field} is not clean`, () => {
      const report = fuzzTarget([bytes(1), bytes(2)], { maxIterations: 9 }, () => outcome);
      assert.deepEqual(report.triage, { ...NONE, calls: 2, [field]: 2 });
      assert.deepEqual(report.mutation, NONE);
      assert.equal(report.clean, false);
    });

    it(`one ${field} among passing seeds is not clean`, () => {
      const report = fuzzTarget(
        [bytes(1), bytes(2)],
        { maxIterations: 5 },
        planned((call, cov) => (call === 2 ? outcome : edgePass(cov))),
      );
      assert.deepEqual(report.triage, { ...NONE, calls: 2, pass: 1, [field]: 1 });
      assert.deepEqual(report.mutation, { ...NONE, calls: 5, pass: 5 });
      assert.equal(report.clean, false);
    });

    it(`one ${field} from a mutant is not clean`, () => {
      const report = fuzzTarget(
        [bytes(1)],
        { maxIterations: 5 },
        planned((call, cov) => (call === 4 ? outcome : edgePass(cov))),
      );
      assert.deepEqual(report.mutation, { ...NONE, calls: 5, pass: 4, [field]: 1 });
      assert.equal(report.iterations, 5);
      assert.equal(report.clean, false);
    });
  }

  it("counts crashes in the phase where they happen", () => {
    const report = fuzzTarget(
      [bytes(1), bytes(2)],
      { maxIterations: 3 },
      planned((call, cov) => (call === 2 || call === 4 ? crash("C") : edgePass(cov))),
    );
    assert.deepEqual(report.triage, { ...NONE, calls: 2, pass: 1, crash: 1 });
    assert.deepEqual(report.mutation, { ...NONE, calls: 3, pass: 2, crash: 1 });
    assert.equal(report.crashes[0].hits, 2);
    assert.equal(report.clean, false);
  });

  it("is clean when a supplied seed and every mutant pass", () => {
    const report = fuzzTarget([bytes(1)], { maxIterations: 3 }, (_input, cov) => edgePass(cov));
    assert.equal(report.clean, true);
    assert.equal(report.usedFallbackSeed, false);
    assert.equal(report.unrecordedCrashOutcomes, 0);
  });

  it("is not clean without a mutation call", () => {
    const report = fuzzTarget([bytes(1)], { maxIterations: 0 }, (_input, cov) => edgePass(cov));
    assert.equal(report.clean, false);
  });

  it("is not clean on the fallback seed", () => {
    const report = fuzzTarget([], { maxIterations: 3 }, (_input, cov) => edgePass(cov));
    assert.equal(report.usedFallbackSeed, true);
    assert.equal(report.mutation.pass, 3);
    assert.equal(report.clean, false);
  });

  for (const at of [1, 2]) {
    it(`refuses a status outside the four, from call ${at}`, () => {
      const odd = { status: "Timeout" } as unknown as FuzzOutcome;
      assert.throws(
        () => fuzzTarget([bytes(1)], { maxIterations: 3 }, planned((call, cov) => (call === at ? odd : edgePass(cov)))),
        { name: "TypeError", message: "target returned an unknown fuzz outcome" },
      );
    });
  }
});

describe("crash records are bounded (VER06b §9.2)", () => {
  it("keeps the first 1024 signatures and counts the rest", () => {
    assert.equal(MAX_RECORDED_CRASHES, 1024);
    // Every seed has its own signature, except the last, which repeats the first.
    const distinct = MAX_RECORDED_CRASHES + 5;
    let call = 0;
    const seeds = Array.from({ length: distinct + 1 }, () => bytes(1));
    const report = fuzzTarget(seeds, { maxIterations: 0 }, () => {
      const n = call++;
      return crash(`K${n === distinct ? 0 : n}`);
    });
    assert.equal(report.crashes.length, MAX_RECORDED_CRASHES);
    assert.equal(report.crashes[0].kind, "K0");
    assert.equal(report.crashes[0].hits, 2);
    assert.equal(report.crashes.at(-1)!.kind, "K1023");
    assert.equal(report.unrecordedCrashOutcomes, 5);
    assert.equal(report.triage.crash, distinct + 1);
    assert.equal(report.clean, false);
  });
});

describe("flip windows cost O(length), not O(count) (VER06b §9.3)", () => {
  /** The definition, one visit at a time, for small counts. */
  const naive = (data: Uint8Array, offset: number, count: number, unit: 1 | 8): Uint8Array => {
    const out = new Uint8Array(data);
    const length = data.length * unit;
    for (let i = 0; i < count; i++) {
      const pos = ((offset % length) + i) % length;
      if (unit === 8) out[Math.floor(pos / 8)] ^= 1 << (pos % 8);
      else out[pos] ^= 0xff;
    }
    return out;
  };

  it("matches the one-visit-at-a-time definition", () => {
    const data = bytes(0x0f, 0xa5, 0x00);
    for (let count = 0; count <= 80; count++) {
      for (const offset of [0, 1, 9, Number.MAX_SAFE_INTEGER - 80]) {
        assert.deepEqual(bitFlip(data, offset, count), naive(data, offset, count, 8), `bit ${offset} ${count}`);
        assert.deepEqual(byteFlip(data, offset, count), naive(data, offset, count, 1), `byte ${offset} ${count}`);
      }
    }
  });

  it("returns for the largest safe count", () => {
    // 2^53-1 = 16 * (2^49-1) + 15: an odd number of passes, then 15 bits.
    assert.deepEqual(bitFlip(bytes(0, 0), 0, Number.MAX_SAFE_INTEGER), bytes(0x00, 0x80));
    // 2^53-1 = 2 * (2^52-1) + 1: an odd number of passes, then 1 byte.
    assert.deepEqual(byteFlip(bytes(0, 0), 0, Number.MAX_SAFE_INTEGER), bytes(0x00, 0xff));
  });

  for (const count of [-1, 1.5, Number.NaN, Number.POSITIVE_INFINITY, 2 ** 53]) {
    it(`refuses count=${count}, even on an empty buffer`, () => {
      for (const data of [bytes(1), bytes()]) {
        assert.throws(() => bitFlip(data, 0, count), RangeError);
        assert.throws(() => byteFlip(data, 0, count), RangeError);
      }
    });
  }
});

describe("flip offsets must be whole and non-negative (VER06b §9.3)", () => {
  for (const offset of [-1, 1.5, Number.NaN, Number.POSITIVE_INFINITY, 2 ** 53, "1" as unknown as number]) {
    it(`refuses offset=${typeof offset} ${offset}, even on an empty buffer`, () => {
      for (const data of [bytes(0, 0, 0, 0), bytes()]) {
        assert.throws(() => bitFlip(data, offset, 4), { name: "RangeError", message: /bitOffset/ });
        assert.throws(() => byteFlip(data, offset, 4), { name: "RangeError", message: /byteOffset/ });
      }
    });
  }
});

describe("fuzzTarget checks its numeric options first (VER06b §9.0)", () => {
  const ranges = [
    ["maxIterations", 100_000],
    ["maxInputLen", 1_048_576],
    ["baseEnergy", 65_536],
  ] as const;
  for (const [name, max] of ranges) {
    for (const value of [-1, 1.5, Number.NaN, Number.POSITIVE_INFINITY, max + 1, "5"]) {
      it(`refuses ${name}=${typeof value} ${value} without calling the target`, () => {
        let calls = 0;
        const options = { maxIterations: 1, [name]: value } as Parameters<typeof fuzzTarget>[1];
        assert.throws(
          () =>
            fuzzTarget([bytes(1)], options, () => {
              calls++;
              return PASS;
            }),
          { name: "RangeError", message: `${name} must be a safe integer from 0 to ${max}` },
        );
        assert.equal(calls, 0);
      });
    }

    it(`accepts ${name} at 0 and at ${max}`, () => {
      for (const value of [0, max]) {
        // Only the option under test leaves the small defaults.  Mutants time
        // out: a passing one has its whole bitmap scanned, and 100,000 of
        // those overflow node's 32-bit coverage hit counts.
        const options = { maxIterations: 3, maxInputLen: 8, baseEnergy: 1000, [name]: value };
        let calls = 0;
        const report = fuzzTarget([bytes(1)], options, () => (++calls === 1 ? PASS : { status: "timeout" }));
        assert.equal(report.iterations, options.maxIterations);
      }
    });
  }
});

describe("a crash record keeps its own frames (VER06b §9.2)", () => {
  it("is not changed when the target reuses its array", () => {
    const frames = ["first"];
    const report = fuzzTarget([bytes(1)], { maxIterations: 0 }, () => ({ status: "crash", kind: "K", frames }));
    frames[0] = "changed";
    frames.push("more");
    assert.deepEqual(report.crashes[0].frames, ["first"]);
  });
});

describe("formatTapFailure cannot be made to forge TAP (VER06b §9.3)", () => {
  it("leaves well-formed arguments alone", () => {
    assert.equal(
      formatTapFailure(3, "pkg/ct_compare.v-1", "fuzz-crash", "3a8f19b2"),
      "not ok 3 - pkg/ct_compare.v-1 [fuzz-crash:3a8f19b2]",
    );
  });

  it("replaces line breaks, controls and directives in every argument", () => {
    const line = formatTapFailure(1, "a\nok 2\r # TODO\u2028\u0000\u001b", "f\nok 3", "0\nAz");
    assert.equal(line, "not ok 1 - a_ok_2____TODO___ [f_ok_3:0___]");
  });

  const forger = { replace: () => "x\nok 9" } as unknown as string;
  for (const [name, value] of [
    ["an object with its own replace", forger],
    ["a number", 7 as unknown as string],
    ["undefined", undefined as unknown as string],
    ["a String object", new String("a\nok 9") as unknown as string],
  ] as const) {
    it(`prints _ for ${name} in every position`, () => {
      assert.equal(formatTapFailure(1, value, value, value), "not ok 1 - _ [_:_]");
    });
  }

  for (const testNum of [-1, 1.5, Number.NaN, "1\nok 9" as unknown as number]) {
    it(`prints test number 0 for ${JSON.stringify(testNum)}`, () => {
      assert.equal(formatTapFailure(testNum, "t", "fuzz-crash", "00"), "not ok 0 - t [fuzz-crash:00]");
    });
  }
});

describe("which edges a campaign collects", () => {
  // The campaign reads the edges back out of the bitmap. These are the last bit
  // of the first byte, of the second and of the whole map: a scan that stops
  // one bit short of a byte loses them.
  it("keeps the last bit of a byte, from a seed and from a mutant", () => {
    let calls = 0;
    const report = fuzzTarget([bytes(1)], { maxIterations: 1 }, (_input, cov) => {
      calls++;
      for (const edge of calls === 1 ? [7, 15, 65535] : [23]) cov.recordEdge(edge);
      return PASS;
    });
    assert.equal(report.totalEdges, 4);
    assert.equal(report.admittedSeeds, 2);
  });
});
