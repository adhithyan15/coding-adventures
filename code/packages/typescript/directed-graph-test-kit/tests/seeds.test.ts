/**
 * seeds.test.ts -- schedules come from the test name and the suite seed
 * =====================================================================
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { normaliseSeed, schedulesFor, seedText, type Ver37SeedArtifact } from "../src/seeds.js";

describe("normaliseSeed", () => {
  it("takes whole numbers as they are", () => {
    expect(normaliseSeed(12n)).toBe(12n);
    expect(normaliseSeed(12)).toBe(12n);
    expect(normaliseSeed(2n ** 70n + 3n)).toBe(3n);
  });

  it("digests text and the VER37 seed artifact", () => {
    expect(normaliseSeed("a")).toBe(normaliseSeed("a"));
    expect(normaliseSeed("a")).not.toBe(normaliseSeed("b"));
    const artifact: Ver37SeedArtifact = { schema: "ver37.seed/1", inputs: "ab12", date: null };
    const daily: Ver37SeedArtifact = { ...artifact, date: "2026-12-26" };
    expect(normaliseSeed(artifact)).toBe(normaliseSeed(artifact));
    expect(normaliseSeed(daily)).not.toBe(normaliseSeed(artifact));
  });

  it("refuses what is no seed", () => {
    expect(() => normaliseSeed(-1n)).toThrow(RangeError);
    expect(() => normaliseSeed(-1)).toThrow(RangeError);
    expect(() => normaliseSeed(1.5)).toThrow(RangeError);
    expect(() => normaliseSeed(null as never)).toThrow(TypeError);
    expect(() => normaliseSeed({ schema: "other", inputs: "x", date: null } as never)).toThrow(TypeError);
    expect(() => normaliseSeed({ schema: "ver37.seed/1", inputs: 1, date: null } as never)).toThrow(TypeError);
    expect(() => normaliseSeed({ schema: "ver37.seed/1", inputs: "x", date: 3 } as never)).toThrow(TypeError);
  });
});

describe("schedulesFor", () => {
  it("gives eight mandatory schedules, then the random ones, in order", () => {
    const schedules = schedulesFor("t", 1n, 3);
    expect(schedules.map((s) => s.index)).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    expect(schedules.map((s) => s.kind)).toEqual([
      ...Array(8).fill("mandatory"), "random", "random", "random",
    ]);
    expect(schedules.map((s) => s.meter)).toEqual([
      "as-reported", "split", "inflated", "extra-calls",
      "as-reported", "split", "inflated", "extra-calls",
      "mixed", "mixed", "mixed",
    ]);
    expect(new Set(schedules.map((s) => s.seed)).size).toBe(11);
  });

  it("derives the mandatory seeds from the test name alone", () => {
    const mandatory = (name: string, seed: bigint) => schedulesFor(name, seed, 3).slice(0, 8).map((s) => s.seed);
    expect(mandatory("t", 1n)).toEqual(mandatory("t", 2n));
    expect(mandatory("t", 1n)).not.toEqual(mandatory("u", 1n));
  });

  it("derives the random seeds from the suite seed and the name", () => {
    const random = (name: string, seed: bigint) => schedulesFor(name, seed, 3).slice(8).map((s) => s.seed);
    expect(random("t", 1n)).not.toEqual(random("t", 2n));
    expect(random("t", 1n)).not.toEqual(random("u", 1n));
    expect(random("t", 1n)).toEqual(random("t", 1n));
  });

  it("prints a seed as sixteen hex digits", () => {
    expect(seedText(255n)).toBe("0x00000000000000ff");
  });
});
