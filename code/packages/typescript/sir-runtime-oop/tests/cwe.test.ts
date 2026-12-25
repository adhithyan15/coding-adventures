/**
 * Hostile receivers and arguments, by CWE class.
 *
 * Method names, widths and data all come from the running program.
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { intern, makeClosure } from "@coding-adventures/sir-runtime-core";
import * as oop from "../src/index.js";

describe("CWE-674: deeply nested and self-containing arrays", () => {
  it("CWE-674: flattens 100,000 levels without overflowing", () => {
    let deep: unknown[] = [7];
    for (let i = 0; i < 100_000; i += 1) deep = [deep];
    expect(oop.callMethod(deep, "flatten")).toEqual([7]);
  });

  it("CWE-674: refuses to flatten an array that contains itself", () => {
    const array: unknown[] = [1];
    array.push([array]);
    expect(() => oop.callMethod(array, "flatten")).toThrow("tried to flatten recursive array");
  });

  it("CWE-674: the same array twice is not a cycle", () => {
    const inner = [1];
    expect(oop.callMethod([inner, inner], "flatten")).toEqual([1, 1]);
  });

  it("CWE-674: inspects nested and recursive arrays", () => {
    const array: unknown[] = [1];
    array.push(array);
    expect(oop.callMethod(array, "inspect")).toBe("[1, [...]]");
  });
});

describe("CWE-400 and CWE-770: sizes chosen by the program", () => {
  it("CWE-400: flattens and flat_maps 300,000 elements", () => {
    const big = Array.from({ length: 300_000 }, (_, i) => i);
    expect((oop.callMethod([big], "flatten") as unknown[]).length).toBe(300_000);
    const same = makeClosure(() => big, []);
    expect((oop.callMethod([1], "flat_map", same) as unknown[]).length).toBe(300_000);
  });

  it("CWE-770: clamps an absurd padding width instead of exhausting the heap", () => {
    for (const name of ["ljust", "rjust", "center"]) {
      expect((oop.callMethod("a", name, 1e15, "xy") as string).length).toBe(100_000_001);
    }
    expect(oop.callMethod("a", "ljust", 6, "xyz")).toBe("axyzxy");
  });
});

describe("CWE-94 and CWE-1321: method and class names are data", () => {
  for (const name of ["constructor", "__proto__", "__defineGetter__", "valueOf"]) {
    it(`CWE-94: ${name} is not a method, directly or through send`, () => {
      expect(() => oop.callMethod([], name)).toThrow("undefined method");
      expect(() => oop.callMethod("a", "send", intern(name))).toThrow("undefined method");
    });
  }

  it("CWE-1321: __proto__ works as an ordinary class name", () => {
    oop.defineClass("__proto__");
    expect(oop.classOf(oop.newInstance("__proto__"))).toBe("__proto__");
    expect(oop.superclassOf("constructor")).toBe(null);
  });

  it("CWE-835: a cyclic superclass registration still terminates", () => {
    oop.defineClass("CweA", "CweB");
    oop.defineClass("CweB", "CweA");
    expect(oop.isA(oop.newInstance("CweA"), "Missing")).toBe(false);
    expect(oop.callSuper("missing", "CweA")).toBe(null);
  });
});

describe("CWE-703: a method body that raises", () => {
  it("CWE-703: restores the current self, from new and from a call", () => {
    const raise = makeClosure(() => {
      throw new Error("boom");
    }, []);
    oop.defineClass("CweFaulty");
    oop.defMethod("CweFaulty", "initialize", raise);
    oop.defMethod("CweFaulty", "explode", raise);
    oop.ivarSet("@cwe", "outer");

    expect(() => oop.callNew("CweFaulty")).toThrow("boom");
    expect(() => oop.callMethod(oop.newInstance("CweFaulty"), "explode")).toThrow("boom");
    expect(oop.ivarGet("@cwe")).toBe("outer");
  });
});
