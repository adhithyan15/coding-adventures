/**
 * CWE-703 / CWE-209 (host errors reaching a program) and CWE-674 (uncontrolled
 * recursion).
 *
 * A wrong argument must produce a Starlark ``VMTypeError``. A JavaScript
 * ``TypeError`` or ``RangeError`` is a host failure: an embedder that catches
 * ``VMError`` would miss it, and its text names host internals.
 *
 * Values are built directly, and no collaborator is spied on or patched.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import type { VMValue } from "@coding-adventures/virtual-machine";
import { VMError, VMTypeError } from "@coding-adventures/virtual-machine";

import {
  Op,
  StarlarkFunction,
  StarlarkIterator,
  createStarlarkVM,
  getAllBuiltins,
  starlarkRepr,
  starlarkValueRepr,
} from "../src/index.js";

type Kind =
  | "none" | "bool" | "int" | "float" | "string" | "list"
  | "dict" | "hooks" | "builtin" | "function" | "iterator" | "hostfn";

/** One value of every kind a program (or an embedder) can hand to a builtin. */
const VALUES: Record<Kind, () => unknown> = {
  none: () => null,
  bool: () => true,
  int: () => 2,
  float: () => 2.5,
  string: () => "12",
  list: () => [],
  dict: () => ({}),
  // A dict whose keys shadow JavaScript's conversion hooks.
  hooks: () => ({ valueOf: 1, toString: 1, map: 1, every: 1, some: 1, length: 1 }),
  builtin: () => ({ name: "len", implementation: getAllBuiltins()["len"] }),
  function: () => new StarlarkFunction({ instructions: [], constants: [], names: [] }),
  iterator: () => new StarlarkIterator([]),
  hostfn: () => () => 0,
};
const KINDS = Object.keys(VALUES) as Kind[];

/** Wording that only a JavaScript engine produces. */
const HOST_WORDING =
  /is not a function|is not iterable|Cannot convert|Cannot read|Invalid (array|string) length|call stack|implementation|CodeObject/;

/** Run ``call``; the only failure it may have is a Starlark one. */
function outcome(call: () => unknown): "ok" | "VMTypeError" | "VMError" {
  try {
    call();
    return "ok";
  } catch (error) {
    if (!(error instanceof VMError)) throw error;
    expect(error.message).not.toMatch(HOST_WORDING);
    return error instanceof VMTypeError ? "VMTypeError" : "VMError";
  }
}

const invoke = (fn: unknown, args: unknown[]) =>
  (fn as (...a: unknown[]) => unknown)(...args);

const ANY = KINDS;
const SEQUENCE: Kind[] = ["list", "string"];

/**
 * For each builtin: an argument list that is valid, and for each position the
 * kinds it accepts. Every other kind must be a ``VMTypeError``.
 */
const SIGNATURES: Record<string, { valid: unknown[]; accepts: Kind[][] }> = {
  type: { valid: [1], accepts: [ANY] },
  bool: { valid: [1], accepts: [ANY] },
  str: { valid: [1], accepts: [ANY] },
  repr: { valid: [1], accepts: [ANY] },
  print: { valid: [1], accepts: [ANY] },
  int: { valid: ["1", 10], accepts: [["bool", "int", "float", "string"], ["int"]] },
  float: { valid: [1], accepts: [["int", "float", "string"]] },
  len: { valid: [[]], accepts: [["list", "string", "dict", "hooks"]] },
  list: { valid: [[]], accepts: [SEQUENCE] },
  tuple: { valid: [[]], accepts: [SEQUENCE] },
  dict: { valid: [[]], accepts: [["list", "dict", "hooks"]] },
  range: { valid: [0, 3, 1], accepts: [["int"], ["int"], ["int"]] },
  sorted: { valid: [[], false], accepts: [SEQUENCE, ANY] },
  reversed: { valid: [[]], accepts: [SEQUENCE] },
  enumerate: { valid: [[], 0], accepts: [["list"], ["int"]] },
  zip: { valid: [[], []], accepts: [SEQUENCE, SEQUENCE] },
  min: { valid: [1, 2], accepts: [["bool", "int", "float", "string", "list"], ["bool", "int", "float", "string", "list"]] },
  max: { valid: [1, 2], accepts: [["bool", "int", "float", "string", "list"], ["bool", "int", "float", "string", "list"]] },
  abs: { valid: [1], accepts: [["int", "float"]] },
  all: { valid: [[]], accepts: [["list"]] },
  any: { valid: [[]], accepts: [["list"]] },
  hasattr: { valid: [{}, "a"], accepts: [ANY, ["string"]] },
  getattr: { valid: [{}, "a", 0], accepts: [ANY, ["string"], ANY] },
};

describe("CWE-703: every builtin against every wrong type", () => {
  const builtins = getAllBuiltins();

  it("CWE-703: every builtin has a signature here", () => {
    expect(Object.keys(SIGNATURES).sort()).toEqual(Object.keys(builtins).sort());
  });

  for (const [name, { valid, accepts }] of Object.entries(SIGNATURES)) {
    it(`CWE-703: ${name}() fails only with a Starlark error`, () => {
      accepts.forEach((accepted, position) => {
        for (const kind of KINDS) {
          const args = [...valid];
          args[position] = VALUES[kind]();
          const result = outcome(() => invoke(builtins[name], args));
          if (!accepted.includes(kind)) {
            expect(`${position}:${kind}:${result}`).toBe(`${position}:${kind}:VMTypeError`);
          }
        }
      });
    });

    it(`CWE-703: ${name}() with every single wrong-typed argument`, () => {
      for (const kind of KINDS) outcome(() => invoke(builtins[name], [VALUES[kind]()]));
    });
  }

  it("CWE-703: min() of one argument needs a list", () => {
    for (const fn of ["min", "max"]) {
      for (const kind of KINDS.filter((k) => k !== "list")) {
        expect(outcome(() => invoke(builtins[fn], [VALUES[kind]()]))).toBe("VMTypeError");
      }
    }
    expect(outcome(() => invoke(builtins["min"], [[{}, 1]]))).toBe("VMTypeError");
    expect(invoke(builtins["max"], [["a", "b"]])).toBe("b");
  });

  it("CWE-703: dict() refuses entries that are not pairs", () => {
    for (const entry of [5, null, "ab", [1], [1, 2, 3]]) {
      expect(outcome(() => invoke(builtins["dict"], [[entry]]))).toBe("VMTypeError");
    }
  });
});

describe("CWE-703: list and string methods against wrong types", () => {
  /** ``receiver.method(*args)`` through the VM. */
  function method(receiver: unknown, name: string, args: unknown[]) {
    const vm = createStarlarkVM();
    const constants = [receiver, ...args];
    vm.execute({
      instructions: [
        { opcode: Op.LOAD_CONST, operand: 0 },
        { opcode: Op.LOAD_ATTR, operand: 0 },
        ...args.map((_, i) => ({ opcode: Op.LOAD_CONST, operand: i + 1 })),
        { opcode: Op.CALL_FUNCTION, operand: args.length },
        { opcode: Op.HALT },
      ],
      constants,
      names: [name],
    } as never);
  }

  const cases: [string, () => unknown, unknown[], Kind[][]][] = [
    ["join", () => ",", [[]], [["list"]]],
    ["extend", () => [], [[]], [SEQUENCE]],
    ["insert", () => [], [0, 1], [["int"], ANY]],
    ["pop", () => [1, 2, 3], [0], [["int"]]],
  ];
  for (const [name, receiver, valid, accepts] of cases) {
    it(`CWE-703: ${name}() checks its argument types`, () => {
      accepts.forEach((accepted, position) => {
        for (const kind of KINDS) {
          const args = [...valid];
          args[position] = VALUES[kind]();
          const result = outcome(() => method(receiver(), name, args));
          if (!accepted.includes(kind)) {
            expect(`${position}:${kind}:${result}`).toBe(`${position}:${kind}:VMTypeError`);
          }
        }
      });
    });
  }

  it("CWE-703: join, extend and insert refuse missing arguments", () => {
    for (const [name, receiver] of [["join", ","], ["extend", []], ["insert", []]] as const) {
      expect(outcome(() => method(receiver, name, []))).toBe("VMTypeError");
    }
  });
});

describe("CWE-674: self-referential values", () => {
  function selfList(): unknown[] {
    const list: unknown[] = [1];
    list.push(list);
    return list;
  }
  function selfDict(): Record<string, unknown> {
    const dict: Record<string, unknown> = {};
    dict["me"] = dict;
    return dict;
  }
  const value = (v: unknown) => v as VMValue;

  it("CWE-674: repr of a list containing itself shows [...]", () => {
    expect(starlarkRepr(value(selfList()))).toBe("[1, [...]]");
    expect(starlarkValueRepr(value(selfList()))).toBe("[1, [...]]");
    expect(invoke(getAllBuiltins()["str"], [selfList()])).toBe("[1, [...]]");
    expect(invoke(getAllBuiltins()["repr"], [selfList()])).toBe("[1, [...]]");
  });

  it("CWE-674: repr of a dict containing itself shows {...}", () => {
    expect(starlarkRepr(value(selfDict()))).toBe('{"me": {...}}');
    expect(starlarkValueRepr(value([selfDict()]))).toBe('[{"me": {...}}]');
  });

  it("CWE-674: a value repeated, but not cyclic, is shown in full", () => {
    const inner = [1];
    expect(starlarkRepr(value([inner, inner]))).toBe("[[1], [1]]");
  });

  /** Run ``left <opcode> right`` and return the result. */
  function compare(left: unknown, right: unknown, opcode: number): unknown {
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

  it("CWE-674: == on cyclic lists and dicts terminates", () => {
    expect(compare(selfList(), selfList(), Op.CMP_EQ)).toBe(true);
    expect(compare(selfDict(), selfDict(), Op.CMP_EQ)).toBe(true);
    const other = selfList();
    other[0] = 2;
    expect(compare(selfList(), other, Op.CMP_NE)).toBe(true);
    expect(compare(selfList(), [selfList()], Op.CMP_IN)).toBe(true);
  });

  it("CWE-674: a program that appends a list to itself can print and compare it", () => {
    const vm = createStarlarkVM();
    vm.execute({
      instructions: [
        { opcode: Op.BUILD_LIST, operand: 0 },
        { opcode: Op.STORE_NAME, operand: 0 },
        { opcode: Op.LOAD_NAME, operand: 0 },
        { opcode: Op.LOAD_ATTR, operand: 1 },
        { opcode: Op.LOAD_NAME, operand: 0 },
        { opcode: Op.CALL_FUNCTION, operand: 1 },
        { opcode: Op.POP },
        { opcode: Op.LOAD_NAME, operand: 0 },
        { opcode: Op.PRINT },
        { opcode: Op.LOAD_NAME, operand: 2 },
        { opcode: Op.LOAD_NAME, operand: 0 },
        { opcode: Op.CALL_FUNCTION, operand: 1 },
        { opcode: Op.POP },
        { opcode: Op.LOAD_NAME, operand: 0 },
        { opcode: Op.LOAD_NAME, operand: 0 },
        { opcode: Op.CMP_EQ },
        { opcode: Op.STORE_NAME, operand: 3 },
        { opcode: Op.HALT },
      ],
      constants: [],
      names: ["l", "append", "print", "same"],
    } as never);
    expect(vm.output).toEqual(["[[...]]", "[...]"]);
    expect(vm.variables["same"]).toBe(true);
  });
});
