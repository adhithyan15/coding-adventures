/**
 * The CWE classes a constant-time comparison answers for, one test each.
 *
 * CWE-208 (timing) is not measured here: wall-clock assertions are flaky on a
 * shared runner. It rests on the source having no data-dependent branch, and on
 * the warrant evidence this package's BUILD checks.
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { ctEq, ctEqU64, ctSelectBytes } from "../src/index.js";

describe("hostile arguments", () => {
  it("CWE-20 and CWE-704: coercible values are refused, not compared", () => {
    for (const bad of ["abc", null, undefined, 7, { length: 0 }]) {
      expect(() => ctEq(bad as never, [])).toThrow(TypeError);
    }
    expect(() => ctSelectBytes([1], [2], 1 as never)).toThrow(TypeError);
  });

  it("CWE-770: an array claiming 2^32 elements is refused before allocating", () => {
    const claims = new Proxy([] as number[], {
      get: (target, key) => (key === "length" ? 2 ** 32 : Reflect.get(target, key)),
    });
    expect(() => ctEq(claims, [])).toThrow("length must be a non-negative integer");
  });

  it("CWE-190: 64-bit values do not wrap, and unsafe numbers are refused", () => {
    expect(() => ctEqU64(1n << 64n, 0n)).toThrow(RangeError);
    expect(() => ctEqU64(-1n, (1n << 64n) - 1n)).toThrow(RangeError);
    expect(() => ctEqU64(2 ** 53, 0)).toThrow(RangeError);
    expect(ctEqU64((1n << 64n) - 1n, (1n << 64n) - 1n)).toBe(true);
  });

  it("CWE-367: converting one argument cannot rewrite the other after the fact", () => {
    const left = new Uint8Array([1]);
    const right: number[] = [2];
    const rewriting = new Proxy(right, {
      get: (target, key) => {
        if (key === "length") left[0] = 2;
        return Reflect.get(target, key);
      },
    });
    expect(ctEq(left, rewriting)).toBe(false);
  });
});
