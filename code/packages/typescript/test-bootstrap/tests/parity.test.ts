/**
 * Vitest/Jest parity surface (TF01a section 7).  Every new matcher is checked
 * three ways: it passes on a right value, FAILS on a wrong value (negative
 * control) and its `.not` form behaves inversely.
 */
import { describe, it } from "node:test";
import {
  expect,
  expectCallOrder,
  AssertionError,
  fn,
  spyOn,
  vi,
  formatTitle,
  templateRows,
  describe as bdescribe,
  it as bit,
  test as btest,
} from "../dist/index.js";

function fails(f: () => void | Promise<void>): void {
  let threw = false;
  try {
    const r = f();
    if (r instanceof Promise) throw new Error("use failsAsync");
  } catch (e) {
    if (e instanceof AssertionError) threw = true;
    else throw e;
  }
  if (!threw) throw new Error("negative control: expected the assertion to FAIL but it passed");
}
async function failsAsync(f: () => Promise<void>): Promise<void> {
  let threw = false;
  try {
    await f();
  } catch (e) {
    if (e instanceof AssertionError) threw = true;
    else throw e;
  }
  if (!threw) throw new Error("negative control: expected the assertion to FAIL but it passed");
}

describe("matchers: toMatch / toMatchObject / toContainEqual / toHaveProperty / toBeTypeOf", () => {
  it("toMatch", () => {
    expect("hello world").toMatch(/wor/);
    expect("hello world").toMatch("lo w");
    expect("hello").not.toMatch(/xyz/);
    fails(() => expect("hello").toMatch(/xyz/));
    fails(() => expect("hello").not.toMatch(/ell/));
    fails(() => expect(42).toMatch(/4/)); // non-string never matches
  });
  it("toMatchObject is a recursive subset match", () => {
    expect({ a: 1, b: { c: 2, d: 3 }, e: [1, 2] }).toMatchObject({ b: { c: 2 }, e: [1, 2] });
    expect([{ a: 1, x: 9 }]).toMatchObject([{ a: 1 }]);
    fails(() => expect({ a: 1 }).toMatchObject({ a: 2 }));
    fails(() => expect({ a: 1 }).toMatchObject({ b: 1 }));
    fails(() => expect({ e: [1, 2, 3] }).toMatchObject({ e: [1, 2] })); // arrays need equal length
    fails(() => expect(5).toMatchObject({}));
    expect({ a: 1 }).not.toMatchObject({ a: 2 });
    fails(() => expect({ a: 1 }).not.toMatchObject({ a: 1 }));
  });
  it("toContainEqual", () => {
    expect([{ a: 1 }, { a: 2 }]).toContainEqual({ a: 2 });
    expect([{ a: 1 }]).not.toContainEqual({ a: 2 });
    fails(() => expect([{ a: 1 }]).toContainEqual({ a: 2 }));
    fails(() => expect("abc").toContainEqual("a"));
  });
  it("toHaveProperty", () => {
    const o = { a: { b: [{ c: 5 }] }, u: undefined };
    expect(o).toHaveProperty("a.b[0].c");
    expect(o).toHaveProperty("a.b[0].c", 5);
    expect(o).toHaveProperty(["a", "b", 0, "c"], 5);
    expect(o).toHaveProperty("u"); // present even though undefined
    expect(o).not.toHaveProperty("a.z");
    expect(o).not.toHaveProperty("a.b[0].c", 6);
    fails(() => expect(o).toHaveProperty("a.z"));
    fails(() => expect(o).toHaveProperty("a.b[0].c", 6));
    fails(() => expect(null).toHaveProperty("a"));
    fails(() => expect(o).not.toHaveProperty("a.b[0].c"));
  });
  it("toBeTypeOf", () => {
    expect(1).toBeTypeOf("number");
    expect(() => 1).toBeTypeOf("function");
    expect("s").not.toBeTypeOf("number");
    fails(() => expect("s").toBeTypeOf("number"));
  });
});

describe("toThrow forms and alias", () => {
  const boom = (): never => {
    throw new RangeError("bad range");
  };
  it("toThrowError aliases toThrow; Error instance compares message", () => {
    expect(boom).toThrowError("bad");
    expect(boom).toThrow(new RangeError("bad range"));
    expect(boom).not.toThrow(new RangeError("other"));
    fails(() => expect(boom).toThrow(new RangeError("other")));
    fails(() => expect(boom).toThrowError(TypeError));
    fails(() => expect(() => 1).toThrowError());
  });
  it("accepts an asymmetric matcher", () => {
    expect(boom).toThrow(expect.objectContaining({ message: "bad range" }));
    fails(() => expect(boom).toThrow(expect.objectContaining({ message: "nope" })));
  });
});

describe("asymmetric matchers", () => {
  it("expect.any / anything", () => {
    expect({ id: 7, name: "x" }).toEqual({ id: expect.any(Number), name: expect.any(String) });
    expect([new Date(), null]).toEqual([expect.any(Date), null]);
    expect({ a: 1 }).toEqual({ a: expect.anything() });
    fails(() => expect({ id: "7" }).toEqual({ id: expect.any(Number) }));
    fails(() => expect({ a: null }).toEqual({ a: expect.anything() }));
    expect({ id: "7" }).not.toEqual({ id: expect.any(Number) });
  });
  it("objectContaining / arrayContaining", () => {
    expect({ a: 1, b: 2 }).toEqual(expect.objectContaining({ a: 1 }));
    expect([1, 2, 3]).toEqual(expect.arrayContaining([3, 1]));
    expect({ list: [{ x: 1 }, { x: 2 }] }).toEqual({ list: expect.arrayContaining([{ x: 2 }]) });
    fails(() => expect({ a: 1 }).toEqual(expect.objectContaining({ a: 2 })));
    fails(() => expect([1, 2]).toEqual(expect.arrayContaining([9])));
    fails(() => expect("no").toEqual(expect.arrayContaining([])));
  });
  it("stringContaining / stringMatching", () => {
    expect("foobar").toEqual(expect.stringContaining("oba"));
    expect("foobar").toEqual(expect.stringMatching(/^foo/));
    fails(() => expect("foobar").toEqual(expect.stringContaining("zzz")));
    fails(() => expect("foobar").toEqual(expect.stringMatching(/^bar/)));
    fails(() => expect(5).toEqual(expect.stringMatching(/5/)));
  });
  it("extra / missing keys still fail around asymmetric values", () => {
    fails(() => expect({ a: 1, b: 2 }).toEqual({ a: expect.any(Number) }));
    fails(() => expect({ a: 1 }).toEqual({ a: expect.any(Number), b: 1 }));
  });
  it("expect.fail throws", () => {
    fails(() => expect.fail("boom"));
  });
});

describe("Set / Map equality is order-insensitive", () => {
  it("Sets", () => {
    expect(new Set([1, 2, 3])).toEqual(new Set([3, 1, 2]));
    expect(new Set([{ a: 1 }, { a: 2 }])).toEqual(new Set([{ a: 2 }, { a: 1 }]));
    expect(new Set([1, 2])).not.toEqual(new Set([1, 3]));
    expect(new Set([1, 2])).not.toEqual(new Set([1, 2, 3]));
    fails(() => expect(new Set([1, 2])).toEqual(new Set([1, 3])));
  });
  it("a Set never equals a Map, an array or an object", () => {
    expect(new Set([1])).not.toEqual([1]);
    expect(new Set([1])).not.toEqual(new Map([[1, null]]));
    expect(new Set()).not.toEqual({});
  });
  it("Maps", () => {
    expect(new Map([["a", 1], ["b", 2]])).toEqual(new Map([["b", 2], ["a", 1]]));
    expect(new Map([["a", 1]])).not.toEqual(new Map([["a", 2]]));
  });
});

describe(".resolves / .rejects", () => {
  it("resolves", async () => {
    await expect(Promise.resolve(5)).resolves.toBe(5);
    await expect(Promise.resolve({ a: 1, b: 2 })).resolves.toMatchObject({ a: 1 });
    await expect(Promise.resolve(5)).resolves.not.toBe(6);
    await failsAsync(() => expect(Promise.resolve(5)).resolves.toBe(6));
    await failsAsync(() => expect(Promise.reject(new Error("x"))).resolves.toBe(1));
    await failsAsync(() => expect(5).resolves.toBe(5)); // not a promise
  });
  it("rejects (the reason is the thrown value)", async () => {
    await expect(Promise.reject(new TypeError("nope"))).rejects.toThrow("nope");
    await expect(Promise.reject(new TypeError("nope"))).rejects.toThrow(TypeError);
    await expect(Promise.reject(new TypeError("nope"))).rejects.toBeInstanceOf(TypeError);
    await expect(Promise.reject({ code: 4, x: 1 })).rejects.toMatchObject({ code: 4 });
    await failsAsync(() => expect(Promise.reject(new TypeError("nope"))).rejects.toThrow("other"));
    await failsAsync(() => expect(Promise.reject(new TypeError("nope"))).rejects.toThrow(RangeError));
    await failsAsync(() => expect(Promise.resolve(1)).rejects.toThrow());
  });
});

describe("mocks: fn()", () => {
  it("records calls, results, order and this", () => {
    const m = fn((x: number) => x * 2);
    expect(m(2)).toBe(4);
    const obj = { m };
    obj.m(3);
    expect(m.mock.calls).toEqual([[2], [3]]);
    expect(m.mock.results.map((r) => r.value)).toEqual([4, 6]);
    expect(m.mock.lastCall).toEqual([3]);
    expect(m.mock.contexts[1]).toBe(obj);
    expect(m.mock.invocationCallOrder[1]).toBeGreaterThan(m.mock.invocationCallOrder[0]);
  });
  it("implementations, once-values, resolved/rejected", async () => {
    const m = fn<(a: number) => number>();
    expect(m(1)).toBeUndefined();
    m.mockReturnValue(10).mockReturnValueOnce(1).mockReturnValueOnce(2);
    expect([m(0), m(0), m(0)]).toEqual([1, 2, 10]);
    m.mockImplementation((a) => a + 1).mockImplementationOnce((a) => a - 1);
    expect([m(5), m(5)]).toEqual([4, 6]);
    expect(m.getMockImplementation()).toBeTypeOf("function");
    const p = fn<() => Promise<string>>();
    p.mockResolvedValueOnce("once").mockResolvedValue("always");
    await expect(p()).resolves.toBe("once");
    await expect(p()).resolves.toBe("always");
    p.mockRejectedValueOnce(new Error("r1")).mockRejectedValue(new Error("r2"));
    await expect(p()).rejects.toThrow("r1");
    await expect(p()).rejects.toThrow("r2");
  });
  it("throws are recorded and rethrown", () => {
    const m = fn(() => {
      throw new Error("x");
    });
    expect(() => m()).toThrow("x");
    expect(m.mock.results[0].type).toBe("throw");
  });
  it("mockClear keeps behaviour; mockReset restores the original implementation", () => {
    const m = fn((x: number) => x).mockReturnValue(99 as never);
    m(1);
    m.mockClear();
    expect(m.mock.calls).toHaveLength(0);
    expect(m(1)).toBe(99);
    m.mockReset();
    expect(m.mock.calls).toHaveLength(0);
    expect(m(1)).toBe(1);
    m.mock.clear();
    m.mock.reset();
  });
  it("vi namespace only exposes recording helpers", () => {
    expect(Object.keys(vi).sort()).toEqual(
      ["clearAllMocks", "fn", "isMockFunction", "mocked", "resetAllMocks", "restoreAllMocks", "spyOn"],
    );
    expect(vi.isMockFunction(vi.fn())).toBe(true);
    expect(vi.isMockFunction(() => 1)).toBe(false);
    const f = vi.fn();
    expect(vi.mocked(f)).toBe(f);
    expect("mock" in vi).toBe(false);
    expect("useFakeTimers" in vi).toBe(false);
    expect("stubGlobal" in vi).toBe(false);
  });
});

describe("mocks: spyOn", () => {
  it("calls through, can be overridden, and restores", () => {
    class Greeter {
      who = "w";
      greet(n: string): string {
        return `hi ${n} from ${this.who}`;
      }
    }
    const g = new Greeter();
    const s = spyOn(g, "greet");
    expect(g.greet("a")).toBe("hi a from w");
    expect(s).toHaveBeenCalledWith("a");
    s.mockImplementation(() => "fake");
    expect(g.greet("b")).toBe("fake");
    s.mockRestore();
    expect(g.greet("c")).toBe("hi c from w");
    expect(Object.prototype.hasOwnProperty.call(g, "greet")).toBe(false); // inherited method: own spy deleted
  });
  it("restores an own property and rejects non-functions / frozen objects", () => {
    const o = { f: () => 1 };
    const orig = o.f;
    const s = spyOn(o, "f").mockReturnValue(2);
    expect(o.f()).toBe(2);
    s.mockRestore();
    expect(o.f).toBe(orig);
    expect(() => spyOn({ n: 1 } as { n: unknown } as never, "n" as never)).toThrow(TypeError);
    const frozen = Object.freeze({ f: () => 1 });
    expect(() => spyOn(frozen, "f")).toThrow("inject the collaborator");
  });
  it("restoreAllMocks restores spies; clearAllMocks / resetAllMocks reach fn()s", () => {
    const o = { f: () => 1 };
    const orig = o.f;
    spyOn(o, "f");
    const m = fn(() => 5);
    m();
    vi.clearAllMocks();
    expect(m.mock.calls).toHaveLength(0);
    m.mockReturnValue(7);
    vi.resetAllMocks();
    expect(m()).toBe(5);
    vi.restoreAllMocks();
    expect(o.f).toBe(orig);
  });
});

describe("mock matchers", () => {
  it("toHaveBeenCalled*", () => {
    const m = fn();
    expect(m).not.toHaveBeenCalled();
    fails(() => expect(m).toHaveBeenCalled());
    m("a", { k: 1 });
    expect(m).toHaveBeenCalled();
    expect(m).toHaveBeenCalledOnce();
    expect(m).toHaveBeenCalledTimes(1);
    expect(m).toHaveBeenCalledWith("a", { k: 1 });
    expect(m).toHaveBeenCalledWith("a", expect.objectContaining({ k: 1 }));
    expect(m).not.toHaveBeenCalledWith("a");
    fails(() => expect(m).toHaveBeenCalledWith("b"));
    fails(() => expect(m).toHaveBeenCalledTimes(2));
    fails(() => expect(m).not.toHaveBeenCalled());
    m("z");
    fails(() => expect(m).toHaveBeenCalledOnce());
    expect(m).toHaveBeenLastCalledWith("z");
    expect(m).toHaveBeenNthCalledWith(1, "a", { k: 1 });
    fails(() => expect(m).toHaveBeenLastCalledWith("a"));
    fails(() => expect(m).toHaveBeenNthCalledWith(2, "a"));
    fails(() => expect(m).toHaveBeenNthCalledWith(9, "a"));
  });
  it("rejects non-mocks with a clear error", () => {
    expect(() => expect(() => 1).toHaveBeenCalled()).toThrow("mock function");
  });
  it("cross-spy ordering", () => {
    const a = fn();
    const b = fn();
    const c = fn();
    a();
    b();
    c();
    b(); // later call of b must not matter: first calls are compared
    expectCallOrder(a, b, c);
    expect(a).toHaveBeenCalledBefore(b);
    expect(b).not.toHaveBeenCalledBefore(a);
    fails(() => expectCallOrder(b, a));
    fails(() => expectCallOrder(a, fn())); // uncalled spy
    fails(() => expect(c).toHaveBeenCalledBefore(a));
    fails(() => expectCallOrder(a, (() => 1) as never));
  });
});

describe("each helpers", () => {
  it("formatTitle printf style", () => {
    expect(formatTitle("add %d + %i = %s", [1, 2.9, "3"], 0)).toBe("add 1 + 2 = 3");
    expect(formatTitle("j %j o %o #%# 100%%", [{ a: 1 }, [1]], 4)).toBe('j {"a":1} o [1] #4 100%');
    expect(formatTitle("missing %s", [], 0)).toBe("missing %s");
    expect(formatTitle("single %s", "x", 0)).toBe("single x");
    expect(formatTitle("f %f d %d", ["1.5x", 2n], 0)).toBe("f 1.5 d 2");
  });
  it("formatTitle $key style", () => {
    expect(formatTitle("$a and $b.c / $missing", { a: "x", b: { c: 2 } }, 1)).toBe("'x' and 2 / undefined");
  });
  it("templateRows", () => {
    expect(templateRows(["\n a | b\n ", "|", "\n", ""], [1, 2])).toEqual([{ a: 1, b: 2 }]);
    expect(() => templateRows(["a | b"], [1])).toThrow("multiple");
  });
});

// The wrappers register real node:test cases; the titles below are what the
// reporter shows, and a counter proves every row actually ran.
const ran: string[] = [];
bdescribe.each([[1, "one"], [2, "two"]])("describe.each %d %s", (n: number, s: string) => {
  bit("inner", () => {
    ran.push(`d${n}${s}`);
  });
});
bit.each([[1, 2, 3], [2, 3, 5]])("it.each adds %d + %d", (a: number, b: number, sum: number) => {
  expect(a + b).toBe(sum);
  ran.push(`i${a}`);
});
btest.each([{ a: 1, e: 2 }, { a: 2, e: 4 }])("test.each $a doubles to $e", ({ a, e }: { a: number; e: number }) => {
  expect(a * 2).toBe(e);
});
bit.each([10, 20])("single value rows %d", (v: number) => {
  expect(v).toBeGreaterThan(5);
});
bit.each`
  a    | b    | sum
  ${1} | ${2} | ${3}
  ${2} | ${2} | ${4}
`("template $a + $b", ({ a, b, sum }: { a: number; b: number; sum: number }) => {
  expect(a + b).toBe(sum);
});
bit("timeout as third argument", () => {
  expect(1).toBe(1);
}, 5000);
bit("options object", { timeout: 5000 }, () => {
  expect(1).toBe(1);
});
bit.skipIf(true)("skipIf(true) is reported as skipped", () => {
  throw new Error("must not run");
});
bit.skipIf(false)("skipIf(false) runs", () => {
  ran.push("skipIfFalse");
});
bit.runIf(false)("runIf(false) is reported as skipped", () => {
  throw new Error("must not run");
});
bit.runIf(true)("runIf(true) runs", () => {
  ran.push("runIfTrue");
});
bdescribe.skipIf(true)("describe.skipIf(true)", () => {
  bit("never", () => {
    throw new Error("must not run");
  });
});
bit.todo("todo is reported as todo");
bit.skip("explicit skip", () => {
  throw new Error("must not run");
});

describe("parameterised registration actually ran", () => {
  it("all rows executed", () => {
    // node:test runs sibling tests sequentially in declaration order, so the
    // top-level registrations above have already completed.
    expect(ran).toContain("d1one");
    expect(ran).toContain("d2two");
    expect(ran).toContain("i1");
    expect(ran).toContain("i2");
    expect(ran).toContain("skipIfFalse");
    expect(ran).toContain("runIfTrue");
  });
});

// Regression tests for the security review of this change.
describe("review regressions", () => {
  it("toEqual compares own keys only, so an inherited key cannot stand in", () => {
    fails(() => expect({ x: 1 }).toEqual({ constructor: expect.anything() }));
    fails(() => expect({ x: 1 }).toEqual({ toString: expect.any(Function) }));
    expect({ constructor: 1 }).toEqual({ constructor: expect.anything() });
  });

  it("restoreAllMocks unwinds a twice-spied method back to the original", () => {
    const original = () => "real";
    const target = { run: original };
    spyOn(target, "run").mockReturnValue("first");
    spyOn(target, "run").mockReturnValue("second");
    expect(target.run()).toBe("second");
    vi.restoreAllMocks();
    expect(target.run).toBe(original);
    expect(target.run()).toBe("real");
  });

  it("a stale spy's mockRestore does not remove a newer spy", () => {
    const target = { run: () => "real" };
    const first = spyOn(target, "run");
    first.mockRestore();
    const second = spyOn(target, "run").mockReturnValue("second");
    first.mockRestore();
    expect(target.run()).toBe("second");
    second.mockRestore();
    expect(target.run()).toBe("real");
  });

  it("%d, %i and %f format a Symbol without throwing", () => {
    const s = Symbol("k");
    for (const spec of ["%d", "%i", "%f"]) {
      expect(typeof formatTitle(`v ${spec}`, [s], 0)).toBe("string");
    }
  });
});
