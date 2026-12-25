/**
 * CWE-20 (improper input validation) and CWE-209 (error messages that reveal
 * host details).
 *
 * A method called with the wrong number of arguments used to see
 * ``undefined``, store it, or turn it into the text "undefined". Error text
 * and ``str()`` used JavaScript's words for values. A program should see only
 * Starlark ones.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { VMError, VMTypeError } from "@coding-adventures/virtual-machine";

import { Op, createStarlarkVM } from "../src/index.js";

/** Run instructions over a constant pool and return the finished VM. */
function run(
  instructions: { opcode: number; operand?: number }[],
  constants: unknown[] = [],
  names: string[] = [],
) {
  const vm = createStarlarkVM();
  vm.execute({
    instructions: [...instructions, { opcode: Op.HALT }],
    constants,
    names,
  } as never);
  return vm;
}

const load = (operand: number) => ({ opcode: Op.LOAD_CONST, operand });

/** ``receiver.name(*args)``, leaving the result in ``out``. */
function method(receiver: unknown, name: string, args: unknown[]) {
  return run(
    [
      load(0),
      { opcode: Op.LOAD_ATTR, operand: 0 },
      ...args.map((_, i) => load(i + 1)),
      { opcode: Op.CALL_FUNCTION, operand: args.length },
      { opcode: Op.STORE_NAME, operand: 1 },
    ],
    [receiver, ...args],
    [name, "out"],
  ).variables["out"];
}

/** The message of the VM error that ``call`` raises. */
function messageOf(call: () => unknown): string {
  try {
    call();
  } catch (error) {
    if (error instanceof VMError) return error.message;
    throw error;
  }
  return "(no error)";
}

// [name, smallest valid argument list, largest accepted count or null if any]
type Method = [string, unknown[], number | null];

const STRING_METHODS: Method[] = [
  ["upper", [], 0],
  ["lower", [], 0],
  ["strip", [], 0],
  ["lstrip", [], 0],
  ["rstrip", [], 0],
  ["startswith", ["a"], 1],
  ["endswith", ["a"], 1],
  ["split", [], 1],
  ["join", [[]], 1],
  ["replace", ["a", "b"], 2],
  ["find", ["a"], 1],
  ["count", ["a"], 1],
  ["format", [], null],
  ["title", [], 0],
  ["capitalize", [], 0],
  ["isdigit", [], 0],
  ["isalpha", [], 0],
];
const LIST_METHODS: Method[] = [
  ["append", [1], 1],
  ["extend", [[]], 1],
  ["insert", [0, 1], 2],
  ["pop", [], 1],
  ["remove", [1], 1],
  ["index", [1], 1],
  ["clear", [], 0],
];
const DICT_METHODS: Method[] = [
  ["keys", [], 0],
  ["values", [], 0],
  ["items", [], 0],
  ["get", ["k"], 2],
  ["pop", ["k", 0], 2],
  ["update", [{}], 1],
  ["setdefault", ["k"], 2],
];

describe("CWE-20: every method checks its argument count", () => {
  const kinds: [string, () => unknown, Method[]][] = [
    ["string", () => "abc", STRING_METHODS],
    ["list", () => [1], LIST_METHODS],
    ["dict", () => ({}), DICT_METHODS],
  ];
  for (const [kind, receiver, methods] of kinds) {
    for (const [name, valid, max] of methods) {
      it(`CWE-20: ${kind}.${name}() refuses a wrong argument count`, () => {
        // The smallest valid call works.
        expect(messageOf(() => method(receiver(), name, valid))).toBe("(no error)");
        // One argument fewer than any call that is allowed.
        const fewest = name === "pop" && kind === "dict" ? 1 : valid.length;
        if (fewest > 0) {
          const tooFew = valid.slice(0, fewest - 1);
          expect(() => method(receiver(), name, tooFew)).toThrow(VMTypeError);
        }
        if (max !== null) {
          const tooMany = Array.from({ length: max + 1 }, (_, i) => valid[i] ?? 0);
          expect(messageOf(() => method(receiver(), name, tooMany))).toMatch(
            /takes .* argument/,
          );
          expect(() => method(receiver(), name, tooMany)).toThrow(VMTypeError);
        }
      });
    }
  }

  it("CWE-20: append() with no argument stores nothing", () => {
    const list: unknown[] = [];
    expect(() => method(list, "append", [])).toThrow(VMTypeError);
    expect(list).toEqual([]);
  });

  it("CWE-20: format() needs a value for every {}", () => {
    expect(() => method("{} {}", "format", [1])).toThrow(VMTypeError);
    expect(method("{}", "format", [1, 2])).toBe("1");
  });
});

describe("CWE-209: text a program sees uses Starlark's words", () => {
  it("CWE-209: remove() and index() show the missing value as Starlark", () => {
    for (const name of ["remove", "index"]) {
      expect(messageOf(() => method([], name, [{}]))).toBe("{} not in list");
      expect(messageOf(() => method([], name, ["a"]))).toBe('"a" not in list');
      expect(messageOf(() => method([], name, [null]))).toBe("None not in list");
    }
  });

  it("CWE-209: str(), print() and %s show a dict's entries", () => {
    const vm = run(
      [
        { opcode: Op.LOAD_NAME, operand: 0 },
        load(0),
        { opcode: Op.CALL_FUNCTION, operand: 1 },
        { opcode: Op.STORE_NAME, operand: 2 },
        { opcode: Op.LOAD_NAME, operand: 1 },
        load(0),
        { opcode: Op.CALL_FUNCTION, operand: 1 },
        { opcode: Op.POP },
        load(1),
        load(0),
        { opcode: Op.MOD },
        { opcode: Op.STORE_NAME, operand: 3 },
      ],
      [{ a: 1 }, "%s"],
      ["str", "print", "s", "m"],
    );
    expect(vm.variables["s"]).toBe('{"a": 1}');
    expect(vm.output).toEqual(['{"a": 1}']);
    expect(vm.variables["m"]).toBe('{"a": 1}');
  });

  const binary: [string, number, unknown, unknown, string][] = [
    ["ADD", Op.ADD, 1, "a", "Cannot add int and string"],
    ["SUB", Op.SUB, "a", 1, "Cannot subtract int from string"],
    ["MUL", Op.MUL, null, {}, "Cannot multiply NoneType and dict"],
    ["DIV", Op.DIV, [], 1.5, "Cannot divide list by float"],
    ["FLOOR_DIV", Op.FLOOR_DIV, true, 1, "Cannot floor-divide bool by int"],
    ["MOD", Op.MOD, 1, null, "Cannot compute int % NoneType"],
    ["POWER", Op.POWER, {}, 1, "Cannot compute dict ** int"],
    ["BIT_AND", Op.BIT_AND, 1.5, 1, "Cannot bitwise AND float and int"],
    ["BIT_OR", Op.BIT_OR, true, 1, "Cannot bitwise OR bool and int"],
    ["BIT_XOR", Op.BIT_XOR, null, 1, "Cannot bitwise XOR NoneType and int"],
    ["LSHIFT", Op.LSHIFT, [], 1, "Cannot left-shift list by int"],
    ["RSHIFT", Op.RSHIFT, {}, 1, "Cannot right-shift dict by int"],
    ["CMP_IN", Op.CMP_IN, 1, null, "'int' in 'NoneType' is not supported"],
    ["LOAD_SUBSCRIPT", Op.LOAD_SUBSCRIPT, null, 0, "Cannot subscript NoneType"],
    ["index", Op.LOAD_SUBSCRIPT, [], true, "Index must be an integer, not bool"],
  ];
  for (const [label, opcode, left, right, expected] of binary) {
    it(`CWE-209: ${label} names Starlark types`, () => {
      expect(messageOf(() => run([load(0), load(1), { opcode }], [left, right]))).toBe(
        expected,
      );
    });
  }

  const unary: [string, number, unknown, string][] = [
    ["NEGATE", Op.NEGATE, null, "Cannot negate NoneType"],
    ["BIT_NOT", Op.BIT_NOT, true, "Cannot bitwise NOT bool"],
    ["GET_ITER", Op.GET_ITER, null, "'NoneType' is not iterable"],
    ["CALL", Op.CALL_FUNCTION, true, "'bool' object is not callable"],
    ["UNPACK", Op.UNPACK_SEQUENCE, null, "Cannot unpack NoneType"],
    ["SLICE", Op.LOAD_SLICE, null, "Cannot slice NoneType"],
  ];
  for (const [label, opcode, value, expected] of unary) {
    it(`CWE-209: ${label} names Starlark types`, () => {
      expect(messageOf(() => run([load(0), { opcode }], [value]))).toBe(expected);
    });
  }

  it("CWE-209: other messages name Starlark types", () => {
    expect(
      messageOf(() => run([load(0), { opcode: Op.LOAD_ATTR, operand: 0 }], [null], ["x"])),
    ).toBe("'NoneType' has no attribute 'x'");
    expect(
      messageOf(() => run([load(0), load(1), { opcode: Op.LIST_APPEND }], [null, 1])),
    ).toBe("LIST_APPEND requires a list, got NoneType");
    expect(
      messageOf(() => run([load(0), load(0), load(0), { opcode: Op.DICT_SET }], [null])),
    ).toBe("DICT_SET requires a dict, got NoneType");
    expect(
      messageOf(() =>
        run([load(0), load(0), load(0), { opcode: Op.STORE_SUBSCRIPT }], [null]),
      ),
    ).toBe("Cannot store subscript on NoneType");
    expect(
      messageOf(() =>
        run([load(0), load(1), { opcode: Op.CALL_FUNCTION_KW, operand: 0 }], [true, []]),
      ),
    ).toBe("'bool' object is not callable");
  });
});

describe("CWE-20: MAKE_FUNCTION accepts only compiled code", () => {
  for (const value of [null, 5, true, {}, [], { instructions: [] }]) {
    it(`CWE-20: ${JSON.stringify(value)} is not a function body`, () => {
      expect(() =>
        run([load(0), { opcode: Op.MAKE_FUNCTION, operand: 0 }], [value]),
      ).toThrow(VMError);
    });
  }

  it("CWE-20: calling a function without a compiled body is a VM error", () => {
    // What the compiler emits for ``def f(a)``: names, then body, then flags.
    const body = { instructions: [], constants: [], names: [] };
    const define = [load(0), load(1), { opcode: Op.MAKE_FUNCTION, operand: 0x08 }];
    // Defining it still works, as before.
    expect(() => run(define, ["a", body])).not.toThrow();
    expect(() =>
      run([...define, { opcode: Op.CALL_FUNCTION, operand: 0 }], ["a", body]),
    ).toThrow(VMError);
  });
});
