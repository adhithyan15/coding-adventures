/**
 * Hostile values, by CWE class.
 *
 * Emitted programs pass whatever their author wrote straight into the runtime:
 * repeat counts, names, self-containing arrays. None of it may take the host
 * down or reach into JavaScript itself.
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import * as sir from "../src/index.js";

describe("CWE-770 and CWE-190: repetition", () => {
  it("CWE-770: refuses an array repetition too large to build", () => {
    for (const count of [1e12, 1e8, Number.MAX_SAFE_INTEGER]) {
      expect(() => sir.mul([0], count)).toThrow("argument too big");
      expect(() => sir.mul([1, 2, 3], count)).toThrow("argument too big");
    }
  });

  it("CWE-190: refuses a string repetition whose length is past exact integers or the engine", () => {
    expect(() => sir.mul("ab", Number.MAX_SAFE_INTEGER)).toThrow("argument too big");
    expect(() => sir.mul("a", 2 ** 40)).toThrow(RangeError);
  });

  it("CWE-20: a count that is not a positive integer gives an empty result", () => {
    for (const count of [-1, 0, 0.5, NaN, Infinity]) {
      expect(sir.mul([1], count)).toEqual([]);
      expect(sir.mul("a", count)).toBe("");
    }
  });

  it("CWE-400: an empty receiver does no work however large the count", () => {
    expect(sir.mul([], 1e15)).toEqual([]);
    expect(sir.mul("", 1e15)).toBe("");
  });
});

describe("CWE-94 and CWE-1321: names chosen by the program", () => {
  for (const name of ["constructor", "__proto__", "toString", "__defineGetter__", "eval"]) {
    it(`CWE-94: ${name} is not a builtin`, () => {
      expect(() => sir.callBuiltin(name, [])).toThrow("is not implemented");
      expect(() => sir.apply(sir.builtinClosure(name), [])).toThrow("is not implemented");
    });

    it(`CWE-1321: ${name} is an ordinary global name`, () => {
      expect(() => sir.globalGetStatic(name)).toThrow("undefined global");
      sir.globalSet(name, 1);
      expect(sir.globalGet(sir.intern(name))).toBe(1);
      expect(sir.intern(name)).toBe(sir.intern(name));
      expect(({} as Record<string, unknown>)["polluted"]).toBe(undefined);
    });
  }
});
