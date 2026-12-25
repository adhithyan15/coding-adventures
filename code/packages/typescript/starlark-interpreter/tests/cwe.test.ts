/**
 * Hostile input, by CWE class.
 *
 * A Starlark file is somebody else's program. Each block below plays an attack
 * that such a program (or the thing that serves it) can mount on the host, and
 * pins down that the interpreter refuses it with an ordinary error.
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import type { CodeObject } from "@coding-adventures/virtual-machine";
import { Op, StarlarkInterpreter, createMiniStarlarkVM, type CompileFn } from "../src/index.js";

/** `load("<module>", "<symbol>")`. */
const loads = (module: string, symbol: string): CodeObject => ({
  instructions: [
    { opcode: Op.LOAD_MODULE, operand: 0 },
    { opcode: Op.IMPORT_FROM, operand: 1 },
    { opcode: Op.STORE_NAME, operand: 1 },
    { opcode: Op.POP },
    { opcode: Op.HALT },
  ],
  constants: [],
  names: [module, symbol],
});

const assigns = (name: string, value: number): CodeObject => ({
  instructions: [
    { opcode: Op.LOAD_CONST, operand: 0 },
    { opcode: Op.STORE_NAME, operand: 0 },
    { opcode: Op.HALT },
  ],
  constants: [value],
  names: [name],
});

// A toy compiler: "load <module> <symbol>" or "x = 1".
const compileFn: CompileFn = (source) => {
  const [word, module, symbol] = source.trim().split(" ");
  return word === "load" ? loads(module!, symbol!) : assigns("x", 1);
};

const interpreter = (files: Record<string, string>) =>
  new StarlarkInterpreter({ compileFn, fileResolver: files });

describe("CWE-674: load() recursion", () => {
  it("CWE-674: refuses a file that loads itself", () => {
    expect(() => interpreter({ a: "load a x" }).interpret("load a x")).toThrow("load() cycle: a -> a");
  });

  it("CWE-674: refuses a longer load cycle, and recovers afterwards", () => {
    const files: Record<string, string> = { a: "load b x", b: "load a x" };
    const interp = interpreter(files);
    expect(() => interp.interpret("load a x")).toThrow("load() cycle: a -> b -> a");
    files.b = "x = 1";
    expect(interp.interpret("load a x").variables["x"]).toBe(1);
  });

  it("CWE-674: refuses a chain of loads deeper than the recursion limit", () => {
    const files: Record<string, string> = {};
    for (let i = 0; i < 5000; i += 1) files[`m${i}`] = `load m${i + 1} x`;
    files["m5000"] = "x = 1";
    expect(() => interpreter(files).interpret("load m0 x")).toThrow("load() nested deeper than 200");
  });
});

describe("CWE-1321 and CWE-20: names that exist on every JavaScript object", () => {
  for (const name of ["toString", "constructor", "__proto__", "hasOwnProperty"]) {
    it(`CWE-20: a dict resolver has no file called ${name}`, () => {
      expect(() => interpreter({}).interpret(`load ${name} x`)).toThrow("file not found in resolver");
    });

    it(`CWE-1321: a module does not export an inherited ${name}`, () => {
      expect(() => interpreter({ m: "x = 1" }).interpret(`load m ${name}`)).toThrow(
        `symbol '${name}' not found in module`,
      );
    });
  }
});

describe("CWE-770 and CWE-190: range()", () => {
  const range = (...args: unknown[]) => createMiniStarlarkVM().getBuiltin("range")!.implementation(...(args as never[]));

  it("CWE-770: refuses a range too large to build, without building it", () => {
    for (const args of [[1e11], [0, 10_000_001], [1e12, 0, -1], [0, Number.MAX_SAFE_INTEGER]]) {
      expect(() => range(...args)).toThrow("range() is limited to 10000000 elements");
    }
  });

  it("CWE-20: refuses arguments that are not exact integers, and a zero step", () => {
    for (const args of [["9"], [1.5], [NaN], [0, Infinity], [0, 5, "1"], [2 ** 53], []]) {
      expect(() => range(...args)).toThrow("range()");
    }
    expect(() => range(0, 5, 0)).toThrow("step must not be zero");
  });

  it("CWE-770: still builds ordinary ranges", () => {
    expect(range(3)).toEqual([0, 1, 2]);
    expect(range(3, 0, -1)).toEqual([3, 2, 1]);
    expect(range(3, 3)).toEqual([]);
  });
});

describe("CWE-703: interpretFile() with a faulty source reader", () => {
  const interp = new StarlarkInterpreter({ compileFn });

  it("reads through the reader it is given, and supplies the final newline", () => {
    const asked: string[] = [];
    const result = interp.interpretFile("a.star", { readText: (path) => (asked.push(path), "x = 1") });
    expect(result.variables["x"]).toBe(1);
    expect(asked).toEqual(["a.star"]);
  });

  it("CWE-703: passes a failing read on to the caller", () => {
    const failing = {
      readText: (): string => {
        throw new Error("EIO: i/o error");
      },
    };
    expect(() => interp.interpretFile("a.star", failing)).toThrow("EIO");
  });

  it("CWE-20: refuses a reader that returns something other than text", () => {
    expect(() => interp.interpretFile("a.star", { readText: () => undefined as never })).toThrow("not text");
  });
});

/** Run bytecode directly: the shapes a compiled program can produce. */
const run = (instructions: CodeObject["instructions"], constants: unknown[] = [], names: string[] = []) =>
  new StarlarkInterpreter().interpretBytecode({
    instructions: [...instructions, { opcode: Op.HALT }],
    constants: constants as CodeObject["constants"],
    names,
  });
const push = (operand: number) => ({ opcode: Op.LOAD_CONST, operand });
const store = (operand: number) => ({ opcode: Op.STORE_NAME, operand });

describe("CWE-1321 and CWE-94: the program cannot reach the host", () => {
  for (const name of ["constructor", "__proto__", "toString", "eval", "process", "require", "globalThis"]) {
    it(`CWE-94: ${name} is an undefined name`, () => {
      expect(() => run([{ opcode: Op.LOAD_NAME, operand: 0 }], [], [name])).toThrow(`Undefined variable: ${name}`);
    });
  }

  it("CWE-1321: a variable called __proto__ is just a variable", () => {
    const result = run([push(0), store(0)], [7], ["__proto__"]);
    expect(Object.hasOwn(result.variables, "__proto__")).toBe(true);
  });

  it("CWE-1321: a dict has no constructor or __proto__ until the program stores one", () => {
    for (const key of ["constructor", "__proto__", "toString"]) {
      expect(() => run([{ opcode: Op.BUILD_DICT, operand: 0 }, push(0), { opcode: Op.LOAD_SUBSCRIPT }], [key])).toThrow(
        `key not found: ${key}`,
      );
      const stored = run(
        [push(0), push(1), { opcode: Op.BUILD_DICT, operand: 1 }, push(0), { opcode: Op.LOAD_SUBSCRIPT }, store(0)],
        [key, 5],
        ["x"],
      );
      expect(stored.variables["x"]).toBe(5);
    }
  });

  it("CWE-1321: storing __proto__ into a dict leaves its prototype alone", () => {
    const result = run(
      [
        { opcode: Op.BUILD_DICT, operand: 0 },
        store(0),
        { opcode: Op.LOAD_NAME, operand: 0 },
        push(0),
        push(1),
        { opcode: Op.STORE_SUBSCRIPT },
      ],
      ["__proto__", 5],
      ["d"],
    );
    expect(Object.getPrototypeOf(result.variables["d"])).toBe(Object.prototype);
  });

  it("CWE-20: a list is indexed only by the position of an existing element", () => {
    for (const key of ["constructor", "length", -1, 1, 0.5, 1e9]) {
      const list = [push(0), { opcode: Op.BUILD_LIST, operand: 1 }];
      expect(() => run([...list, push(1), { opcode: Op.LOAD_SUBSCRIPT }], [1, key])).toThrow("list index out of range");
      expect(() => run([...list, push(1), push(0), { opcode: Op.STORE_SUBSCRIPT }], [1, key])).toThrow(
        "list index out of range",
      );
    }
  });
});

describe("CWE-674: recursive functions", () => {
  it("CWE-674: stops a function that calls itself for ever", () => {
    // def f(): f()
    //
    // f()
    const body: CodeObject = {
      instructions: [
        { opcode: Op.LOAD_NAME, operand: 0 },
        { opcode: Op.CALL_FUNCTION, operand: 0 },
        { opcode: Op.RETURN },
      ],
      constants: [],
      names: ["f"],
    };
    expect(() =>
      run(
        [push(0), { opcode: Op.MAKE_FUNCTION, operand: 0 }, store(0), { opcode: Op.LOAD_NAME, operand: 0 }, { opcode: Op.CALL_FUNCTION, operand: 0 }],
        [body],
        ["f"],
      ),
    ).toThrow(/recursion/i);
  });
});
