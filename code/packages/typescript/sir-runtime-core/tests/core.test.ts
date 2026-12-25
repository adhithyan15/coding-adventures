/** Tests for @coding-adventures/sir-runtime-core. */

import { describe, it, expect, afterEach } from "@coding-adventures/test-bootstrap";
import * as sir from "../src/index.js";
import { SirError } from "@coding-adventures/sir-runtime-exceptions";

describe("truthiness (false/nil-only)", () => {
  it("only false and nil are falsy", () => {
    expect(sir.truthy(false)).toBe(false);
    expect(sir.truthy(null)).toBe(false);
  });

  it("everything else is truthy", () => {
    for (const v of [0, "", 1, "x", sir.intern("s")] as sir.Val[]) {
      expect(sir.truthy(v)).toBe(true);
    }
  });
});

describe("symbols", () => {
  it("interned symbols share identity", () => {
    expect(sir.intern("a")).toBe(sir.intern("a"));
    expect(sir.intern("a")).not.toBe(sir.intern("b"));
  });

  it("eq is symbol-aware", () => {
    expect(sir.eq(sir.intern("a"), sir.intern("a"))).toBe(true);
    expect(sir.eq(sir.intern("a"), sir.intern("b"))).toBe(false);
    expect(sir.eq(1, 1)).toBe(true);
  });
});

describe("pairs", () => {
  it("cons/car/cdr", () => {
    const p = sir.cons(1, 2);
    expect(sir.car(p)).toBe(1);
    expect(sir.cdr(p)).toBe(2);
    expect(sir.isPair(p)).toBe(true);
    expect(sir.isPair(1)).toBe(false);
  });

  it("car/cdr reject non-pairs", () => {
    expect(() => sir.car(1)).toThrow(TypeError);
    expect(() => sir.cdr(1)).toThrow(TypeError);
  });

  it("list display", () => {
    const proper = sir.cons(1, sir.cons(2, sir.cons(3, null)));
    expect(sir.toDisplay(proper)).toBe("(1 2 3)");
    expect(sir.toDisplay(sir.cons(1, 2))).toBe("(1 . 2)");
  });
});

describe("predicates and display", () => {
  it("predicates", () => {
    expect(sir.isNull(null)).toBe(true);
    expect(sir.isNull(0)).toBe(false);
    expect(sir.isNumber(3)).toBe(true);
    expect(sir.isSymbol(sir.intern("x"))).toBe(true);
    expect(sir.isSymbol("x")).toBe(false);
  });

  it("display forms", () => {
    expect(sir.toDisplay(null)).toBe("nil");
    expect(sir.toDisplay(true)).toBe("#t");
    expect(sir.toDisplay(false)).toBe("#f");
    expect(sir.toDisplay(sir.intern("sym"))).toBe("sym");
    expect(sir.toDisplay(42)).toBe("42");
    expect(sir.toDisplay("hi")).toBe("hi");
  });

  it("display convention: Ruby booleans", () => {
    // Default is Lisp (`#t`/`#f`); a Ruby-sourced program selects
    // `true`/`false`. Restore the default so module state does not leak.
    try {
      sir.setDisplayConvention("ruby");
      expect(sir.toDisplay(true)).toBe("true");
      expect(sir.toDisplay(false)).toBe("false");
      // Non-boolean forms are convention-independent.
      expect(sir.toDisplay(null)).toBe("nil");
      expect(sir.toDisplay(sir.intern("sym"))).toBe("sym");
      // An unrecognised convention falls back to the Lisp default.
      sir.setDisplayConvention("klingon");
      expect(sir.toDisplay(true)).toBe("#t");
    } finally {
      sir.setDisplayConvention("lisp");
    }
    expect(sir.toDisplay(true)).toBe("#t");
  });

  it("display convention: Python booleans and None (#18496)", () => {
    // A Python-sourced program selects `True`/`False` and `None`.
    // Restore the default so module state does not leak.
    try {
      sir.setDisplayConvention("python");
      expect(sir.toDisplay(true)).toBe("True");
      expect(sir.toDisplay(false)).toBe("False");
      expect(sir.toDisplay(null)).toBe("None");
      expect(sir.toDisplay(undefined as unknown as sir.Val)).toBe("None");
      expect(sir.toDisplay(sir.intern("sym"))).toBe("sym");
    } finally {
      sir.setDisplayConvention("lisp");
    }
    expect(sir.toDisplay(true)).toBe("#t");
  });

  describe("display convention: APL high-minus + NDArray (SIR22)", () => {
    // An APL-sourced program selects `setDisplayConvention("apl")` so a
    // negative number renders with APL's own high-minus glyph (`¯`, not
    // ASCII `-`) and an `NDArray`-shaped value (the `{ shape, data }`
    // `@coding-adventures/sir-runtime-array` constructs — duck-typed here,
    // never imported, since this package has no dependency on that one)
    // renders the way a real APL session echoes a bare auto-printed
    // result. Restore the default afterwards so module state does not
    // leak into other tests.
    afterEach(() => {
      sir.setDisplayConvention("lisp");
    });

    it("negative and non-negative numbers", () => {
      sir.setDisplayConvention("apl");
      expect(sir.toDisplay(-3)).toBe("¯3");
      expect(sir.toDisplay(3)).toBe("3");
      expect(sir.toDisplay(0)).toBe("0");
      expect(sir.toDisplay(-3.5)).toBe("¯3.5");
    });

    it("the default (non-apl) convention keeps ASCII minus", () => {
      expect(sir.toDisplay(-3)).toBe("-3");
    });

    it("rank-0 (scalar) NDArray", () => {
      sir.setDisplayConvention("apl");
      const scalar = { shape: [], data: Float64Array.of(6) };
      expect(sir.toDisplay(scalar as unknown as sir.Val)).toBe("6");
    });

    it("rank-1 (vector) NDArray, including a negative element", () => {
      sir.setDisplayConvention("apl");
      const vec = { shape: [3], data: Float64Array.of(1, -2, 3) };
      expect(sir.toDisplay(vec as unknown as sir.Val)).toBe("1 ¯2 3");
    });

    it("an empty rank-1 NDArray prints as the empty string", () => {
      sir.setDisplayConvention("apl");
      const empty = { shape: [0], data: new Float64Array(0) };
      expect(sir.toDisplay(empty as unknown as sir.Val)).toBe("");
    });

    it("rank-2 (matrix) NDArray, column-major storage rendered row-major", () => {
      sir.setDisplayConvention("apl");
      // A 2x3 matrix [[1,2,3],[4,5,6]] stored column-major:
      // data[col*rows + row], rows=2 -> [1,4,2,5,3,6].
      const matrix = {
        shape: [2, 3],
        data: Float64Array.of(1, 4, 2, 5, 3, 6),
      };
      expect(sir.toDisplay(matrix as unknown as sir.Val)).toBe("1 2 3\n4 5 6");
    });

    it("an NDArray-shaped value under the default convention is not duck-typed", () => {
      // The NDArray branch is gated on the "apl" convention specifically —
      // a non-APL-sourced program should never accidentally special-case
      // an object that merely happens to have `shape`/`data` fields.
      const scalar = { shape: [], data: Float64Array.of(6) };
      expect(sir.toDisplay(scalar as unknown as sir.Val)).toBe(
        String(scalar)
      );
    });
  });
});

// SIR28 §7: the old `print`/`puts` functions (and their dedicated tests)
// are gone — every frontend now emits `__sys_write__`, implemented below as
// `write`. The `"none"` cases cover `print`'s old shape; the `"per_value"`
// cases cover `puts`'s old shape, including its array-flattening and
// cycle-safety behavior (CWE-674).
describe("write (SIR28 §2.1: __sys_write__, the console-output primitive)", () => {
  // `write(stream, terminator, unpackArrays, ...values)` carries what used
  // to be several backend-hardcoded newline policies as explicit DATA
  // instead — see the CHANGELOG entry and SIR28-syscall-primitives.md §2.1's
  // table.
  // Recording fakes for the two streams a runtime can address. Each call
  // builds its own runtime, so there is nothing to restore afterwards.
  function record(fn: (io: sir.SirRuntime) => void): { stdout: string; stderr: string } {
    const seen = { stdout: "", stderr: "" };
    fn(sir.createRuntime({
      stdout: { write: (text) => (seen.stdout += text) },
      stderr: { write: (text) => (seen.stderr += text) },
    }));
    return seen;
  }

  const capture = (fn: (io: sir.SirRuntime) => void): string => record(fn).stdout;

  it('"none" writes every value back-to-back with no newline (old `print`)', () => {
    expect(capture((io) => expect(io.write("stdout", "none", false, "a", "b")).toBe(null))).toBe(
      "ab",
    );
  });

  it('"per_value" writes one newline per value (old `puts`)', () => {
    expect(capture((io) => io.write("stdout", "per_value", false, 1, 2))).toBe("1\n2\n");
  });

  it('"per_value" with zero values writes a single blank line', () => {
    expect(capture((io) => io.write("stdout", "per_value", false))).toBe("\n");
  });

  it('"per_value" with unpackArrays flattens a nested array, one leaf per line', () => {
    expect(capture((io) => io.write("stdout", "per_value", true, [1, [2, 3], 4]))).toBe(
      "1\n2\n3\n4\n",
    );
  });

  it('"per_value" without unpackArrays displays the array as one value (toDisplay\'s array fallback: `String(v)`, no brackets)', () => {
    expect(capture((io) => io.write("stdout", "per_value", false, [1, 2]))).toBe("1,2\n");
  });

  it('"once" space-joins every value with a single trailing newline (Python/JS console.log)', () => {
    expect(capture((io) => io.write("stdout", "once", false, 1, 2))).toBe("1 2\n");
  });

  it('stream "stderr" writes to stderr, not stdout', () => {
    const seen = record((io) => io.write("stderr", "once", false, "oops"));
    expect(seen.stderr).toBe("oops\n");
    expect(seen.stdout).toBe("");
  });

  it("CWE-362: runtimes do not share output streams", () => {
    const mine = record((io) => {
      const theirs = record((other) => other.write("stdout", "none", false, "theirs"));
      io.write("stdout", "none", false, "mine");
      expect(theirs.stdout).toBe("theirs");
    });
    expect(mine.stdout).toBe("mine");
  });

  it("CWE-471: changing the streams object afterwards redirects nothing", () => {
    let out = "";
    const streams = { stdout: { write: (t: string) => (out += t) }, stderr: { write: () => true } };
    const io = sir.createRuntime(streams);
    streams.stdout = { write: () => "hijacked" };
    io.write("stdout", "none", false, "a");
    expect(out).toBe("a");
    expect(Object.isFrozen(io)).toBe(true);
  });

  it("dispatches __sys_write__ only on a runtime", () => {
    expect(() => sir.callBuiltin("__sys_write__", [])).toThrow("needs a runtime");
    const args = ["stdout", "none", false, "x"];
    expect(record((io) => io.callBuiltin("__sys_write__", args)).stdout).toBe("x");
    expect(record((io) => sir.apply(io.builtinClosure("__sys_write__"), args)).stdout).toBe("x");
    record((io) => {
      expect(io.callBuiltin("+", [1, 2])).toBe(3);
      for (const name of ["constructor", "__proto__", "toString"]) {
        expect(() => io.callBuiltin(name, [])).toThrow("is not implemented");
      }
    });
  });

  // A sink can fail the way a real pipe does. The runtime has no business
  // swallowing that: the error reaches the program that wrote.
  function faulty(failOnCall: number) {
    const taken: string[] = [];
    let calls = 0;
    const sink = {
      write: (text: string) => {
        calls += 1;
        if (calls === failOnCall) throw new Error("EPIPE: broken pipe");
        taken.push(text);
        return true;
      },
    };
    return { sink, taken };
  }

  it("lets a sink's error reach the caller, for every terminator", () => {
    for (const terminator of ["none", "once", "per_value"]) {
      const { sink, taken } = faulty(1);
      const io = sir.createRuntime({ stdout: sink, stderr: sink });
      expect(() => io.write("stdout", terminator, false, "a")).toThrow("EPIPE");
      expect(taken).toEqual([]);
    }
  });

  it("stops at the failing write, and writes again afterwards", () => {
    const { sink, taken } = faulty(2);
    const io = sir.createRuntime({ stdout: sink, stderr: sink });
    expect(() => io.write("stdout", "per_value", true, [1, 2, 3])).toThrow("EPIPE");
    io.write("stdout", "per_value", true, [4]);
    expect(taken).toEqual(["1\n", "4\n"]);
  });

  it("keeps stderr usable when stdout is broken", () => {
    const broken = faulty(1);
    const fine = faulty(0);
    const io = sir.createRuntime({ stdout: broken.sink, stderr: fine.sink });
    expect(() => io.callBuiltin("__sys_write__", ["stdout", "once", false, "x"])).toThrow("EPIPE");
    io.callBuiltin("__sys_write__", ["stderr", "once", false, "y"]);
    expect(fine.taken).toEqual(["y\n"]);
  });

  it('"per_value" with unpackArrays terminates on a self-referential array (CWE-674)', () => {
    const a: unknown[] = [];
    a.push(a);
    expect(capture((io) => io.write("stdout", "per_value", true, a))).toBe("[...]\n");
  });

  it("routes through callBuiltin by name", () => {
    expect(
      capture((io) =>
        expect(io.callBuiltin("__sys_write__", ["stdout", "once", false, "hi"])).toBe(null),
      ),
    ).toBe("hi\n");
  });
});

describe("arithmetic", () => {
  it("variadic", () => {
    expect(sir.add(1, 2, 3)).toBe(6);
    expect(sir.add()).toBe(0);
    expect(sir.sub(10, 3, 2)).toBe(5);
    expect(sir.sub(5)).toBe(-5);
    expect(sir.sub()).toBe(0);
    expect(sir.mul(2, 3, 4)).toBe(24);
    expect(sir.mul()).toBe(1);
  });

  it("truncating division", () => {
    expect(sir.div(7, 2)).toBe(3);
    expect(sir.div(-7, 2)).toBe(-3);
    expect(sir.div()).toBe(0);
    expect(sir.div(9, 3, 1)).toBe(3);
  });

  it("integer division by zero raises a typed ZeroDivisionError (T2)", () => {
    // Ruby `1 / 0` raises `ZeroDivisionError: divided by 0`; bare JS `/`
    // silently yields Infinity, so the runtime must ADD the check.
    expect(() => sir.div(1, 0)).toThrow(SirError);
    try {
      sir.div(1, 0);
    } catch (e) {
      expect((e as InstanceType<typeof SirError>).sirClass).toBe("ZeroDivisionError");
      expect((e as Error).message).toBe("divided by 0");
    }
  });

  it("float division by zero also raises ZeroDivisionError (T2)", () => {
    // Ruby raises for float `/` by 0 too (`1.0 / 0` → ZeroDivisionError);
    // JS would give Infinity. The divisor is 0 in both int and float cases.
    expect(() => sir.div(1.5, 0)).toThrow(SirError);
  });

  it("a zero divisor anywhere in the fold raises (T2)", () => {
    // The guard is inside the fold, so a trailing 0 divisor still raises.
    expect(() => sir.div(10, 2, 0)).toThrow(SirError);
  });

  it("a non-zero divisor never raises — regression", () => {
    expect(sir.div(6, 3)).toBe(2);
    expect(sir.div(0, 5)).toBe(0); // 0 as the DIVIDEND is fine
  });

  it("comparisons", () => {
    expect(sir.lt(1, 2)).toBe(true);
    expect(sir.gt(2, 1)).toBe(true);
  });

  // ── SIR21 T3b-2: `truncDiv` / `trueDiv` ──────────────────────────────
  //
  // `div` above IS `div_floor`'s dispatch target (a documented, unfixed
  // pre-existing limitation — see `div`'s own doc comment in
  // `arithmetic.ts`), so no separate test is needed for that name here.

  it("truncDiv rounds toward zero on every sign combination", () => {
    expect(sir.truncDiv(7, 2)).toBe(3);
    expect(sir.truncDiv(-7, 2)).toBe(-3);
    expect(sir.truncDiv(7, -2)).toBe(-3);
    expect(sir.truncDiv(-7, -2)).toBe(3);
    expect(sir.truncDiv(-6, 2)).toBe(-3); // exact division: trunc == floor
  });

  it("truncDiv by zero raises a typed ZeroDivisionError", () => {
    expect(() => sir.truncDiv(1, 0)).toThrow(SirError);
    try {
      sir.truncDiv(1, 0);
    } catch (e) {
      expect((e as InstanceType<typeof SirError>).sirClass).toBe("ZeroDivisionError");
      expect((e as Error).message).toBe("divided by 0");
    }
  });

  it("trueDiv always true-divides, even on two integer operands", () => {
    // `div`'s own test above asserts `sir.div(7, 2) === 3` (truncated);
    // trueDiv on the SAME operands must be the exact float `3.5` — the
    // entire point of a separate always-float op.
    expect(sir.trueDiv(7, 2)).toBe(3.5);
    expect(sir.trueDiv(-7, 2)).toBe(-3.5);
    expect(sir.trueDiv(6, 3)).toBe(2);
  });

  it("trueDiv by zero raises a typed ZeroDivisionError", () => {
    expect(() => sir.trueDiv(1, 0)).toThrow(SirError);
    try {
      sir.trueDiv(1, 0);
    } catch (e) {
      expect((e as InstanceType<typeof SirError>).sirClass).toBe("ZeroDivisionError");
      expect((e as Error).message).toBe("divided by 0");
    }
  });

  // ── Floored modulo `%` (#18496 item 2) ─────────────────────────────────

  it("mod computes floored modulo across all sign combinations", () => {
    expect(sir.mod(7, 3)).toBe(1);
    expect(sir.mod(-7, 3)).toBe(2);
    expect(sir.mod(7, -3)).toBe(-2);
    expect(sir.mod(-7, -3)).toBe(-1);
    expect(sir.mod(6, 3)).toBe(0);
    expect(sir.mod(-6, 3)).toBe(0);
  });

  it("mod dispatches through callBuiltin('%', ...)", () => {
    expect(sir.callBuiltin("%", [7, 3])).toBe(1);
    expect(sir.callBuiltin("%", [-7, 3])).toBe(2);
    expect(sir.callBuiltin("%", [7, -3])).toBe(-2);
    expect(sir.callBuiltin("%", [-7, -3])).toBe(-1);
  });

  it("mod by zero raises a typed ZeroDivisionError", () => {
    expect(() => sir.mod(1, 0)).toThrow(SirError);
    try {
      sir.mod(1, 0);
    } catch (e) {
      expect((e as InstanceType<typeof SirError>).sirClass).toBe("ZeroDivisionError");
      expect((e as Error).message).toBe("divided by 0");
    }
  });
});

describe("polymorphic + (string/array concat)", () => {
  it("string concat", () => {
    expect(sir.add("a", "b")).toBe("ab");
    expect(sir.add("a", "b", "c")).toBe("abc"); // variadic fold
    expect(sir.add("n=", 1)).toBe("n=1"); // non-string operand rendered via display
  });

  it("array concat builds a fresh array (no aliasing)", () => {
    const a = [1];
    const b = [2];
    const r = sir.add(a, b) as unknown[];
    expect(r).toEqual([1, 2]);
    expect(r).not.toBe(a); // fresh — not the receiver
    expect(a).toEqual([1]); // inputs untouched
    expect(b).toEqual([2]);
  });

  it("array concat is variadic and does not rely on [] + []", () => {
    expect(sir.add([], []) as unknown[]).toEqual([]);
    expect(sir.add([1], [2], [3]) as unknown[]).toEqual([1, 2, 3]);
  });

  it("numeric + unchanged", () => {
    expect(sir.add(1, 2)).toBe(3);
  });
});

describe("in-place addition iadd (+=)", () => {
  it("array in-place mutation and aliasing", () => {
    const xs = [1, 2];
    const ys = xs;
    const r = sir.iadd(xs, [3, 4]);
    expect(r).toBe(xs);
    expect(ys).toEqual([1, 2, 3, 4]);
    expect(sir.callBuiltin("+=", [xs, [5]])).toBe(xs);
    expect(ys).toEqual([1, 2, 3, 4, 5]);
  });

  it("non-array fallback to numeric addition", () => {
    expect(sir.iadd(1, 2)).toBe(3);
    expect(sir.callBuiltin("+=", [10, 20])).toBe(30);
  });
});

describe("polymorphic << (Ruby's shift operator)", () => {
  it("integer left shift", () => {
    expect(sir.shiftLeft(5, 2)).toBe(20);
    expect(sir.shiftLeft(1, 0)).toBe(1);
  });

  it("zero receiver stays zero regardless of shift amount", () => {
    expect(sir.shiftLeft(0, 40)).toBe(0);
  });

  it("negative amount reverses direction (a right shift)", () => {
    expect(sir.shiftLeft(5, -1)).toBe(2);
    expect(sir.shiftLeft(-8, -1)).toBe(-4); // arithmetic (sign-extending) right shift
  });

  it("does not use native << (which would mask to a 32-bit int)", () => {
    // 1 << 40 under JS's native `<<` would silently give the WRONG answer
    // (Int32-coerced, shift count masked to 5 bits). The runtime helper
    // must use the plain-`number` multiplicative path instead.
    expect(sir.shiftLeft(1, 40)).toBe(1099511627776);
  });

  it("float amount truncates toward zero", () => {
    expect(sir.shiftLeft(5, 2.9)).toBe(20);
  });

  it("array receiver pushes each operand in place, never flattened", () => {
    const a = [1, 2];
    const r = sir.shiftLeft(a, 3);
    expect(r).toBe(a); // SAME receiver -- mutates, unlike `add`'s fresh array
    expect(a).toEqual([1, 2, 3]);
    // A nested array operand is pushed as ONE element (unlike `add`, which
    // would concatenate/flatten it).
    const b = [1];
    sir.shiftLeft(b, [2, 3]);
    expect(b).toEqual([1, [2, 3]]);
  });

  it("string receiver concatenates to a new string via the tolerant display convention", () => {
    const a = "ab";
    const r = sir.shiftLeft(a, "cd");
    expect(r).toBe("abcd");
    expect(sir.shiftLeft("n=", 1)).toBe("n=1"); // non-string operand rendered via display, never throws
  });

  it("no args returns 0", () => {
    expect(sir.shiftLeft()).toBe(0);
  });

  it("is registered in the builtin dispatch table", () => {
    expect(sir.callBuiltin("<<", [5, 2])).toBe(20);
  });

  it("the dispatch table does not resolve inherited Object.prototype members", () => {
    // Security-review regression: `builtins` is indexed by a SIR-name
    // string, so a plain object literal would resolve `constructor`/
    // `toString`/`hasOwnProperty`/etc. for a lookup MISS instead of the
    // intended `undefined`, letting it slip past `callBuiltin`'s
    // `fn === undefined` guard and get INVOKED (the [[dynamic-dispatch-rce]]
    // hazard the JS sibling backend already guards against via
    // `Object.create(null)`). Adding `"<<"` to the table must not
    // regress that guard.
    expect(() => sir.callBuiltin("constructor", [])).toThrow();
    expect(() => sir.callBuiltin("toString", [])).toThrow();
    expect(() => sir.callBuiltin("hasOwnProperty", [])).toThrow();
    expect(() => sir.callBuiltin("__defineGetter__", [])).toThrow();
  });
});

describe("polymorphic * (string/array repeat and join)", () => {
  it("string repeat", () => {
    expect(sir.mul("ab", 3)).toBe("ababab");
    expect(sir.mul("x", 0)).toBe(""); // non-positive count → empty
    expect(sir.mul("x", -2)).toBe(""); // negative → empty
    expect(sir.mul("x", 1.5)).toBe(""); // non-integer → empty
  });

  it("array repeat builds a fresh array", () => {
    expect(sir.mul([0], 3) as unknown[]).toEqual([0, 0, 0]);
    expect(sir.mul([1, 2], 2) as unknown[]).toEqual([1, 2, 1, 2]);
    expect(sir.mul([1], 0) as unknown[]).toEqual([]); // non-positive → empty
    expect(sir.mul([1], -1) as unknown[]).toEqual([]);
  });

  it("array join with a string separator", () => {
    expect(sir.mul([1, 2], ", ")).toBe("1, 2");
    expect(sir.mul([], ", ")).toBe(""); // empty array joins to empty string
  });

  it("numeric * unchanged", () => {
    expect(sir.mul(2, 3)).toBe(6);
  });

  it("rejects oversize repeat with a Ruby-shaped ArgumentError", () => {
    expect(() => sir.mul("ab", Number.MAX_SAFE_INTEGER)).toThrow("argument too big");
    expect(() => sir.mul([1, 2, 3], Number.MAX_SAFE_INTEGER)).toThrow("argument too big");
  });

  it("empty receiver short-circuits a huge count (no work, no throw)", () => {
    expect(sir.mul("", Number.MAX_SAFE_INTEGER)).toBe("");
    expect(sir.mul([], Number.MAX_SAFE_INTEGER) as unknown[]).toEqual([]);
  });
});

describe("closures, globals, dispatch", () => {
  it("makeClosure prepends captures", () => {
    const f = (a: sir.Val, b: sir.Val, c: sir.Val): sir.Val =>
      (a as number) + (b as number) + (c as number);
    const c = sir.makeClosure(f, [10, 20]);
    expect(sir.apply(c, [5])).toBe(35);
  });

  it("apply rejects non-closures", () => {
    expect(() => sir.apply(42, [])).toThrow(TypeError);
  });

  it("apply on a nil target raises LocalJumpError (no block given)", () => {
    // No-block-given case: a `yield` reached through a nil block parameter.
    expect(() => sir.apply(null, [1, 2])).toThrow(sir.LocalJumpError);
    expect(() => sir.apply(null, [])).toThrow(/no block given/);
    // Distinct from the non-closure TypeError so the two stay separable.
    expect(new sir.LocalJumpError()).not.toBeInstanceOf(TypeError);
  });

  it("global store roundtrip", () => {
    sir.globalSet("g1", 99);
    expect(sir.globalGet("g1")).toBe(99);
    expect(sir.globalGetStatic("g1")).toBe(99);
    sir.globalSet(sir.intern("g2"), 7);
    expect(sir.globalGet(sir.intern("g2"))).toBe(7);
  });

  it("undefined globals throw", () => {
    expect(() => sir.globalGet("nope")).toThrow();
    expect(() => sir.globalGetStatic("nope2")).toThrow();
  });

  it("callBuiltin and builtinClosure", () => {
    expect(sir.callBuiltin("+", [1, 2, 3])).toBe(6);
    expect(() => sir.callBuiltin("nope", [])).toThrow();
    const plus = sir.builtinClosure("+");
    expect(sir.apply(plus, [4, 5])).toBe(9);
  });
});

describe("doubleSplatMerge (call-position **h)", () => {
  it("merges maps left-to-right, later keys win", () => {
    const h1 = new Map<sir.Val, sir.Val>([
      ["a", 1],
      ["b", 2],
    ]);
    const h2 = new Map<sir.Val, sir.Val>([
      ["b", 3],
      ["c", 4],
    ]);
    const merged = sir.doubleSplatMerge(h1, h2);
    expect(merged.get("a")).toBe(1);
    expect(merged.get("b")).toBe(3); // h2 overwrites h1
    expect(merged.get("c")).toBe(4);
  });

  it("returns a fresh map (no aliasing of inputs)", () => {
    const h = new Map<sir.Val, sir.Val>([["k", 1]]);
    const merged = sir.doubleSplatMerge(h);
    merged.set("k", 99);
    expect(h.get("k")).toBe(1); // source untouched
  });

  it("merges zero maps into an empty map", () => {
    expect(sir.doubleSplatMerge().size).toBe(0);
  });

  it("preserves non-string Val keys (symbols)", () => {
    const sym = sir.intern("opt");
    const h = new Map<sir.Val, sir.Val>([[sym, 7]]);
    const merged = sir.doubleSplatMerge(h);
    expect(merged.get(sym)).toBe(7);
  });

  it("throws on a non-map operand (backend coverage gap)", () => {
    expect(() => sir.doubleSplatMerge(5 as unknown as sir.Val)).toThrow();
  });
});
