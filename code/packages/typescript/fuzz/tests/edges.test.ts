/**
 * Campaign and mutator edge cases.
 *
 * The conformance corpus pins single mutations.  These tests pin the campaign:
 * what is admitted, how crashes are deduplicated, and what the minimiser keeps.
 */
import { describe, it } from "node:test";
import * as assert from "node:assert/strict";

import {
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
