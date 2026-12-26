/**
 * Escaping the default VM from plain Starlark source, by CWE class.
 *
 * These programs go through the real compiler, so they are exactly what an
 * author of a hostile .star file could write. They cover the built-in mini VM
 * (`createMiniStarlarkVM`) only, not `createStarlarkVM` from starlark-vm.
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { compileStarlark } from "@coding-adventures/starlark-ast-to-bytecode-compiler";
import type { CodeObject } from "@coding-adventures/virtual-machine";
import { Op, StarlarkInterpreter, interpret, type CompileFn } from "../src/index.js";

const compileFn = compileStarlark as unknown as CompileFn;
const run = (source: string) => interpret(source, { compileFn });

/** Source for a dict literal dressed up as a function record, and a call. */
function forged(instructions: [number, string][], constants: string): string {
  const body = instructions
    .map(([opcode, operand]) => `{"opcode": ${opcode}, "operand": ${operand}}`)
    .join(", ");
  return (
    `f = {"__type__": "function", "defaults": [], ` +
    `"code": {"instructions": [${body}], "constants": ${constants}, "names": []}}\n` +
    `x = f()\n`
  );
}

describe("CWE-913 and CWE-1321: forged function records", () => {
  it("CWE-1321: a forged body cannot write to Object.prototype", () => {
    const source = forged(
      [
        [Op.LOAD_CONST, '"__proto__"'],
        [Op.LOAD_CONST, '"k"'],
        [Op.LOAD_CONST, '"v"'],
        [Op.STORE_SUBSCRIPT, "0"],
      ],
      '{"k": "cwePolluted", "v": "yes"}',
    );
    let thrown: unknown;
    try {
      run(source);
    } catch (error) {
      thrown = error;
    }
    const leaked = ({} as Record<string, unknown>)["cwePolluted"];
    // Undo any damage before asserting, so one failure cannot poison the rest.
    Reflect.deleteProperty(Object.prototype, "cwePolluted");
    expect(leaked).toBe(undefined);
    expect(String(thrown)).toContain("Cannot call non-function");
  });

  it("CWE-913: a forged body cannot fetch a host constructor", () => {
    const source = forged(
      [
        [Op.LOAD_CONST, '"constructor"'],
        [Op.RETURN, "0"],
      ],
      "{}",
    );
    expect(() => run(source)).toThrow("Cannot call non-function");
  });

  it("CWE-913: a program cannot read or rewrite a real function's record", () => {
    const made = "def f():\n    return 1\n";
    for (const source of [
      `${made}x = f["code"]\n`,
      `${made}x = f["__type__"]\n`,
    ]) {
      expect(() => run(source)).toThrow("is not subscriptable");
    }
  });

  it("CWE-913: bytecode cannot store into a function record either", () => {
    it("CWE-248: a dict whose keys are toString and valueOf can still be printed", () => {
    const source = 'd = {"toString": 1, "valueOf": 2}\nl = [d]\nprint(d, l)\nx = str(l)\ny = "" + d\n';
    const result = run(source);
    expect(result.output).toEqual(["[object Object] [object Object]"]);
    expect(result.variables["x"]).toBe("[object Object]");
    expect(result.variables["y"]).toBe("[object Object]");
  });

  // The compiler does not emit subscript assignment yet, so build it by hand.
    const body: CodeObject = { instructions: [{ opcode: Op.RETURN }], constants: [], names: [] };
    const code = {
      instructions: [
        { opcode: Op.LOAD_CONST, operand: 0 },
        { opcode: Op.MAKE_FUNCTION, operand: 0 },
        { opcode: Op.LOAD_CONST, operand: 1 },
        { opcode: Op.LOAD_CONST, operand: 1 },
        { opcode: Op.STORE_SUBSCRIPT },
        { opcode: Op.HALT },
      ],
      constants: [body, "code"],
      names: [],
    } as unknown as CodeObject;
    expect(() => new StarlarkInterpreter().interpretBytecode(code)).toThrow("is not subscriptable");
  });

  it("CWE-913: real functions, also loaded ones, can still be called", () => {
    const interp = new StarlarkInterpreter({
      compileFn,
      fileResolver: { "//lib.star": "def one():\n    return 1\n" },
    });
    expect(interp.interpret('load("//lib.star", "one")\nx = one()\n').variables["x"]).toBe(1);
  });
});

describe("CWE-20 and CWE-129: instruction operands", () => {
  const execute = (opcode: number, operand: unknown) =>
    new StarlarkInterpreter({ fileResolver: {} }).interpretBytecode({
      instructions: [{ opcode, operand }, { opcode: Op.HALT }],
      constants: [1],
      names: ["x"],
    } as unknown as CodeObject);

  for (const name of ["LOAD_CONST", "LOAD_NAME", "STORE_NAME", "IMPORT_FROM", "LOAD_MODULE"] as const) {
    it(`CWE-129: ${name} takes only an index into its pool`, () => {
      for (const operand of ["constructor", "__proto__", "length", -1, 1, 0.5, undefined]) {
        expect(() => execute(Op[name], operand)).toThrow(`${name}: operand out of range`);
      }
    });
  }

  for (const name of ["LOAD_LOCAL", "STORE_LOCAL"] as const) {
    it(`CWE-129: ${name} takes only a slot number`, () => {
      for (const operand of ["constructor", "__proto__", -1, 0.5]) {
        expect(() => execute(Op[name], operand)).toThrow(`${name}: operand out of range`);
      }
    });
  }
});

describe("CWE-770: string growth", () => {
  it("CWE-770: refuses a repetition or concatenation past 10,000,000 characters", () => {
    for (const source of [
      'x = "a" * 10000001\n',
      'x = 100000000000 * "ab"\n',
      'x = "a" * 6000000\ny = x + x\n',
    ]) {
      expect(() => run(source)).toThrow("string is limited to 10000000 characters");
    }
  });

  it("CWE-20: a repeat count must be a whole number; a negative one is empty", () => {
    expect(() => run('x = "a" * 1.5\n')).toThrow("whole number");
    expect(run('x = "ab" * -1\ny = 2 * "ab"\n').variables).toEqual({ x: "", y: "abab" });
    expect(run('x = "" * 100000000000\n').variables["x"]).toBe("");
  });
});

describe("CWE-1321: subscripts reach only what the program stored", () => {
  const INHERITED = ["constructor", "__proto__", "toString", "hasOwnProperty", "valueOf"];

  it("CWE-1321: reading an inherited name from a dict or list is an error", () => {
    for (const name of INHERITED) {
      expect(() => run(`d = {}\nx = d["${name}"]\n`)).toThrow("key not found");
      expect(() => run(`l = []\nx = l["${name}"]\n`)).toThrow("list index out of range");
    }
    expect(() => run('l = [1]\nx = l["length"]\n')).toThrow("list index out of range");
    expect(() => run('s = "a"\nx = s["constructor"]\n')).toThrow("Cannot subscript string");
  });

  it("CWE-1321: the same names work as ordinary keys once the program stores them", () => {
    for (const name of INHERITED) {
      expect(run(`d = {"${name}": 7}\nx = d["${name}"]\n`).variables["x"]).toBe(7);
    }
  });

  it("CWE-248: a dict whose keys are toString and valueOf can still be printed", () => {
    const source = 'd = {"toString": 1, "valueOf": 2}\nl = [d]\nprint(d, l)\nx = str(l)\ny = "" + d\n';
    const result = run(source);
    expect(result.output).toEqual(["[object Object] [object Object]"]);
    expect(result.variables["x"]).toBe("[object Object]");
    expect(result.variables["y"]).toBe("[object Object]");
  });

  // The compiler does not emit subscript assignment yet, so build it by hand.
  const store = (container: number, key: unknown) =>
    new StarlarkInterpreter().interpretBytecode({
      instructions: [
        { opcode: container, operand: 0 },
        { opcode: Op.STORE_NAME, operand: 0 },
        { opcode: Op.LOAD_NAME, operand: 0 },
        { opcode: Op.LOAD_CONST, operand: 0 },
        { opcode: Op.LOAD_CONST, operand: 1 },
        { opcode: Op.STORE_SUBSCRIPT },
        { opcode: Op.HALT },
      ],
      constants: [key, "stored"],
      names: ["c"],
    } as unknown as CodeObject).variables["c"] as Record<string, unknown>;

  it("CWE-1321: storing under __proto__ makes an own entry and changes no prototype", () => {
    const dict = store(Op.BUILD_DICT, "__proto__");
    expect(Object.hasOwn(dict, "__proto__")).toBe(true);
    expect(Object.getPrototypeOf(dict)).toBe(Object.prototype);
    expect(({} as Record<string, unknown>)["stored"]).toBe(undefined);
  });

  it("CWE-129: storing into a list takes only an existing index", () => {
    for (const key of ["constructor", "__proto__", "length", 0, -1]) {
      expect(() => store(Op.BUILD_LIST, key)).toThrow("list index out of range");
    }
  });
});

describe("CWE-913: MAKE_FUNCTION takes only compiled code", () => {
  const body: CodeObject = { instructions: [{ opcode: Op.RETURN }], constants: [], names: [] };
  const execute = (instructions: { opcode: number; operand?: number }[], constants: unknown[]) =>
    new StarlarkInterpreter().interpretBytecode({
      instructions: [...instructions, { opcode: Op.HALT }],
      constants,
      names: ["f"],
    } as unknown as CodeObject);

  it("CWE-913: refuses a value the program built, however it is shaped", () => {
    // A dict {"instructions": "x"} built at run time, then made into a function.
    expect(() => execute(
      [
        { opcode: Op.LOAD_CONST, operand: 0 },
        { opcode: Op.LOAD_CONST, operand: 0 },
        { opcode: Op.BUILD_DICT, operand: 1 },
        { opcode: Op.MAKE_FUNCTION, operand: 0 },
      ],
      ["instructions"],
    )).toThrow("MAKE_FUNCTION: not a code object");
  });

  it("CWE-913: refuses a constant without instructions, and accepts compiled code", () => {
    const make = [{ opcode: Op.LOAD_CONST, operand: 0 }, { opcode: Op.MAKE_FUNCTION, operand: 0 }];
    for (const constant of ["text", 1, null, {}, { instructions: "no" }]) {
      expect(() => execute(make, [constant])).toThrow("MAKE_FUNCTION: not a code object");
    }
    expect(() => execute(make, [body])).not.toThrow();
  });

  for (const name of ["JUMP", "JUMP_IF_FALSE", "JUMP_IF_TRUE"] as const) {
    it(`CWE-129: ${name} takes only an instruction of its own code`, () => {
      for (const target of ["constructor", -1, 1.5, 99, undefined]) {
        expect(() => execute(
          [{ opcode: Op.LOAD_CONST, operand: 0 }, { opcode: Op[name], operand: target as number }],
          [name === "JUMP_IF_TRUE" ? 1 : 0],
        )).toThrow(`${name}:`);
      }
    });
  }

  it("CWE-913: a stray break or continue in a function does not compile", () => {
    for (const statement of ["break", "continue"]) {
      expect(() => run(`for a in b:\n    def f():\n        ${statement}\n`)).toThrow("outside of a for loop");
    }
  });
});

describe("CWE-770: text built from values is capped", () => {
  // Each list holds the one before it twice: tiny to build, 2^30 items to show.
  const doubled = `a = ["xxxxxxxxxx"]\n${"a = [a, a]\n".repeat(30)}`;
  const limit = "string is limited to 10000000 characters";

  it("CWE-770: str, print, + and dict keys stop at the string cap", () => {
    for (const use of ["x = str(a)", "print(a)", 'x = "" + a', "x = a + a", "x = {a: 1}"]) {
      expect(() => run(`${doubled}${use}\n`)).toThrow(limit);
    }
    expect(() => run('s = "x" * 6000000\nprint(s, s)\n')).toThrow(limit);
  });

  it("CWE-770: int() refuses a list, dict or None without reading it", () => {
    for (const use of ["x = int(a)", "x = int([a])", "x = int({})", "x = int(None)", "x = int()"]) {
      expect(() => run(`${doubled}${use}\n`)).toThrow("int() requires an int, bool, float or string");
    }
    expect(run('x = int("42")\ny = int(7)\nz = int(1 == 1)\n').variables).toEqual({ x: 42, y: 7, z: 1 });
  });

  it("CWE-770: building such a list is not an error, and short text is unchanged", () => {
    expect(() => run(doubled)).not.toThrow();
    expect(run('x = str([1, [None, 2], {}])\n').variables["x"]).toBe("1,,2,[object Object]");
  });
});

describe("CWE-843: a function is not a dict", () => {
  it("CWE-843: len() refuses a function and type() names it", () => {
    const made = "def f():\n    return 1\n";
    expect(() => run(`${made}x = len(f)\n`)).toThrow("len() requires a string, list, or dict");
    expect(run(`${made}x = type(f)\n`).variables["x"]).toBe("function");
  });
});
