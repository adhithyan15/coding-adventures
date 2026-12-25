/**
 * How many states and symbols a machine may have, and how much work
 * minimisation may do (issue #22603; CWE-400).
 *
 * The limits are the Warrant contract's: 4,096 states, 256 symbols and
 * 16,777,216 units of work. These tests count, they never time.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  DFA,
  MAX_STATES,
  MAX_SYMBOLS,
  MAX_WORK,
  NFA,
  PushdownAutomaton,
  SmError,
  minimize,
  transitionKey,
} from "@coding-adventures/state-machine/src/index.js";
import type { MinimizeOptions } from "@coding-adventures/state-machine/src/index.js";

const set = (prefix: string, count: number) =>
  new Set(Array.from({ length: count }, (_, i) => `${prefix}${i}`));

function code(run: () => unknown): string {
  try {
    run();
  } catch (error) {
    return (error as { code?: string }).code ?? "uncoded";
  }
  return "accepted";
}

const KINDS: Array<[string, (states: number, symbols: number) => unknown]> = [
  ["DFA", (q, k) => new DFA(set("q", q), set("s", k), new Map(), "q0", new Set())],
  ["NFA", (q, k) => new NFA(set("q", q), set("s", k), new Map(), "q0", new Set())],
  ["PDA input", (q, k) => new PushdownAutomaton(set("q", q), set("s", k), set("g", 1), [], "q0", "g0", new Set())],
  ["PDA stack", (q, k) => new PushdownAutomaton(set("q", q), set("s", 1), set("g", k), [], "q0", "g0", new Set())],
];

describe("counts are judged when a machine is built", () => {
  for (const [kind, make] of KINDS) {
    it(`${kind}: at most 4,096 states and 256 symbols`, () => {
      expect(MAX_STATES).toBe(4096);
      expect(MAX_SYMBOLS).toBe(256);
      expect(code(() => make(4096, 256))).toBe("accepted");
      expect(code(() => make(4097, 1))).toBe(SmError.STATE_LIMIT_EXCEEDED);
      expect(code(() => make(1, 257))).toBe(SmError.SYMBOL_LIMIT_EXCEEDED);
    });
  }
});

/** s0 -a-> s1 -a-> ... -a-> accept. Each round tells one more state apart. */
function chain(length: number, symbols = 1): DFA {
  const rules = new Map<string, string>();
  for (let i = 0; i + 1 < length; i++) {
    rules.set(transitionKey(`q${i}`, "s0"), `q${i + 1}`);
  }
  return new DFA(set("q", length), set("s", symbols), rules, "q0", new Set([`q${length - 1}`]));
}

describe("minimize has a work budget", () => {
  // Five states and a dead one make a table of 6 entries; the accepting state
  // and its distances from the others take 5 rounds to settle.
  it("charges states times symbols for each round", () => {
    expect(minimize(chain(5), { maxWork: 30 }).states.size).toBe(5);
    expect(code(() => minimize(chain(5), { maxWork: 29 }))).toBe(SmError.WORK_LIMIT_EXCEEDED);
  });

  it("does not build a table it cannot pay to read once", () => {
    const machine = chain(100, 2);
    expect(code(() => minimize(machine, { maxWork: 199 }))).toBe(SmError.WORK_LIMIT_EXCEEDED);
  });

  it("stops a long chain at the ceiling", () => {
    expect(MAX_WORK).toBe(16_777_216);
    // About 4,096 rounds of 4,097 x 8 entries: eight times the budget.
    expect(code(() => minimize(chain(4096, 8)))).toBe(SmError.WORK_LIMIT_EXCEEDED);
  });
});

describe("minimize's limits can be lowered, not raised", () => {
  it("counts states and symbols against a lowered limit", () => {
    expect(code(() => minimize(chain(5, 2), { maxStates: 4 }))).toBe(SmError.STATE_LIMIT_EXCEEDED);
    expect(code(() => minimize(chain(5, 2), { maxSymbols: 1 }))).toBe(SmError.SYMBOL_LIMIT_EXCEEDED);
    expect(code(() => minimize(chain(5, 2), { maxStates: 5, maxSymbols: 2 }))).toBe("accepted");
  });

  for (const [name, ceiling] of [
    ["maxStates", MAX_STATES],
    ["maxSymbols", MAX_SYMBOLS],
    ["maxWork", MAX_WORK],
  ] as const) {
    it(`${name} accepts its ceiling and refuses anything outside`, () => {
      const run = (value: number) => () =>
        minimize(chain(3), { [name]: value } as MinimizeOptions);
      expect(code(run(ceiling))).toBe("accepted");
      for (const value of [0, -1, 1.5, Number.NaN, ceiling + 1]) {
        expect(code(run(value))).toBe(SmError.INVALID_LIMIT);
      }
    });
  }
});

describe("validate names only so much", () => {
  it("lists 100 missing pairs and counts the rest", () => {
    const machine = new DFA(set("q", 4096), set("s", 256), new Map(), "q0", new Set());
    const warnings = machine.validate();
    const missing = warnings[warnings.length - 1];
    expect(missing.split("), (").length).toBe(100);
    expect(missing.endsWith(`... and ${4096 * 256 - 100} more`)).toBe(true);
    expect(warnings[0].endsWith(`... and ${4095 - 100} more]`)).toBe(true);
    expect(warnings.join("").length < 4_000).toBe(true);
  });

  it("lists unreachable accepting states the same way", () => {
    const machine = new DFA(set("q", 102), new Set(), new Map(), "q0", set("q", 102));
    expect(machine.validate()[1].endsWith("... and 1 more]")).toBe(true);
  });

  it("skips pairs that have a rule", () => {
    const machine = chain(3, 2);
    expect(machine.validate()).toEqual(["Missing transitions: (q0, s1), (q1, s1), (q2, s0), (q2, s1)"]);
  });

  it("escapes names, so a warning stays on one line", () => {
    const evil = "e\n\u001b[2J\u202e";
    const machine = new DFA(new Set(["q", evil]), new Set([evil]), new Map(), "q", new Set([evil]));
    const text = machine.validate().join("|");
    expect(text.includes("\n")).toBe(false);
    expect(text.includes("\u001b")).toBe(false);
    expect(text.includes("\u202e")).toBe(false);
    expect(text.includes("e\\x0a\\x1b[2J\\xe2\\x80\\xae")).toBe(true);
  });
});
