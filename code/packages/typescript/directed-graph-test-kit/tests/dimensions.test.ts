/**
 * dimensions.test.ts -- each shattering, one at a time
 * ====================================================
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import {
  CycleError,
  DirectedGraphError,
  NodeNotFoundError,
  type GraphErrorName,
} from "@coding-adventures/directed-graph";
import { INSPECT, shatteringDimensions } from "../src/dimensions.js";
import type { MeterMode, Schedule } from "../src/seeds.js";

const schedule = (meter: MeterMode, seed = 1n): Schedule => ({ index: 0, kind: "mandatory", seed, meter });

/** The calls a shattered meter makes for each report in `units`. */
function reports(mode: MeterMode, units: number[], seed = 1n): number[][] {
  const dims = shatteringDimensions(schedule(mode, seed));
  return units.map((u) => {
    const calls: number[] = [];
    dims.meter((n) => { calls.push(n); })(u);
    return calls;
  });
}

describe("error shattering", () => {
  const dims = shatteringDimensions(schedule("as-reported"));

  it("keeps code, codeName and class, and replaces the text", () => {
    const original = new NodeNotFoundError();
    const shattered = dims.error(original) as NodeNotFoundError;
    expect(shattered).not.toBe(original);
    expect(Object.getPrototypeOf(shattered)).toBe(NodeNotFoundError.prototype);
    expect(shattered).toBeInstanceOf(DirectedGraphError);
    expect(shattered.code).toBe("DG-008");
    expect(shattered.codeName).toBe("NODE_NOT_FOUND");
    expect(shattered.name).toBe("NodeNotFoundError");
    expect(shattered.message).not.toBe(original.message);
    expect(shattered.stack).not.toBe(original.stack);
  });

  it("adds exactly one extra string key and one extra symbol key", () => {
    const shattered = dims.error(new CycleError()) as object;
    const extra = Object.keys(shattered).filter((k) => !["code", "codeName", "name"].includes(k));
    expect(extra.length).toBe(1);
    expect(extra[0].startsWith("shattered_")).toBe(true);
    const symbols = Object.getOwnPropertySymbols(shattered).filter((s) => s.description?.startsWith("shattered:"));
    expect(symbols.length).toBe(1);
  });

  it("answers every display hook with text", () => {
    const shattered = dims.error(new CycleError()) as Record<PropertyKey, () => unknown>;
    for (const key of ["toString", "toJSON", Symbol.toPrimitive, INSPECT]) {
      expect(typeof shattered[key]()).toBe("string");
    }
    expect(typeof String(shattered)).toBe("string");
  });

  it("passes anything that is not a contract error through untouched", () => {
    const other = new TypeError("not ours");
    expect(dims.error(other)).toBe(other);
    expect(dims.error("text")).toBe("text");
  });

  it("never changes a promise: an error whose fresh copy would differ goes out unchanged", () => {
    // A subclass whose code depends on how often it was built: a fresh copy
    // would carry a different code, so the kit must not make one.
    const names: GraphErrorName[] = ["CYCLE", "SELF_LOOP"];
    let built = 0;
    class Shifty extends DirectedGraphError {
      constructor() {
        super(names[built++ % 2]);
      }
    }
    const shifty = new Shifty();
    expect(dims.error(shifty)).toBe(shifty);
  });
});

describe("meter shattering", () => {
  it("as-reported passes each report on once", () => {
    expect(reports("as-reported", [5, 0])).toEqual([[5], [0]]);
  });

  it("split divides whole reports into two whole pieces with the same sum", () => {
    for (const calls of reports("split", [2, 5, 100])) {
      expect(calls.length).toBe(2);
      expect(calls.every((n) => Number.isSafeInteger(n) && n >= 1)).toBe(true);
    }
    expect(reports("split", [5]).map((c) => c[0] + c[1])).toEqual([5]);
  });

  it("split adds an empty report after one it cannot divide", () => {
    expect(reports("split", [1, 0, 2.5])).toEqual([[1, 0], [0, 0], [2.5, 0]]);
  });

  it("inflated adds one to three units", () => {
    for (const [n] of reports("inflated", [4, 4, 4, 4, 4, 4])) {
      expect(n >= 5 && n <= 7).toBe(true);
    }
  });

  it("extra-calls adds a report nobody made", () => {
    for (const calls of reports("extra-calls", [4, 4, 4])) {
      expect(calls[0]).toBe(4);
      expect(calls.length).toBe(2);
    }
  });

  it("mixed chooses among the four per report", () => {
    const shapes = new Set(reports("mixed", Array.from({ length: 64 }, () => 6)).map((c) => JSON.stringify(c)));
    expect(shapes.size).toBeGreaterThan(3);
  });
});
