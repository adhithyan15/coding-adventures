/**
 * CWE-1321/CWE-20: an instruction operand used as a property name, and
 * CWE-407: substring search that takes quadratic time.
 *
 * The search is shown to be linear by counting its character comparisons, not
 * by timing it. The cases that run it through the VM sit under a watchdog only
 * so that a regression fails instead of hanging.
 */

import { runInNewContext } from "node:vm";
import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import {
  InvalidOperandError,
  VMError,
} from "@coding-adventures/virtual-machine";

import {
  MAX_LIST_LENGTH,
  MAX_LOCAL_SLOTS,
  Op,
  createStarlarkVM,
} from "../src/index.js";
import {
  SHORT_NEEDLE,
  findAll,
  indexOfText,
  splitText,
} from "../src/search.js";

function guarded<T>(work: () => T): T {
  return runInNewContext("work()", { work }, { timeout: 8_000 }) as T;
}

function run(
  instructions: { opcode: number; operand?: unknown }[],
  constants: unknown[] = [],
  names: unknown[] = [],
) {
  const vm = createStarlarkVM();
  vm.execute({ instructions, constants, names } as never);
  return vm;
}

/** The host prototypes' own properties, to show nothing was written there. */
const hostPrototypes = () =>
  [Array.prototype, Object.prototype].map((prototype) =>
    Reflect.ownKeys(prototype).map(String).join(),
  );

describe("CWE-1321: operands are indexes, never property names", () => {
  const before = hostPrototypes();

  it("CWE-1321: LOAD_LOCAL '__proto__' cannot reach Array.prototype", () => {
    expect(() =>
      run(
        [
          { opcode: Op.LOAD_LOCAL, operand: "__proto__" },
          { opcode: Op.LOAD_ATTR, operand: 0 },
          { opcode: Op.LOAD_CONST, operand: 0 },
          { opcode: Op.CALL_FUNCTION, operand: 1 },
        ],
        [7],
        ["append"],
      ),
    ).toThrow(InvalidOperandError);
    expect(hostPrototypes()).toEqual(before);
    expect(([] as unknown[])[0]).toBe(undefined);
  });

  // Every opcode whose operand picks something out of a host object.
  const indexed = [
    "LOAD_CONST",
    "STORE_NAME",
    "LOAD_NAME",
    "STORE_LOCAL",
    "LOAD_LOCAL",
    "STORE_CLOSURE",
    "LOAD_CLOSURE",
    "LOAD_ATTR",
    "LOAD_MODULE",
    "IMPORT_FROM",
  ] as const;
  const hostile = [
    "__proto__", "constructor", "length", "0",
    -1, 1.5, NaN, Infinity, 4e9, undefined,
  ];
  for (const op of indexed) {
    it(`CWE-20: ${op} refuses every operand that is not an index`, () => {
      for (const operand of hostile) {
        expect(() =>
          guarded(() =>
            run(
              [
                { opcode: Op.LOAD_CONST, operand: 0 },
                { opcode: Op[op], operand },
              ],
              [{ a: 1 }],
              ["a"],
            ),
          ),
        ).toThrow(InvalidOperandError);
      }
      expect(hostPrototypes()).toEqual(before);
    });
  }

  for (const op of ["STORE_NAME", "LOAD_NAME", "LOAD_ATTR", "LOAD_MODULE", "IMPORT_FROM"] as const) {
    it(`CWE-20: ${op} refuses a name that is not a string`, () => {
      expect(() =>
        run(
          [{ opcode: Op.LOAD_CONST, operand: 0 }, { opcode: Op[op], operand: 0 }],
          [{}],
          [["not", "a", "name"]],
        ),
      ).toThrow(InvalidOperandError);
    });
  }

  it("CWE-770: local slots stop at MAX_LOCAL_SLOTS", () => {
    const store = (operand: number) =>
      run(
        [{ opcode: Op.LOAD_CONST, operand: 0 }, { opcode: Op.STORE_LOCAL, operand }],
        [1],
      );
    expect(store(MAX_LOCAL_SLOTS - 1).locals.length).toBe(MAX_LOCAL_SLOTS);
    expect(() => store(MAX_LOCAL_SLOTS)).toThrow(InvalidOperandError);
  });
});

/** Run ``receiver.name(*args)`` through the VM. */
const method = (receiver: string, name: string, ...args: unknown[]) =>
  run(
    [
      { opcode: Op.LOAD_CONST, operand: 0 },
      { opcode: Op.LOAD_ATTR, operand: 1 },
      ...args.map((_, i) => ({ opcode: Op.LOAD_CONST, operand: i + 1 })),
      { opcode: Op.CALL_FUNCTION, operand: args.length },
      { opcode: Op.STORE_NAME, operand: 0 },
    ],
    [receiver, ...args],
    ["out", name],
  ).variables["out"];

describe("CWE-407: substring search is linear", () => {
  /** Count the comparisons one search makes. */
  function comparisons(haystack: string, needle: string): number {
    let steps = 0;
    findAll(haystack, needle, Infinity, {
      shortNeedle: 0,
      counter: { step: () => void steps++ },
    });
    return steps;
  }

  const a = (n: number) => "a".repeat(n);
  const adversarial: [string, string, string][] = [
    ["a mismatch in the middle", a(20_000), `${a(5_000)}b${a(5_000)}`],
    ["a mismatch at the end", a(20_000), `${a(5_000)}b`],
    ["a mismatch at the start", a(20_000), `b${a(5_000)}`],
    ["a match everywhere", a(20_000), a(100)],
    ["a periodic pair", "ab".repeat(10_000), `${"ab".repeat(500)}aa`],
  ];
  for (const [label, haystack, needle] of adversarial) {
    it(`CWE-407: ${label} costs at most 2(n+m) comparisons`, () => {
      const steps = comparisons(haystack, needle);
      expect(steps).toBeLessThanOrEqual(2 * (haystack.length + needle.length));
      expect(steps).toBeGreaterThan(0);
    });
  }

  it("CWE-407: the linear search agrees with indexOf", () => {
    const words = [""];
    for (let i = 0; words.length < 127; i++) words.push(`${words[i]}a`, `${words[i]}b`);
    const linear = { shortNeedle: 0 };
    for (const haystack of words) {
      for (const needle of words.slice(0, 31)) {
        expect(indexOfText(haystack, needle, linear)).toBe(haystack.indexOf(needle));
        if (needle !== "") {
          expect(splitText(haystack, needle, Infinity, linear)).toEqual(haystack.split(needle));
          expect(splitText(haystack, needle, 2, linear)).toEqual(haystack.split(needle, 2));
        }
      }
    }
  });

  it("CWE-407: needles each side of the short limit behave alike", () => {
    for (const m of [SHORT_NEEDLE, SHORT_NEEDLE + 1]) {
      const needle = a(m);
      const haystack = `x${needle}${needle}y`;
      expect(findAll(haystack, needle)).toEqual([1, 1 + m]);
      expect(findAll(haystack, needle, 1)).toEqual([1]);
      expect(splitText(haystack, needle)).toEqual(["x", "", "y"]);
    }
    expect(splitText("abc", "")).toEqual(["a", "b", "c"]);
    expect(splitText("abc", "", 2)).toEqual(["a", "b"]);
  });

  // The reported trigger, smaller: each took tens of seconds with indexOf.
  const haystack = a(1_000_000);
  const needle = `${a(250_000)}b${a(250_000)}`;
  const cmpIn = () =>
    run(
      [
        { opcode: Op.LOAD_CONST, operand: 0 },
        { opcode: Op.LOAD_CONST, operand: 1 },
        { opcode: Op.CMP_IN },
        { opcode: Op.STORE_NAME, operand: 0 },
      ],
      [needle, haystack],
      ["out"],
    ).variables["out"];
  const searches: [string, () => unknown, unknown][] = [
    ["find()", () => method(haystack, "find", needle), -1],
    ["count()", () => method(haystack, "count", needle), 0],
    ["in", cmpIn, false],
    ["split()", () => (method(haystack, "split", needle) as string[]).length, 1],
    ["replace()", () => (method(haystack, "replace", needle, "x") as string).length, 1_000_000],
  ];
  for (const [label, search, result] of searches) {
    it(`CWE-407: ${label} of a repetitive needle finishes`, () => {
      expect(guarded(search)).toBe(result);
    });
  }
});

describe("CWE-770: split() with no separator never truncates", () => {
  const words = "w ".repeat(MAX_LIST_LENGTH + 1);
  for (const [label, text] of [
    ["leading space", ` ${words}`],
    ["no leading space", words],
  ] as const) {
    it(`CWE-770: too many words with ${label} is an error`, () => {
      expect(() => method(text, "split")).toThrow(VMError);
    });
  }

  it("CWE-770: exactly the limit of words is returned whole", () => {
    const out = method(` ${"w ".repeat(MAX_LIST_LENGTH)}`, "split") as string[];
    expect(out.length).toBe(MAX_LIST_LENGTH);
  });

  it("CWE-770: ordinary whitespace splitting is unchanged", () => {
    expect(method("  a \t b\n", "split")).toEqual(["a", "b"]);
    expect(method("   ", "split")).toEqual([]);
  });
});
