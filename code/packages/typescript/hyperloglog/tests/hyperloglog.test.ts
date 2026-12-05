import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { HyperLogLog, HyperLogLogError } from "../src/index.js";

describe("HyperLogLog", () => {
  it("starts empty", () => {
    const hll = new HyperLogLog();
    expect(hll.count()).toBe(0);
    expect(hll.len()).toBe(0);
  });

  it("ignores duplicates and grows for unique values", () => {
    const hll = new HyperLogLog();
    for (let i = 0; i < 1_000; i += 1) {
      hll.add("same");
    }
    expect(hll.count()).toBeLessThan(10);

    const spread = new HyperLogLog();
    for (let i = 0; i < 1_000; i += 1) {
      spread.add(`item-${i}`);
    }
    expect(spread.count()).toBeGreaterThan(800);
    expect(spread.count()).toBeLessThan(1_200);
  });

  it("merges sketches with the same precision", () => {
    const left = new HyperLogLog(10);
    const right = new HyperLogLog(10);
    for (let i = 0; i < 200; i += 1) {
      left.add(`left-${i}`);
      right.add(`right-${i}`);
    }

    const merged = left.merge(right);
    expect(merged.count()).toBeGreaterThanOrEqual(left.count());
    expect(merged.count()).toBeGreaterThanOrEqual(right.count());
  });

  it("rejects precision mismatches", () => {
    const left = new HyperLogLog(10);
    const right = new HyperLogLog(14);
    expect(left.tryMerge(right)).toBeNull();
    expect(() => left.merge(right)).toThrow("precision mismatch");
  });

  it("exposes helper math", () => {
    expect(HyperLogLog.memoryBytes(14)).toBe(12_288);
    expect(HyperLogLog.optimalPrecision(0.01)).toBe(14);
    expect(HyperLogLog.errorRateForPrecision(14)).toBeGreaterThan(0.008);
    expect(new HyperLogLog(14).errorRate()).toBe(HyperLogLog.errorRateForPrecision(14));
  });

  it("validates precision bounds and supports static factories", () => {
    expect(() => HyperLogLog.withPrecision(3)).toThrow("precision must be between 4 and 16");
    expect(() => HyperLogLog.withPrecision(17)).toThrow("precision must be between 4 and 16");
    expect(HyperLogLog.tryWithPrecision(3)).toBeNull();
    expect(HyperLogLog.tryWithPrecision(17)).toBeNull();
    try {
      HyperLogLog.withPrecision(2);
    } catch (err) {
      expect(err instanceof HyperLogLogError).toBe(true);
    }
    const hll = HyperLogLog.tryWithPrecision(4);
    expect(hll?.numRegisters()).toBe(16);
    expect(hll?.precision()).toBe(4);
  });

  it("clones, compares equality, formats toString, and hashes varied value types", () => {
    const a = new HyperLogLog(6);
    a.add(42)
      .add(123n)
      .add(true)
      .add(null)
      .add(undefined)
      .add({ k: "v" })
      .add(new Uint8Array([1, 2, 3]));
    const b = a.clone();
    expect(a.equals(b)).toBe(true);
    expect(a.equals(new HyperLogLog(5))).toBe(false);
    b.add("extra-item-not-in-a");
    expect(a.equals(b)).toBe(false);
    expect(a.toString()).toContain("HyperLogLog(precision=6, registers=64");

    // Exercise small-precision alpha constants (16, 32, 64) and raw estimate branch (> 2.5 * m)
    for (const p of [4, 5, 6]) {
      const small = new HyperLogLog(p);
      for (let i = 0; i < 400; i += 1) {
        small.add(`bulk-${i}`);
      }
      expect(small.count()).toBeGreaterThan(100);
    }
  });
});
