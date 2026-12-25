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
