/**
 * Drawings and tables of machines with hostile names, and of large machines
 * (issue #22603; CWE-74, CWE-150, CWE-400).
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  DFA,
  MAX_RENDER_BYTES,
  MAX_TABLE_CELLS,
  NFA,
  SmError,
  transitionKey,
} from "@coding-adventures/state-machine/src/index.js";

const one = (...names: string[]) => new Set(names);

function code(run: () => unknown): string {
  try {
    run();
  } catch (error) {
    return (error as { code?: string }).code ?? "uncoded";
  }
  return "accepted";
}

const INJECT = 'x" [shape=box]; "y';
const SLASH = "back\\";
const LINES = "a\nb\rc";

/** Strip every well-formed quoted string; no quote may be left behind. */
function outsideStrings(dot: string): string {
  return dot.replace(/"(?:[^"\\\n\r]|\\.)*"/g, "Q");
}

function checkDot(dot: string): void {
  const rest = outsideStrings(dot);
  expect(rest.includes('"')).toBe(false);
  expect(rest.includes("shape=box")).toBe(false);
  expect(dot.includes("\r")).toBe(false);
  expect(dot.includes('"x\\" [shape=box]; \\"y"')).toBe(true);
  expect(dot.includes('"back\\\\"')).toBe(true);
  expect(dot.includes('"a\\nb\\rc"')).toBe(true);
}

describe("DOT output escapes every name", () => {
  it("DFA ids and labels", () => {
    const machine = new DFA(
      one(INJECT, SLASH, LINES),
      one(INJECT, SLASH, LINES),
      new Map([
        [transitionKey(INJECT, INJECT), SLASH],
        [transitionKey(SLASH, SLASH), LINES],
        [transitionKey(LINES, LINES), INJECT],
      ]),
      INJECT,
      one(),
    );
    checkDot(machine.toDot());
  });

  it("NFA ids and labels", () => {
    const machine = new NFA(
      one(INJECT, SLASH, LINES),
      one(INJECT, SLASH, LINES),
      new Map([
        [transitionKey(INJECT, INJECT), one(SLASH)],
        [transitionKey(SLASH, SLASH), one(LINES)],
        [transitionKey(LINES, LINES), one(INJECT)],
      ]),
      INJECT,
      one(),
    );
    checkDot(machine.toDot());
  });

  it("keeps the start node apart from states called __start", () => {
    const states = one("__start", "__start_");
    const dfa = new DFA(states, one("a"), new Map(), "__start", one()).toDot();
    const nfa = new NFA(states, one("a"), new Map(), "__start", one()).toDot();
    for (const dot of [dfa, nfa]) {
      expect(dot.includes('__start__ [shape=point, width=0.2];')).toBe(true);
      expect(dot.includes('__start__ -> "__start";')).toBe(true);
    }
  });
});

describe("the ASCII table shows control characters", () => {
  it("as escapes, so a name cannot forge a row", () => {
    const evil = "e\n\u001b[2J\u009b";
    const table = new DFA(
      one(evil),
      one(evil),
      new Map([[transitionKey(evil, evil), evil]]),
      evil,
      one(),
    ).toAscii();
    expect(table.split("\n").length).toBe(3);
    expect(table.includes("\u001b")).toBe(false);
    expect(table.includes("\u009b")).toBe(false);
    expect(table.split("e\\x0a\\x1b[2J\\xc2\\x9b").length).toBe(4);
  });
});

describe("the ASCII table escapes what could disguise a row", () => {
  /** The data row of the one-state machine whose state is `name`. */
  const cell = (name: string): string =>
    new DFA(one(name), one("a"), new Map(), name, one()).toAscii().split("\n")[2];

  const hidden = [
    "\u2028", "\u2029", "\u202a", "\u202b", "\u202c", "\u202d", "\u202e",
    "\u2066", "\u2067", "\u2068", "\u2069", "\u200e", "\u200f", "\u061c",
  ];

  it("line separators and bidi marks", () => {
    for (const mark of hidden) {
      const row = cell(`x${mark}y`);
      expect(row.includes(mark)).toBe(false);
      expect(row.includes("x\\x")).toBe(true);
    }
    expect(cell("\u2028").includes("\\xe2\\x80\\xa8")).toBe(true);
    expect(cell("\u061c").includes("\\xd8\\x9c")).toBe(true);
  });

  it("the column bar", () => {
    const row = cell("a\u2502b");
    expect(row.split("\u2502").length).toBe(3);
    expect(row.includes("a\\xe2\\x94\\x82b")).toBe(true);
  });

  it("the backslash, so an escape differs from the same letters", () => {
    expect(cell("\n").includes(" \\x0a")).toBe(true);
    expect(cell("\\x0a").includes(" \\\\x0a")).toBe(true);
  });
});

describe("DOT output shows other control characters", () => {
  it("as escapes that cannot collide with literal text", () => {
    const esc = "a\u001b[2J\t\u007f\u009b";
    const literal = "a\\x1b[2J\\x09\\x7f\\xc2\\x9b";
    for (const dot of [
      new DFA(one(esc, literal), one(esc), new Map([[transitionKey(esc, esc), literal]]), esc, one()).toDot(),
      new NFA(one(esc, literal), one(esc), new Map([[transitionKey(esc, esc), one(literal)]]), esc, one()).toDot(),
    ]) {
      expect(/[\u0000-\u0009\u000b-\u001f\u007f-\u009f]/.test(dot)).toBe(false);
      expect(dot.includes('"a\\x1b[2J\\x09\\x7f\\xc2\\x9b" [shape')).toBe(true);
      expect(dot.includes('"a\\\\x1b[2J\\\\x09\\\\x7f\\\\xc2\\\\x9b" [shape')).toBe(true);
    }
  });
});

/** A DFA with no rules, `states` by `symbols`. */
function grid(states: number, symbols: number, width = 1): DFA {
  const names = Array.from({ length: states }, (_, i) => `q${i}`.padEnd(width, "x"));
  const alphabet = Array.from({ length: symbols }, (_, i) => `s${i}`);
  return new DFA(new Set(names), new Set(alphabet), new Map(), names[0], new Set());
}

describe("tables are bounded", () => {
  it("allow 65,536 cells and no more", () => {
    expect(MAX_TABLE_CELLS).toBe(65_536);
    expect(grid(256, 256).toTable().length).toBe(257);
    expect(grid(256, 256).toAscii().split("\n").length).toBe(258);
    expect(code(() => grid(257, 256).toTable())).toBe(SmError.TABLE_LIMIT_EXCEEDED);
    expect(code(() => grid(257, 256).toAscii())).toBe(SmError.TABLE_LIMIT_EXCEEDED);
  });

  it("refuse 200,000 cells instead of overflowing the stack", () => {
    expect(code(() => grid(2000, 100).toAscii())).toBe(SmError.TABLE_LIMIT_EXCEEDED);
  });

  it("refuse output over 4 MiB before building it", () => {
    expect(MAX_RENDER_BYTES).toBe(4_194_304);
    // One long symbol widens every cell: 1000 rows of 8 KiB each.
    const states = Array.from({ length: 1000 }, (_, i) => `q${i}`);
    const wide = new DFA(new Set(states), one("y".repeat(4096), "z"), new Map(), "q0", one());
    expect(code(() => wide.toAscii())).toBe(SmError.TABLE_LIMIT_EXCEEDED);
  });

  it("refuse output over 4 MiB counted in bytes", () => {
    // Fewer than 4 Mi characters, but "é" and the box lines take more bytes.
    const states = Array.from({ length: 1000 }, (_, i) => `${i}`.padEnd(2000, "é"));
    const symbols = Array.from({ length: 30 }, (_, i) => `s${i}`);
    const dfa = new DFA(new Set(states), new Set(symbols), new Map(), states[0], new Set());
    expect(code(() => dfa.toAscii())).toBe(SmError.TABLE_LIMIT_EXCEEDED);
  });

  it("bound DOT output too", () => {
    // Quotes double when escaped.
    const names = Array.from({ length: 700 }, (_, i) => `${i}`.padEnd(3000, '"'));
    const dfa = new DFA(new Set(names), new Set(), new Map(), names[0], new Set());
    expect(code(() => dfa.toDot())).toBe(SmError.TABLE_LIMIT_EXCEEDED);
  });
});
