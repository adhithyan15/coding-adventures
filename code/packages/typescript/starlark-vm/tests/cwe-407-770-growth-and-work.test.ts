/**
 * CWE-770 (allocation without limits) and CWE-407 (inefficient algorithmic
 * complexity) in single instructions.
 *
 * - **Growth.** ``"a" * 10**9``, ``+``, ``replace`` and ``range`` can ask for
 *   gigabytes at once. The size of the result must be checked first, and the
 *   refusal must be a ``VMError``, never a host ``RangeError``.
 * - **Work.** A list of one item prints no comma, so a walk that charges only
 *   for text visits ``[[[""]]]``, doubled by reference, a billion times before
 *   it is refused. The same shape hurts ``==``, ``in``, ``min`` and keys.
 *
 * Every case runs under {@link guarded}, so that a regression fails in seconds
 * instead of hanging the suite.
 */

import { runInNewContext } from "node:vm";
import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { VMError } from "@coding-adventures/virtual-machine";

import {
  MAX_LIST_LENGTH,
  MAX_TEXT_LENGTH,
  Op,
  createStarlarkVM,
  getAllBuiltins,
} from "../src/index.js";

/**
 * Run ``work``, interrupting it after a few seconds. A test-level timeout
 * cannot stop a synchronous loop; the V8 watchdog behind ``node:vm`` can.
 */
function guarded<T>(work: () => T): T {
  return runInNewContext("work()", { work }, { timeout: 5_000 }) as T;
}

/** Expect ``work`` to be refused with a ``VMError`` naming ``limit``. */
function refused(work: () => unknown, limit: RegExp): void {
  let error: unknown;
  try {
    guarded(work);
  } catch (caught) {
    error = caught;
  }
  expect(error).toBeInstanceOf(VMError);
  expect((error as Error).message).toMatch(limit);
}

const TEXT = /text is longer/;
const LIST = /list is longer/;
const STEPS = /comparison takes/;

/** Run instructions over some constants and return the variable ``out``. */
function run(
  constants: unknown[],
  instructions: { opcode: number; operand?: number }[],
  names: string[] = ["out"],
): unknown {
  const vm = createStarlarkVM();
  vm.execute({ instructions, constants, names } as never);
  return vm.variables["out"];
}

/** ``left <opcode> right``. */
const binary = (left: unknown, right: unknown, opcode: number) =>
  run(
    [left, right],
    [
      { opcode: Op.LOAD_CONST, operand: 0 },
      { opcode: Op.LOAD_CONST, operand: 1 },
      { opcode },
      { opcode: Op.STORE_NAME, operand: 0 },
      { opcode: Op.HALT },
    ],
  );

/** ``receiver.name(*args)``. */
const method = (receiver: unknown, name: string, ...args: unknown[]) =>
  run(
    [receiver, ...args],
    [
      { opcode: Op.LOAD_CONST, operand: 0 },
      { opcode: Op.LOAD_ATTR, operand: 1 },
      ...args.map((_, i) => ({ opcode: Op.LOAD_CONST, operand: i + 1 })),
      { opcode: Op.CALL_FUNCTION, operand: args.length },
      { opcode: Op.STORE_NAME, operand: 0 },
      { opcode: Op.HALT },
    ],
    ["out", name],
  );

const builtin = (name: string, ...args: unknown[]) =>
  (getAllBuiltins()[name] as (...a: unknown[]) => unknown)(...args);

const print = (...args: unknown[]) =>
  createStarlarkVM().getBuiltin("print")!.implementation(...(args as never[]));

/**
 * ``bottom`` inside 970 one-item lists, then doubled 20 times by reference:
 * about a thousand objects, a million paths, a billion visits.
 */
function chain(bottom: unknown, links = 970, doublings = 20): unknown {
  let value: unknown = [bottom];
  for (let i = 0; i < links; i++) value = [value];
  for (let i = 0; i < doublings; i++) value = [value, value];
  return value;
}

const many = (value: unknown, count: number) =>
  Array.from({ length: count }, () => value);

describe("CWE-407: walks cost something at every node", () => {
  const paths: [string, (value: unknown) => unknown][] = [
    ["print()", (v) => print(v)],
    ["a dict key", (v) => builtin("dict", [[v, 1]])],
    ["join()", (v) => method(",", "join", [v])],
    ["ordering", (v) => binary(v, v, Op.CMP_LT)],
  ];
  for (const bottom of ["", []] as const) {
    for (const [label, walk] of paths) {
      it(`CWE-407: ${label} of chains around ${JSON.stringify(bottom)} is refused quickly`, () => {
        refused(() => walk(chain(bottom)), TEXT);
      });
    }
  }

  // Each item alone is within the limit and renders as nothing: the walk has
  // to be shared by the whole operation.
  const costly = chain([], 900, 9);
  const operations: [string, () => unknown][] = [
    ["join()", () => method("", "join", many(costly, 100_000))],
    ["print()", () => print(...many(costly, 100))],
    ["%", () => binary("%s".repeat(100), many(costly, 100), Op.MOD)],
    ["format()", () => method("{}".repeat(100), "format", ...many(costly, 100))],
    ["min()", () => builtin("min", many(costly, 100_000))],
    ["max()", () => builtin("max", many(costly, 100_000))],
    ["dict()", () => builtin("dict", many([costly, 1], 100_000))],
  ];
  for (const [label, operation] of operations) {
    it(`CWE-407: ${label} over many costly values shares one limit`, () => {
      refused(operation, TEXT);
    });
  }

  it("CWE-407: == over many different pairs of lists is refused", () => {
    // 100 lists against 99: every alignment is a new pair to compare.
    const lists = (n: number) => Array.from({ length: n }, () => new Array(10_000).fill(0));
    const left = lists(100);
    const right = lists(99);
    const cycle = (of: unknown[]) =>
      Array.from({ length: 99_000 }, (_, i) => of[i % of.length]);
    refused(() => binary(cycle(left), cycle(right), Op.CMP_EQ), STEPS);
  });

  // Equal-length strings that differ only at the end are read to the end.
  const s = "a".repeat(MAX_TEXT_LENGTH - 1) + "b";
  const t = "a".repeat(MAX_TEXT_LENGTH - 1) + "c";
  const strings: [string, () => unknown][] = [
    ["in", () => binary(t, many(s, 100_000), Op.CMP_IN)],
    ["==", () => binary(many(s, 100_000), many(`${s.slice(0, -1)}b`, 100_000), Op.CMP_EQ)],
    ["index()", () => method(many(s, 100_000), "index", t)],
    ["remove()", () => method(many(s, 100_000), "remove", t)],
    ["sorted()", () => builtin("sorted", many(s, 100_000))],
    ["min()", () => builtin("min", many(s, 100_000))],
  ];
  for (const [label, operation] of strings) {
    it(`CWE-407: ${label} over many long strings is refused`, () => {
      refused(operation, STEPS);
    });
  }

  it("CWE-407: ordinary comparisons of the longest lists still work", () => {
    const list = () => new Array(MAX_LIST_LENGTH).fill("item");
    expect(guarded(() => binary(list(), list(), Op.CMP_EQ))).toBe(true);
    expect(guarded(() => binary("x", list(), Op.CMP_IN))).toBe(false);
    expect(guarded(() => method([1, 2, 3], "index", 3))).toBe(2);
  });
});

describe("CWE-770: nothing is built over the limit", () => {
  const half = "a".repeat(MAX_TEXT_LENGTH / 2);
  const long = "a".repeat(40_000);
  const halfList = () => new Array(MAX_LIST_LENGTH / 2).fill(0);
  const full = () => new Array(MAX_LIST_LENGTH).fill(0);

  const text: [string, () => unknown][] = [
    ["replace of 40k by 40k", () => method(long, "replace", "a", long)],
    ["replace of the empty string", () => method(long, "replace", "", long)],
    ["string * int", () => binary("a", 1_000_000_000, Op.MUL)],
    ["int * string", () => binary(1_000_000_000, "a", Op.MUL)],
    ["string + string", () => binary(half, `${half}a`, Op.ADD)],
    ["upper()", () => method("ß".repeat(MAX_TEXT_LENGTH / 2 + 1), "upper")],
    ["% with a long template", () => binary(`${half}%s`, `${half}a`, Op.MOD)],
    ["format() with a long template", () => method(`${half}{}`, "format", `${half}a`)],
  ];
  for (const [label, operation] of text) {
    it(`CWE-770: ${label} is refused`, () => refused(operation, TEXT));
  }

  const lists: [string, () => unknown][] = [
    ["list * int", () => binary([1], 10_000_000, Op.MUL)],
    ["int * list", () => binary(10_000_000, [1], Op.MUL)],
    ["list + list", () => binary(full(), [1], Op.ADD)],
    ["append()", () => method(full(), "append", 1)],
    ["insert()", () => method(full(), "insert", 0, 1)],
    ["extend()", () => method(halfList(), "extend", [...halfList(), 1])],
    ["split()", () => method(`${"a,".repeat(MAX_LIST_LENGTH)}a`, "split", ",")],
    ["range()", () => builtin("range", MAX_LIST_LENGTH + 1)],
    ["range() downwards", () => builtin("range", 0, -2_000_000, -1)],
    [
      "LIST_APPEND",
      () =>
        run(
          [full(), 1],
          [
            { opcode: Op.LOAD_CONST, operand: 0 },
            { opcode: Op.LOAD_CONST, operand: 1 },
            { opcode: Op.LIST_APPEND },
            { opcode: Op.HALT },
          ],
        ),
    ],
    [
      "a huge local slot number",
      () =>
        run(
          [1],
          [
            { opcode: Op.LOAD_CONST, operand: 0 },
            { opcode: Op.STORE_LOCAL, operand: 100_000_000 },
            { opcode: Op.HALT },
          ],
        ),
    ],
  ];
  for (const [label, operation] of lists) {
    it(`CWE-770: ${label} is refused`, () => refused(operation, LIST));
  }

  it("CWE-770: [] * 10**12 is empty at once", () => {
    expect(guarded(() => binary([], 1e12, Op.MUL))).toEqual([]);
    expect(guarded(() => binary("", 1e12, Op.MUL))).toBe("");
  });

  it("CWE-770: a long list repeated does not overflow the host stack", () => {
    const out = guarded(() => binary(new Array(200_000).fill(0), 2, Op.MUL));
    expect((out as unknown[]).length).toBe(400_000);
  });

  it("CWE-770: range() past 2^53 ends", () => {
    const out = guarded(() => builtin("range", 2 ** 53, 2 ** 53 + 4));
    expect((out as unknown[]).length).toBe(4);
  });

  it("CWE-770: results exactly at the limits are allowed", () => {
    expect((binary("a", MAX_TEXT_LENGTH, Op.MUL) as string).length).toBe(MAX_TEXT_LENGTH);
    expect((binary(half, half, Op.ADD) as string).length).toBe(MAX_TEXT_LENGTH);
    expect((method(half, "replace", "a", "bb") as string).length).toBe(MAX_TEXT_LENGTH);
    expect((binary("%s", half + half, Op.MOD) as string).length).toBe(MAX_TEXT_LENGTH);
    expect((method("{}", "format", half + half) as string).length).toBe(MAX_TEXT_LENGTH);
    expect((binary([1], MAX_LIST_LENGTH, Op.MUL) as unknown[]).length).toBe(MAX_LIST_LENGTH);
    expect((builtin("range", MAX_LIST_LENGTH) as unknown[]).length).toBe(MAX_LIST_LENGTH);
  });

  it("CWE-770: repetition and replace keep their results", () => {
    expect(binary("ab", 2.5, Op.MUL)).toBe("abab");
    expect(binary("ab", -1, Op.MUL)).toBe("");
    expect(binary([1], -1, Op.MUL)).toEqual([]);
    expect(method("abc", "replace", "", "-")).toBe("a-b-c");
    expect(method("aaaa", "replace", "aa", "$&")).toBe("$&$&");
    expect(builtin("range", 5, 0, -2)).toEqual([5, 3, 1]);
  });
});
