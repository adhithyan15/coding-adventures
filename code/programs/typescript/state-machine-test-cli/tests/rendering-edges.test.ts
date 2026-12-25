/**
 * Corners of the renderers and runners that no other test reaches: missing
 * rules in the tables, rules listed in reverse order (the output is sorted all
 * the same), and runs that find nothing to do.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { DFA } from "@coding-adventures/state-machine/src/dfa.js";
import { NFA } from "@coding-adventures/state-machine/src/nfa.js";
import { PushdownAutomaton } from "@coding-adventures/state-machine/src/pda.js";
import { transitionKey } from "@coding-adventures/state-machine/src/types.js";

describe("renderers", () => {
  // b is neither initial nor accepting, and has no rule.
  const partial = () =>
    new DFA(
      new Set(["b", "a"]),
      new Set(["y", "x"]),
      new Map([
        [transitionKey("a", "y"), "b"],
        [transitionKey("a", "x"), "a"],
      ]),
      "a",
      new Set(),
    );

  it("marks a missing rule in the ASCII table", () => {
    const rows = partial().toAscii().split("\n");
    expect(rows[2].startsWith("> a")).toBe(true);
    expect(rows[3].startsWith("  b")).toBe(true);
    expect(rows[3].includes("\u2014")).toBe(true);
  });

  it("sorts DFA edges however the rules were listed", () => {
    const dot = partial().toDot();
    expect(dot.indexOf('"a" -> "a"') < dot.indexOf('"a" -> "b"')).toBe(true);
  });

  it("sorts NFA edges however the rules were listed", () => {
    const dot = new NFA(
      new Set(["b", "a"]),
      new Set(["x"]),
      new Map([
        [transitionKey("b", "x"), new Set(["b", "a"])],
        [transitionKey("a", "x"), new Set(["b", "a"])],
      ]),
      "a",
      new Set(["a"]),
    ).toDot();
    const order = ['"a" -> "a"', '"a" -> "b"', '"b" -> "a"', '"b" -> "b"'].map((edge) =>
      dot.indexOf(edge),
    );
    expect(order).toEqual([...order].sort((m, n) => m - n));
  });
});

describe("runs with nothing to do", () => {
  it("toDfa of an NFA that accepts the empty word", () => {
    const dfa = new NFA(new Set(["a"]), new Set(["x"]), new Map(), "a", new Set(["a"])).toDfa();
    expect(dfa.accepts([])).toBe(true);
    expect(dfa.accepts(["x"])).toBe(false);
  });

  it("a drained PDA has no rule for more input and no end-of-input move", () => {
    const pda = new PushdownAutomaton(
      new Set(["q"]),
      new Set(["x"]),
      new Set(["$"]),
      [{ source: "q", event: null, stackRead: "$", target: "q", stackPush: [] }],
      "q",
      "$",
      new Set(["q"]),
    );
    expect(pda.accepts([])).toBe(true);
    expect(pda.processSequence([]).length).toBe(1);
    expect(pda.stackTop).toBeNull();
    expect([...pda.states]).toEqual(["q"]);
    expect(() => pda.process("x")).toThrow(/No transition/);
    expect(pda.processSequence([])).toEqual([]);
  });
});
