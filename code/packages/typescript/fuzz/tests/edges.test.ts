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
  MAX_CRASH_FRAMES,
  MAX_CRASH_TEXT_UNITS,
  MAX_CRASH_INPUT_BYTES,
  MAX_CRASH_INPUT_TOTAL_BYTES,
  MAX_SEED_BYTES,
  MAX_CORPUS_BYTES,
  SplitMix64,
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
  type CrashRecord,
} from "../dist/index.js";
import {
  INTRINSICS,
  admitSeeds,
  createCrashReader,
  createInputKeeper,
  createTapFormatter,
  type Intrinsics,
} from "../dist/fuzz.js";

// The built-ins as they were when this file loaded, to compare the production
// record against.
const ORIGINALS = Object.freeze({
  charCodeAt: String.prototype.charCodeAt,
  fromCharCode: String.fromCharCode,
  isArray: Array.isArray,
  isSafeInteger: Number.isSafeInteger,
  defineProperty: Reflect.defineProperty,
  hasOwn: Object.hasOwn,
  encode: TextEncoder.prototype.encode,
  typedLength: Object.getOwnPropertyDescriptor(Object.getPrototypeOf(Uint8Array.prototype), "length")!.get,
});

/** The production record with some members replaced.  Nothing global changes. */
const fakeIntrinsics = (over: Record<string, unknown>): Intrinsics =>
  Object.freeze({ ...INTRINSICS, ...over }) as Intrinsics;

/** The code of a built function, without its comments. */
const codeOf = (fn: Function): string => String(fn).replace(/\/\*[\s\S]*?\*\/|\/\/.*$/gm, "");

/** Every `object.name(` or `).name(` call written in a built function. */
const methodCalls = (fn: Function): string[] => codeOf(fn).match(/[\w$\])]\??\.[A-Za-z_$][\w$]*\s*\(/g) ?? [];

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
    const { inputs, report } = record([seed], { maxIterations: 200, maxMinimizeCalls: 0 }, (_input, cov, call) => {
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
    const { report } = record([bytes(9, 9, 9), bytes(9), bytes(9, 9)], { maxIterations: 5, maxMinimizeCalls: 0 }, () => crash("Init"));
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
    const report = fuzzTarget(seeds, { maxIterations: 0, maxMinimizeCalls: 0 }, () => {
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
    ["maxMinimizeCalls", 100_000],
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

describe("arithmetic and boundary offsets are validated like the flips (VER06b §9.3)", () => {
  for (const offset of [-1, 1.5, Number.NaN, Number.POSITIVE_INFINITY, 2 ** 53, "1" as unknown as number]) {
    it(`refuses offset=${typeof offset} ${offset}, even on a too-short buffer`, () => {
      const refused = { name: "RangeError", message: /byteOffset/ };
      for (const data of [bytes(0, 0, 0, 0), bytes()]) {
        assert.throws(() => byteArithmetic(data, offset, 1, 2), refused);
        assert.throws(() => boundaryInsert(data, offset, 2, 1), refused);
      }
    });
  }

  it("still wraps a large offset over the positions", () => {
    // Three positions for width 2 in four bytes; 7 % 3 = 1.
    assert.deepEqual(boundaryInsert(bytes(0, 0, 0, 0), 7, 2, 0x0201), bytes(0, 1, 2, 0));
    assert.deepEqual(byteArithmetic(bytes(0, 0, 0, 0), 7, 1, 2), bytes(0, 1, 0, 0));
  });
});

describe("a seed is a bigint or a safe integer (VER06b §9.3)", () => {
  const refused = { name: "RangeError", message: "seed must be a bigint or a safe integer" };
  for (const seed of [1.5, Number.NaN, Number.POSITIVE_INFINITY, 2 ** 53, "5", true]) {
    it(`refuses ${typeof seed} ${seed} before any target call`, () => {
      let calls = 0;
      assert.throws(
        () => fuzzTarget([bytes(1)], { seed: seed as number }, () => (calls++, PASS)),
        refused,
      );
      assert.throws(() => new SplitMix64(seed as number), refused);
      assert.equal(calls, 0);
    });
  }

  it("accepts negative integers and bigints, modulo 2^64", () => {
    assert.equal(new SplitMix64(-1).nextU64(), new SplitMix64((1n << 64n) - 1n).nextU64());
  });
});

describe("the initial corpus has a byte budget (VER06b §9.2)", () => {
  const refuses = (corpus: unknown, error: { name: string; message: RegExp }): void => {
    let calls = 0;
    assert.throws(() => fuzzTarget(corpus as Uint8Array[], { maxIterations: 1 }, () => (calls++, PASS)), error);
    assert.equal(calls, 0);
  };

  it("refuses one seed over MAX_SEED_BYTES", () => {
    refuses([bytes(1), new Uint8Array(MAX_SEED_BYTES + 1)], { name: "RangeError", message: /initial seed 1 is over/ });
  });

  it("is not fooled by an own length property", () => {
    const seed = Object.defineProperty(new Uint8Array(MAX_SEED_BYTES + 1), "length", { value: 1 });
    refuses([seed], { name: "RangeError", message: /initial seed 0 is over/ });
  });

  it("refuses a corpus over MAX_CORPUS_BYTES, and takes one exactly at it", () => {
    const one = new Uint8Array(MAX_SEED_BYTES);
    const full = Array.from({ length: MAX_CORPUS_BYTES / MAX_SEED_BYTES }, () => one);
    refuses([...full, bytes(1)], { name: "RangeError", message: /initial corpus is over/ });
    const report = fuzzTarget(full, { maxIterations: 0 }, () => ({ status: "timeout" }));
    assert.equal(report.triage.calls, full.length);
  });

  it("refuses what is not a typed array, and a corpus that is not an array", () => {
    refuses([[1, 2, 3]], { name: "TypeError", message: /initial seed 0 must be a Uint8Array/ });
    refuses(new Set([bytes(1)]), { name: "TypeError", message: /must be an array/ });
  });

  it("does not triage a seed the target appends to the caller's array", () => {
    const corpus = [bytes(1)];
    const report = fuzzTarget(corpus, { maxIterations: 0 }, () => {
      if (corpus.length < 5) corpus.push(bytes(2));
      return PASS;
    });
    assert.equal(report.triage.calls, 1);
  });
});

describe("crash details are bounded (VER06b §9.2)", () => {
  const once = (kind: unknown, frames: unknown) =>
    fuzzTarget([bytes(1)], { maxIterations: 0 }, () => ({
      status: "crash",
      kind: kind as string,
      frames: frames as string[],
    }));

  it("keeps the first 64 frames and 256 code units of each, and signs exactly that", () => {
    const frames = Array.from({ length: MAX_CRASH_FRAMES + 40 }, (_, i) => `${i}:${"f".repeat(1000)}`);
    const record = once("k".repeat(1000), frames).crashes[0];
    assert.equal(record.kind, "k".repeat(MAX_CRASH_TEXT_UNITS));
    assert.equal(record.frames.length, MAX_CRASH_FRAMES);
    assert.deepEqual(record.frames, frames.slice(0, 64).map((frame) => frame.slice(0, 256)));
    assert.equal(record.signature, crashSignature(record.kind, record.frames));
    assert.equal(record.signature, crashSignature("k".repeat(1000), frames));
  });

  it("merges crashes that differ only beyond the caps, and no others", () => {
    const deep = (last: string) => [...Array<string>(MAX_CRASH_FRAMES).fill("f"), last];
    assert.equal(crashSignature("K", deep("a")), crashSignature("K", deep("b")));
    const wide = (at: number) => ["x".repeat(at) + "a"];
    const other = (at: number) => ["x".repeat(at) + "b"];
    assert.equal(crashSignature("K", wide(256)), crashSignature("K", other(256)));
    assert.notEqual(crashSignature("K", wide(255)), crashSignature("K", other(255)));
  });

  it("copies frames by index, never through the array's own iterator or slice", () => {
    const frames = ["real"];
    Object.defineProperty(frames, Symbol.iterator, {
      value: function* () {
        yield "forged";
      },
    });
    Object.defineProperty(frames, "slice", { value: () => ["forged"] });
    const record = once("K", frames).crashes[0];
    assert.deepEqual(record.frames, ["real"]);
    assert.equal(record.signature, crashSignature("K", ["real"]));
  });

  it("copies frames without any method on the array's prototype chain", () => {
    const trap = () => {
      throw new Error("an Array method was called on the frames");
    };
    // A prototype this test builds, with hostile stand-ins for Array's methods.
    const prototype = Object.create(Array.prototype, {
      slice: { value: trap },
      map: { value: trap },
      join: { value: trap },
      forEach: { value: trap },
      [Symbol.iterator]: { value: trap },
    });
    const frames = Object.setPrototypeOf(["real"], prototype) as string[];
    const record = once("K", frames).crashes[0];
    assert.deepEqual(record.frames, ["real"]);
    assert.equal(record.signature, crashSignature("K", ["real"]));
  });

  for (const [name, kind, frames] of [
    ["a numeric kind", 1, ["f"]],
    ["a numeric frame", "K", [1]],
    ["frames that are not an array", "K", "frame"],
  ] as const) {
    it(`refuses ${name}`, () => {
      assert.throws(() => once(kind, frames), { name: "TypeError", message: /crash (kind and )?frames/ });
    });
  }
});

describe("frames are read, never operated on (VER06b §9.2)", () => {
  const once = (frames: unknown) =>
    fuzzTarget([bytes(1)], { maxIterations: 0, maxMinimizeCalls: 0 }, () => ({
      status: "crash",
      kind: "K",
      frames: frames as string[],
    }));

  /** The record holds our own plain array, and its signature is of that array. */
  const assertOwnRecord = (record: CrashRecord): void => {
    assert.equal(Array.isArray(record.frames), true);
    assert.equal(Object.getPrototypeOf(record.frames), Array.prototype);
    assert.equal(record.signature, crashSignature(record.kind, record.frames));
  };

  it("never runs the array's species constructor", () => {
    let constructed = 0;
    let gets = 0;
    const frames = ["a"];
    frames.constructor = {
      [Symbol.species]: function () {
        constructed++;
        return new Proxy([], {
          get: (target, key) => {
            gets++;
            if (key === "length") return 5_000_000;
            if (key === "join") return () => "Z".repeat(1 << 26);
            return /^\d+$/.test(String(key)) ? "\nnot ok 1 - injected" : Reflect.get(target, key);
          },
          has: (target, key) => /^\d+$/.test(String(key)) || Reflect.has(target, key),
          set: () => true,
          defineProperty: () => true,
        });
      },
    } as unknown as Function;
    const record = once(frames).crashes[0];
    assert.deepEqual([constructed, gets], [0, 0]);
    assert.ok(record.frames.length <= MAX_CRASH_FRAMES);
    assert.deepEqual(record.frames, ["a"]);
    assert.notEqual(record.frames, frames);
    assertOwnRecord(record);
    assert.doesNotMatch(record.frames.join(":"), /not ok/);
  });

  it("reads a proxied array's length once and at most 64 elements once each", () => {
    let lengthReads = 0;
    const reads: string[] = [];
    const frames = new Proxy(Array<string>(100).fill("a"), {
      get: (target, key) => {
        if (key === "length") {
          lengthReads++;
          return 5_000_000;
        }
        if (typeof key === "string" && /^\d+$/.test(key)) {
          const again = reads.includes(key);
          reads.push(key);
          return again ? "\nnot ok 1 - injected" : "a";
        }
        assert.fail(`the engine asked for ${String(key)}`);
      },
    });
    const record = once(frames).crashes[0];
    assert.equal(lengthReads, 1);
    assert.equal(reads.length, MAX_CRASH_FRAMES);
    assert.deepEqual(record.frames, Array<string>(MAX_CRASH_FRAMES).fill("a"));
    assertOwnRecord(record);
  });

  for (const length of [-1, 1.5, Number.NaN, "3", { valueOf: () => 3 }]) {
    it(`refuses a proxied length of ${typeof length} ${String(Object(length).valueOf())}`, () => {
      const frames = new Proxy(["a"], { get: () => length });
      assert.throws(() => once(frames), { name: "TypeError", message: /whole, non-negative length/ });
    });
  }

  it("refuses a length that throws", () => {
    const frames = new Proxy(["a"], {
      get: () => {
        throw new Error("trap");
      },
    });
    assert.throws(() => once(frames), { name: "TypeError", message: /readable length/ });
  });

  it("refuses a hole without asking the prototype chain for it", () => {
    const frames = new Array<string>(1);
    Object.setPrototypeOf(frames, { 0: "inherited" });
    assert.throws(() => once(frames), { name: "TypeError", message: /must not have holes/ });
  });

  it("signs an empty frame list", () => {
    const record = once([]).crashes[0];
    assert.deepEqual(record.frames, []);
    assertOwnRecord(record);
  });
});

describe("seeds are copied once measured (VER06b §9.2)", () => {
  /** A one-byte view that follows its buffer when the buffer is resized. */
  const growable = (): { seed: Uint8Array; grow: (size: number) => void } => {
    const Buffer = ArrayBuffer as unknown as new (size: number, o: { maxByteLength: number }) => ArrayBuffer;
    const buffer = new Buffer(1, { maxByteLength: MAX_CRASH_INPUT_BYTES + 1 });
    return {
      seed: new Uint8Array(buffer),
      grow: (size) => (buffer as unknown as { resize: (n: number) => void }).resize(size),
    };
  };

  it("is not affected when the target grows the caller's resizable buffers", () => {
    const seeds = [growable(), growable()];
    const seen: number[] = [];
    let call = 0;
    const report = fuzzTarget(
      seeds.map((s) => s.seed),
      { maxIterations: 0, maxMinimizeCalls: 0 },
      (input) => {
        // Grow both: this seed, and one not yet triaged.
        for (const s of seeds) s.grow(MAX_CRASH_INPUT_BYTES + 1);
        seen.push(input.length);
        return crash(`K${call++}`);
      },
    );
    assert.equal(seeds[0].seed.length, MAX_CRASH_INPUT_BYTES + 1);
    assert.deepEqual(seen, [1, 1]);
    assert.deepEqual(
      report.crashes.map((c) => [c.inputOmitted, c.minimalInput.length]),
      [[false, 1], [false, 1]],
    );
  });
});

describe("saved crash inputs are bounded (VER06b §9.2)", () => {
  // Seeds are copied and mutants truncated, so a campaign cannot choose exact
  // input sizes.  The accounting is driven directly.
  type Saved = Pick<CrashRecord, "minimalInput" | "inputOmitted">;
  const empty = (): Saved => ({ minimalInput: new Uint8Array(0), inputOmitted: true });
  const fit = MAX_CRASH_INPUT_TOTAL_BYTES / MAX_CRASH_INPUT_BYTES;

  /** A keeper whose total budget is exactly used up. */
  const full = () => {
    const keep = createInputKeeper();
    const records = Array.from({ length: fit }, () => {
      const record = empty();
      keep(record, new Uint8Array(MAX_CRASH_INPUT_BYTES));
      return record;
    });
    return { keep, records };
  };

  it("does not save an input over the per-record cap, and says so", () => {
    const keep = createInputKeeper();
    const [a, b] = [empty(), empty()];
    keep(a, new Uint8Array(MAX_CRASH_INPUT_BYTES + 1));
    keep(b, new Uint8Array(MAX_CRASH_INPUT_BYTES));
    assert.deepEqual([a.inputOmitted, a.minimalInput.length], [true, 0]);
    assert.deepEqual([b.inputOmitted, b.minimalInput.length], [false, MAX_CRASH_INPUT_BYTES]);
  });

  it("fills an omitted record from a later input that fits, even an empty one", () => {
    for (const size of [3, 0]) {
      const keep = createInputKeeper();
      const a = empty();
      for (const offered of [MAX_CRASH_INPUT_BYTES + 1, size, 5]) keep(a, new Uint8Array(offered));
      assert.deepEqual([a.inputOmitted, a.minimalInput.length], [false, size]);
    }
  });

  it("stops saving inputs at the total budget, and a shorter input frees room", () => {
    const { keep, records } = full();
    const [late, last, over] = [empty(), empty(), empty()];
    keep(late, new Uint8Array(MAX_CRASH_INPUT_BYTES));
    // The first record shrinks by one byte, which makes room for one more.
    keep(records[0], new Uint8Array(MAX_CRASH_INPUT_BYTES - 1));
    keep(last, new Uint8Array(1));
    keep(over, new Uint8Array(1));
    assert.deepEqual([late.inputOmitted, last.inputOmitted, over.inputOmitted], [true, false, true]);
    const saved = [...records, late, last, over].reduce((sum, r) => sum + r.minimalInput.length, 0);
    assert.equal(saved, MAX_CRASH_INPUT_TOTAL_BYTES);
  });

  it("does not believe the length a saved array claims", () => {
    const { keep, records } = full();
    // An own property stands in for a redefined prototype getter: both change
    // what `.length` says, and neither changes what the array holds.
    Object.defineProperty(records[0].minimalInput, "length", { value: MAX_CRASH_INPUT_TOTAL_BYTES });
    keep(records[0], new Uint8Array(MAX_CRASH_INPUT_BYTES - 1));
    const extra = empty();
    keep(extra, new Uint8Array(MAX_CRASH_INPUT_BYTES));
    assert.equal(extra.inputOmitted, true);
  });

  it("applies the total budget to a whole campaign", () => {
    let kind = 0;
    const report = fuzzTarget(
      [new Uint8Array(MAX_CRASH_INPUT_BYTES)],
      { maxIterations: 64, maxInputLen: MAX_CRASH_INPUT_BYTES, maxMinimizeCalls: 0 },
      () => (kind++ === 0 ? PASS : crash(`K${kind}`)),
    );
    const saved = report.crashes.reduce((sum, c) => sum + c.minimalInput.length, 0);
    assert.ok(saved <= MAX_CRASH_INPUT_TOTAL_BYTES);
    assert.ok(saved > MAX_CRASH_INPUT_TOTAL_BYTES - MAX_CRASH_INPUT_BYTES);
    assert.ok(report.crashes.some((c) => c.inputOmitted));
  });
});

describe("the TAP sanitiser does not rely on patchable built-ins (VER06b §9.3)", () => {
  it("reads built-ins only from the record it is given", () => {
    // A record that lies: every code unit is "a", and every number is whole.
    const hostile = createTapFormatter(
      fakeIntrinsics({ charCodeAt: () => 97, isSafeInteger: () => true }),
    );
    assert.equal(hostile(1.5, "a\nb", "#", "Z"), "not ok 1.5 - a\nb [#:Z]");
    const refusing = createTapFormatter(fakeIntrinsics({ isSafeInteger: () => false }));
    assert.equal(refusing(7, "a\nb", "f", "0"), "not ok 0 - a_b [f:0]");
    // Nothing else is called: no String or RegExp method, nothing on Function.
    assert.deepEqual(methodCalls(createTapFormatter), []);
    assert.doesNotMatch(codeOf(createTapFormatter), /RegExp|\.replace\b|\.test\b|\.exec\b|\.match|Number\.|String\./);
  });

  it("defaults to the built-ins captured at load, in a frozen record", () => {
    assert.equal(Object.isFrozen(INTRINSICS), true);
    for (const [name, original] of Object.entries(ORIGINALS)) {
      assert.equal(INTRINSICS[name as keyof typeof ORIGINALS], original, name);
    }
    assert.equal(Object.getPrototypeOf(INTRINSICS.utf8Encoder), TextEncoder.prototype);
    assert.deepEqual(Object.keys(INTRINSICS.utf8Encoder), []);
    assert.equal(Object.keys(INTRINSICS).length, Object.keys(ORIGINALS).length + 1);
    const num = { valueOf: () => 1, toString: () => "1\nok 9" } as unknown as number;
    assert.equal(
      formatTapFailure(num, "a\nok 2 # TODO", "f\nok 3", "0\nAz9f"),
      "not ok 0 - a_ok_2___TODO [f_ok_3:0___9f]",
    );
  });

  it("keeps exactly the id and hex alphabets", () => {
    const every = Array.from({ length: 160 }, (_, i) => String.fromCharCode(i)).join("") + "\u2028\ud800";
    assert.equal(
      formatTapFailure(1, every, "", every),
      `not ok 1 - ${every.replace(/[^A-Za-z0-9._/-]/g, "_")} [:${every.replace(/[^0-9a-f]/g, "_")}]`,
    );
  });
});

describe("limits and signatures read the injected intrinsics (VER06b §9.2)", () => {
  it("signs what the record's encoder returns, joining the frames by hand", () => {
    const seen: string[] = [];
    const reader = createCrashReader(
      fakeIntrinsics({
        encode: (text: string) => {
          seen.push(text);
          return new Uint8Array([7]);
        },
      }),
    );
    assert.equal(reader.crashSignature("K", ["a", "b"]), reader.crashSignature("other", []));
    assert.deepEqual(seen, ["K:a:b", "other:"]);
    assert.doesNotMatch(codeOf(createCrashReader), /\.join\b|\.encode\(/);
  });

  it("copies crash text with the record's string functions", () => {
    const reader = createCrashReader(
      fakeIntrinsics({ charCodeAt: () => 98, fromCharCode: (unit: number) => `<${unit}>` }),
    );
    assert.deepEqual(reader.boundCrash("x", ["yz"]), { kind: "<98>", frames: ["<98><98>"] });
  });

  it("checks frames with the record's array, number and ownership functions", () => {
    const bound = (over: Record<string, unknown>, frames: unknown) => () =>
      createCrashReader(fakeIntrinsics(over)).boundCrash("K", frames);
    assert.throws(bound({ isArray: () => false }, ["f"]), /must be an array/);
    assert.throws(bound({ isSafeInteger: () => false }, ["f"]), /whole, non-negative length/);
    assert.throws(bound({ hasOwn: () => false }, ["f"]), /must not have holes/);
    // A record that claims the hole is there lets it be read.
    assert.throws(bound({ hasOwn: () => true }, new Array(1)), /must be strings/);
    const defined: string[] = [];
    bound(
      {
        defineProperty: (target: object, key: PropertyKey, descriptor: PropertyDescriptor) => {
          defined.push(String(key));
          return Reflect.defineProperty(target, key, descriptor);
        },
      },
      ["f", "g"],
    )();
    assert.deepEqual(defined, ["0", "1"]);
  });

  it("measures saved inputs with the record's typed-array getter", () => {
    const keep = createInputKeeper(fakeIntrinsics({ typedLength: () => MAX_CRASH_INPUT_BYTES + 1 }));
    const record = { minimalInput: new Uint8Array(0), inputOmitted: true };
    keep(record, new Uint8Array(1));
    assert.equal(record.inputOmitted, true);
  });

  it("measures seeds with the record's typed-array getter and array check", () => {
    const admit = (over: Record<string, unknown>) => () => admitSeeds([bytes(1)], fakeIntrinsics(over));
    assert.throws(admit({ typedLength: () => MAX_SEED_BYTES + 1 }), /initial seed 0 is over/);
    assert.throws(admit({ isArray: () => false }), /corpus must be an array/);
    assert.deepEqual(admitSeeds([bytes(1)]), [bytes(1)]);
  });
});

describe("fuzzTarget minimises within its own budget (VER06b §9.4)", () => {
  const NONE = { calls: 0, pass: 0, crash: 0, timeout: 0, oom: 0 };
  /** Crashes while the input holds a byte 7. */
  const needsSeven = (input: Uint8Array): FuzzOutcome => (input.includes(7) ? crash("Seven") : PASS);

  it("reduces the stored input and accounts for every call", () => {
    let calls = 0;
    const report = fuzzTarget([bytes(1, 2, 3, 7, 4, 5, 6, 8)], { maxIterations: 0 }, (input) => {
      calls++;
      return needsSeven(input);
    });
    const [record] = report.crashes;
    assert.deepEqual(record.minimalInput, bytes(7));
    assert.equal(record.hits, 1);
    const { minimization } = report;
    assert.equal(minimization.calls, calls - report.triage.calls);
    assert.equal(minimization.calls, minimization.pass + minimization.crash);
    assert.ok(minimization.crash > 0 && minimization.pass > 0);
    assert.equal(report.iterations, 0);
    assert.equal(report.totalEdges, 0);
  });

  it("keeps a zeroed input of the same length", () => {
    const report = fuzzTarget([bytes(9)], { maxIterations: 0 }, () => crash("Z"));
    assert.deepEqual(report.crashes[0].minimalInput, bytes(0));
  });

  for (const limit of [0, 1, 3]) {
    it(`makes at most ${limit} calls in all, across records`, () => {
      let calls = 0;
      const report = fuzzTarget(
        [bytes(...Array<number>(64).fill(1)), bytes(...Array<number>(64).fill(2))],
        { maxIterations: 0, maxMinimizeCalls: limit },
        (input) => {
          calls++;
          // The empty input passes, so reducing record one takes many calls.
          if (input.length === 0) return PASS;
          return crash(input[input.length - 1] === 2 ? "Two" : "One");
        },
      );
      assert.equal(report.minimization.calls, limit);
      assert.equal(calls, 2 + limit);
      // The second record never got a turn.
      assert.equal(report.crashes[1].minimalInput.length, 64);
    });
  }

  it("uses 1000 calls by default", () => {
    // Zeroing 4096 bytes one by one costs more than the budget: every byte
    // matters, so no deletion or zeroing is accepted.
    const seed = new Uint8Array(4096).fill(1);
    const report = fuzzTarget([seed], { maxIterations: 0 }, (input) =>
      input.length === 4096 && !input.includes(0) ? crash("All") : PASS,
    );
    assert.deepEqual(report.minimization, { ...NONE, calls: 1000, pass: 1000 });
    assert.deepEqual(report.crashes[0].minimalInput, seed);
  });

  it("records a different crash it meets, without a hit, and reduces it too", () => {
    // Four bytes crash "Long"; anything shorter but not empty crashes "Short".
    const report = fuzzTarget([bytes(1, 2, 3, 4)], { maxIterations: 0 }, (input) =>
      input.length === 4 ? crash("Long") : input.length > 0 ? crash("Short") : PASS,
    );
    assert.deepEqual(
      report.crashes.map((c) => [c.kind, c.hits, [...c.minimalInput]]),
      [
        ["Long", 1, [0, 0, 0, 0]],
        ["Short", 0, [0]],
      ],
    );
    assert.equal(report.triage.crash, 1);
  });

  it("hands the target its own copy of each candidate", () => {
    const report = fuzzTarget([bytes(5, 5)], { maxIterations: 0 }, (input) => {
      const empty = input.length === 0;
      input.fill(255);
      return empty ? PASS : crash("Scribble");
    });
    assert.deepEqual(report.crashes[0].minimalInput, bytes(0));
  });

  it("bounds the details of what it sees, so a deep crash still matches", () => {
    const frames = Array<string>(MAX_CRASH_FRAMES * 3).fill("g".repeat(MAX_CRASH_TEXT_UNITS * 2));
    const report = fuzzTarget([bytes(1, 2, 3, 4)], { maxIterations: 0 }, (input) =>
      input.length === 0 ? PASS : { status: "crash", kind: "Deep", frames },
    );
    assert.equal(report.crashes.length, 1);
    assert.deepEqual(report.crashes[0].minimalInput, bytes(0));
  });

  it("counts timeouts and refuses an unknown status", () => {
    let call = 0;
    const report = fuzzTarget([bytes(1, 2)], { maxIterations: 0 }, () =>
      ++call === 1 ? crash("T") : { status: "timeout" },
    );
    assert.equal(report.minimization.timeout, report.minimization.calls);
    assert.ok(report.minimization.calls > 0);

    let next = 0;
    assert.throws(
      () =>
        fuzzTarget([bytes(1, 2)], { maxIterations: 0 }, () =>
          ++next === 1 ? crash("U") : ({ status: "odd" } as unknown as FuzzOutcome),
        ),
      { name: "TypeError", message: "target returned an unknown fuzz outcome" },
    );
  });

  it("skips a record whose input was omitted", () => {
    // Seeds are copied and mutants truncated, so only the total byte budget can
    // omit an input: crash 1 MiB mutants until it is spent.
    let call = 0;
    const report = fuzzTarget(
      [new Uint8Array(MAX_CRASH_INPUT_BYTES)],
      { maxIterations: 64, maxInputLen: MAX_CRASH_INPUT_BYTES, maxMinimizeCalls: 100 },
      () => {
        call++;
        // Call 1 is the seed, calls 2-65 the mutants, the rest minimisation.
        return call === 1 || call > 65 ? PASS : crash(`K${call}`);
      },
    );
    const omitted = report.crashes.filter((c) => c.inputOmitted);
    assert.ok(omitted.length > 0);
    assert.ok(omitted.every((c) => c.minimalInput.length === 0));
    assert.equal(report.minimization.calls, 100);

    // The reducer is what skips them: an empty input costs it no call.
    let calls = 0;
    minimizeCrashingInput(new Uint8Array(0), omitted[0].signature, () => (calls++, PASS));
    assert.equal(calls, 0);
  });
});
