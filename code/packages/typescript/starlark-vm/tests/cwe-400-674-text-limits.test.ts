/**
 * CWE-674 (uncontrolled recursion) and CWE-400 (uncontrolled resource
 * consumption) in the code that walks values: ``str``, ``repr``, ``print``,
 * ``%``, ``format``, ``join``, ordering and ``==``.
 *
 * A program can nest a list thousands of levels deep, or double it twenty
 * times by reference so that its text is exponentially longer than the value.
 * Both must end in a ``VMError``, not in a host ``RangeError`` or a huge
 * allocation.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import type { VMValue } from "@coding-adventures/virtual-machine";
import { VMError } from "@coding-adventures/virtual-machine";

import {
  MAX_TEXT_LENGTH,
  MAX_VALUE_DEPTH,
  Op,
  createStarlarkVM,
  getAllBuiltins,
  starlarkRepr,
  starlarkValueRepr,
} from "../src/index.js";

/** A list, or dict, nested ``levels`` deep. */
function nested(levels: number, wrap: (inner: unknown) => unknown): unknown {
  let value = wrap(1);
  for (let i = 1; i < levels; i++) value = wrap(value);
  return value;
}
const inList = (inner: unknown) => [inner];
const inDict = (inner: unknown) => ({ k: inner });

/** Each level refers to the one below twice: tiny value, 2^levels of text. */
const doubled = (levels: number) => nested(levels, (inner) => [inner, inner]);

/** Run ``left <opcode> right`` and return the result. */
function binary(left: unknown, right: unknown, opcode: number): unknown {
  const vm = createStarlarkVM();
  vm.execute({
    instructions: [
      { opcode: Op.LOAD_CONST, operand: 0 },
      { opcode: Op.LOAD_CONST, operand: 1 },
      { opcode },
      { opcode: Op.STORE_NAME, operand: 0 },
      { opcode: Op.HALT },
    ],
    constants: [left, right],
    names: ["out"],
  } as never);
  return vm.variables["out"];
}

/** ``receiver.name(*args)``. */
function method(receiver: unknown, name: string, ...args: unknown[]): void {
  createStarlarkVM().execute({
    instructions: [
      { opcode: Op.LOAD_CONST, operand: 0 },
      { opcode: Op.LOAD_ATTR, operand: 0 },
      ...args.map((_, i) => ({ opcode: Op.LOAD_CONST, operand: i + 1 })),
      { opcode: Op.CALL_FUNCTION, operand: args.length },
      { opcode: Op.HALT },
    ],
    constants: [receiver, ...args],
    names: [name],
  } as never);
}

const builtin = (name: string, ...args: unknown[]) =>
  (getAllBuiltins()[name] as (...a: unknown[]) => unknown)(...args);

/** Every way a program can turn a value into text. */
const TEXT_PATHS: [string, (value: unknown) => unknown][] = [
  ["print opcode", (v) => starlarkRepr(v as VMValue)],
  ["repr", (v) => starlarkValueRepr(v as VMValue)],
  ["str()", (v) => builtin("str", v)],
  ["%", (v) => binary("%s", [v], Op.MOD)],
  ["format()", (v) => method("{}", "format", v)],
  ["join()", (v) => method(",", "join", [v])],
  ["ordering", (v) => binary(v, v, Op.CMP_LT)],
  [
    "print()",
    (v) => {
      const vm = createStarlarkVM();
      vm.getBuiltin("print")!.implementation(v as never);
    },
  ],
];

describe("CWE-674: values nested too deeply", () => {
  for (const [label, render] of TEXT_PATHS) {
    for (const [kind, wrap] of [["list", inList], ["dict", inDict]] as const) {
      it(`CWE-674: ${label} of a ${kind} 20000 deep is a VM error`, () => {
        expect(() => render(nested(20_000, wrap))).toThrow(VMError);
      });
    }
  }

  for (const [kind, wrap] of [["list", inList], ["dict", inDict]] as const) {
    it(`CWE-674: == on a ${kind} 20000 deep is a VM error`, () => {
      expect(() =>
        binary(nested(20_000, wrap), nested(20_000, wrap), Op.CMP_EQ),
      ).toThrow(VMError);
    });
  }

  it("CWE-674: the depth limit itself is allowed", () => {
    const value = nested(MAX_VALUE_DEPTH, inList) as VMValue;
    expect(starlarkValueRepr(value)).toContain("[1]");
    expect(binary(value, nested(MAX_VALUE_DEPTH, inList), Op.CMP_EQ)).toBe(true);
    expect(() => starlarkValueRepr(inList(value) as VMValue)).toThrow(VMError);
  });
});

describe("CWE-400: text that expands without bound", () => {
  for (const [label, render] of TEXT_PATHS) {
    it(`CWE-400: ${label} of a list doubled 40 times is a VM error`, () => {
      expect(() => render(doubled(40))).toThrow(VMError);
    });
  }

  it("CWE-400: many references to one large value are refused", () => {
    const big = "x".repeat(MAX_TEXT_LENGTH / 2);
    const many = Array.from({ length: 10_000 }, () => big);
    expect(() => starlarkValueRepr(many as unknown as VMValue)).toThrow(VMError);
    expect(() => method(",", "join", many)).toThrow(VMError);
    expect(() => method(big, "join", many)).toThrow(VMError);
    expect(() => method("{}{}{}{}", "format", big, big, big, big)).toThrow(VMError);
  });

  it("CWE-400: a string by itself is not limited", () => {
    const big = "x".repeat(MAX_TEXT_LENGTH + 1);
    expect(starlarkRepr(big as unknown as VMValue)).toBe(big);
    expect(builtin("str", big)).toBe(big);
  });

  it("CWE-400: == on doubled lists finishes", () => {
    expect(binary(doubled(40), doubled(40), Op.CMP_EQ)).toBe(true);
  });
});
