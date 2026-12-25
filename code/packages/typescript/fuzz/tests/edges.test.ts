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

  it("copies frames with the slice captured at load", () => {
    const original = Array.prototype.slice;
    let record;
    Array.prototype.slice = () => ["forged"] as never;
    try {
      record = once("K", ["real"]).crashes[0];
    } finally {
      Array.prototype.slice = original;
    }
    assert.deepEqual(record.frames, ["real"]);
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

describe("saved crash inputs are bounded (VER06b §9.2)", () => {
  /** A one-byte seed that the target can grow while it holds it. */
  const growable = (): { seed: Uint8Array; grow: (size: number) => void } => {
    const Buffer = ArrayBuffer as unknown as new (size: number, o: { maxByteLength: number }) => ArrayBuffer;
    const buffer = new Buffer(1, { maxByteLength: MAX_CRASH_INPUT_BYTES + 1 });
    return {
      seed: new Uint8Array(buffer),
      grow: (size) => (buffer as unknown as { resize: (n: number) => void }).resize(size),
    };
  };

  /** Triage one growable seed per plan entry: its size, and its crash kind. */
  function campaign(plan: [number, string][]) {
    const seeds = plan.map(() => growable());
    let call = 0;
    return fuzzTarget(
      seeds.map((s) => s.seed),
      { maxIterations: 0, maxMinimizeCalls: 0 },
      () => {
        const [size, kind] = plan[call];
        seeds[call++].grow(size);
        return crash(kind);
      },
    );
  }

  it("does not save an input over the per-record cap, and says so", () => {
    const report = campaign([[MAX_CRASH_INPUT_BYTES + 1, "A"], [MAX_CRASH_INPUT_BYTES, "B"]]);
    const [a, b] = report.crashes;
    assert.deepEqual([a.inputOmitted, a.minimalInput.length, a.hits], [true, 0, 1]);
    assert.deepEqual([b.inputOmitted, b.minimalInput.length], [false, MAX_CRASH_INPUT_BYTES]);
  });

  it("fills an omitted record from a later input that fits, even an empty one", () => {
    for (const size of [3, 0]) {
      const report = campaign([[MAX_CRASH_INPUT_BYTES + 1, "A"], [size, "A"], [5, "A"]]);
      const [a] = report.crashes;
      assert.deepEqual([a.inputOmitted, a.minimalInput.length, a.hits], [false, size, 3]);
    }
  });

  it("stops saving inputs at the total budget, and a shorter input frees room", () => {
    const fit = MAX_CRASH_INPUT_TOTAL_BYTES / MAX_CRASH_INPUT_BYTES;
    const plan: [number, string][] = Array.from({ length: fit + 1 }, (_, i) => [MAX_CRASH_INPUT_BYTES, `K${i}`]);
    // K0 shrinks by one byte, which makes room for one more one-byte input.
    plan.push([MAX_CRASH_INPUT_BYTES - 1, "K0"], [1, "last"], [1, "over"]);
    const report = campaign(plan);
    const omitted = report.crashes.filter((c) => c.inputOmitted).map((c) => c.kind);
    assert.deepEqual(omitted, [`K${fit}`, "over"]);
    const saved = report.crashes.reduce((sum, c) => sum + c.minimalInput.length, 0);
    assert.equal(saved, MAX_CRASH_INPUT_TOTAL_BYTES);
    assert.equal(report.triage.crash, fit + 4);
  });
});

describe("the TAP sanitiser does not rely on patchable built-ins (VER06b §9.3)", () => {
  it("gives the same line with them all replaced", () => {
    const saved = {
      replace: String.prototype.replace,
      charCodeAt: String.prototype.charCodeAt,
      symbolReplace: RegExp.prototype[Symbol.replace],
      exec: RegExp.prototype.exec,
      test: RegExp.prototype.test,
      call: Function.prototype.call,
      isSafeInteger: Number.isSafeInteger,
    };
    const forged = () => "x\nok 9";
    let line = "";
    try {
      String.prototype.replace = forged as typeof String.prototype.replace;
      String.prototype.charCodeAt = () => 97;
      RegExp.prototype[Symbol.replace] = forged;
      RegExp.prototype.exec = () => null;
      RegExp.prototype.test = () => true;
      Function.prototype.call = forged as typeof Function.prototype.call;
      Number.isSafeInteger = () => true;
      line = formatTapFailure("1\nok 9" as unknown as number, "a\nok 2 # TODO", "f\nok 3", "0\nAz9f");
    } finally {
      String.prototype.replace = saved.replace;
      String.prototype.charCodeAt = saved.charCodeAt;
      RegExp.prototype[Symbol.replace] = saved.symbolReplace;
      RegExp.prototype.exec = saved.exec;
      RegExp.prototype.test = saved.test;
      Function.prototype.call = saved.call;
      Number.isSafeInteger = saved.isSafeInteger;
    }
    assert.equal(line, "not ok 0 - a_ok_2___TODO [f_ok_3:0___9f]");
  });

  it("keeps exactly the id and hex alphabets", () => {
    const every = Array.from({ length: 160 }, (_, i) => String.fromCharCode(i)).join("") + "\u2028\ud800";
    assert.equal(
      formatTapFailure(1, every, "", every),
      `not ok 1 - ${every.replace(/[^A-Za-z0-9._/-]/g, "_")} [:${every.replace(/[^0-9a-f]/g, "_")}]`,
    );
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
    const Buffer = ArrayBuffer as unknown as new (size: number, o: { maxByteLength: number }) => ArrayBuffer;
    const buffer = new Buffer(1, { maxByteLength: MAX_CRASH_INPUT_BYTES + 1 });
    const report = fuzzTarget([new Uint8Array(buffer)], { maxIterations: 0 }, () => {
      (buffer as unknown as { resize: (n: number) => void }).resize(MAX_CRASH_INPUT_BYTES + 1);
      return crash("Big");
    });
    assert.equal(report.crashes[0].inputOmitted, true);
    assert.deepEqual(report.minimization, NONE);
  });

  it("frees total input budget when it shortens a record", () => {
    // 32 records of 1 MiB fill the budget.  Reducing the first must make room
    // for the input the minimiser finds under a new signature.
    const Buffer = ArrayBuffer as unknown as new (size: number, o: { maxByteLength: number }) => ArrayBuffer;
    const fit = MAX_CRASH_INPUT_TOTAL_BYTES / MAX_CRASH_INPUT_BYTES;
    const buffers = Array.from({ length: fit + 1 }, () => new Buffer(1, { maxByteLength: MAX_CRASH_INPUT_BYTES }));
    let call = 0;
    const report = fuzzTarget(
      buffers.map((b) => new Uint8Array(b)),
      { maxIterations: 0, maxMinimizeCalls: 2 },
      (input) => {
        const n = call++;
        if (n > fit) return crash("K0");
        (buffers[n] as unknown as { resize: (n: number) => void }).resize(MAX_CRASH_INPUT_BYTES);
        return crash(`K${n}`);
      },
    );
    assert.equal(report.crashes[fit].inputOmitted, true);
    assert.ok(report.crashes[0].minimalInput.length < MAX_CRASH_INPUT_BYTES);
  });
});
