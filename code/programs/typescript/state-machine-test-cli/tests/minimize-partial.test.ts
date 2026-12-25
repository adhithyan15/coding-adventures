/**
 * Minimising a DFA with missing rules (issue #22603, item 8).
 *
 * A missing rule and a rule into a state that can never accept mean the same
 * thing: the word is rejected. A minimal machine must treat them alike, so it
 * keeps no such "dead" state.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { DFA } from "@coding-adventures/state-machine/src/dfa.js";
import { minimize } from "@coding-adventures/state-machine/src/minimize.js";
import { transitionKey } from "@coding-adventures/state-machine/src/types.js";

const rules = (list: Array<[string, string, string]>) =>
  new Map(list.map(([from, on, to]) => [transitionKey(from, on), to]));

/** Every word over `alphabet` of length at most `length`. */
function words(alphabet: string[], length: number): string[][] {
  let all: string[][] = [[]];
  let last: string[][] = [[]];
  for (let i = 0; i < length; i++) {
    last = last.flatMap((word) => alphabet.map((symbol) => [...word, symbol]));
    all = all.concat(last);
  }
  return all;
}

describe("minimize on partial DFAs", () => {
  it("drops a trap state", () => {
    const result = minimize(new DFA(
      new Set(["i", "x", "y", "dead"]),
      new Set(["a", "b"]),
      rules([["i", "a", "x"], ["i", "b", "y"], ["x", "a", "dead"]]),
      "i",
      new Set(["i"]),
    ));
    expect([...result.states]).toEqual(["i"]);
    expect(result.transitions.size).toBe(0);
  });

  it("merges states that differ only in missing rule versus trap", () => {
    const dfa = new DFA(
      new Set(["i", "p", "q", "f", "trap"]),
      new Set(["a", "b"]),
      rules([
        ["i", "a", "p"], ["i", "b", "q"],
        ["p", "a", "f"], ["p", "b", "trap"],
        ["q", "a", "f"],
        ["trap", "a", "trap"], ["trap", "b", "trap"],
      ]),
      "i",
      new Set(["f"]),
    );
    const result = minimize(dfa);
    expect([...result.states].sort()).toEqual(["f", "i", "{p,q}"]);
    for (const word of words(["a", "b"], 4)) {
      expect(result.accepts(word)).toBe(dfa.accepts(word));
    }
    expect([...minimize(result).states].sort()).toEqual([...result.states].sort());
  });

  it("keeps one state when the language is empty", () => {
    const result = minimize(new DFA(
      new Set(["i", "j"]),
      new Set(["a", "b"]),
      rules([["i", "a", "j"]]),
      "i",
      new Set(),
    ));
    expect([...result.states]).toEqual(["{i,j}"]);
    expect(result.isComplete()).toBe(true);
    expect(result.accepts(["a", "b"])).toBe(false);
  });

  it("keeps a trap state when the input is complete", () => {
    const result = minimize(new DFA(
      new Set(["i", "trap"]),
      new Set(["a"]),
      rules([["i", "a", "trap"], ["trap", "a", "trap"]]),
      "i",
      new Set(["i"]),
    ));
    expect([...result.states].sort()).toEqual(["i", "trap"]);
    expect(result.isComplete()).toBe(true);
  });

  it("is judged partial on its reachable states only", () => {
    // "lost" has no rules, but it is unreachable, so the machine is complete.
    const result = minimize(new DFA(
      new Set(["i", "trap", "lost"]),
      new Set(["a"]),
      rules([["i", "a", "trap"], ["trap", "a", "trap"]]),
      "i",
      new Set(["i"]),
    ));
    expect([...result.states].sort()).toEqual(["i", "trap"]);
  });
});
