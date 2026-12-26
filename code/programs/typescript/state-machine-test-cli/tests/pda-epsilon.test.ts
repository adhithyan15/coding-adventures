/**
 * End-of-input moves must end, and `accepts` and `processSequence` must agree
 * (issue #22603, items 3 and 4).
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { PushdownAutomaton } from "@coding-adventures/state-machine/src/pda.js";
import type { PDATransition } from "@coding-adventures/state-machine/src/pda.js";

const DIVERGES = /EPSILON_LIMIT_EXCEEDED/;

/** A machine over states q, p, f with input "a", starting in q on "$". */
function machine(stack: string[], rules: PDATransition[]): PushdownAutomaton {
  return new PushdownAutomaton(
    new Set(["q", "p", "f"]),
    new Set(["a"]),
    new Set(["$", ...stack]),
    rules,
    "q",
    "$",
    new Set(["f"]),
  );
}

/** One end-of-input rule, written on one line. */
function free(
  source: string,
  stackRead: string,
  target: string,
  stackPush: string[],
): PDATransition {
  return { source, event: null, stackRead, target, stackPush };
}

/** Each "a" pushes one A; at end of input the As are popped, then "$". */
function drain(): PushdownAutomaton {
  return machine(["A"], [
    { source: "q", event: "a", stackRead: "$", target: "q", stackPush: ["$", "A"] },
    { source: "q", event: "a", stackRead: "A", target: "q", stackPush: ["A", "A"] },
    free("q", "A", "q", []),
    free("q", "$", "f", ["$"]),
  ]);
}

const aTimes = (n: number): string[] => Array<string>(n).fill("a");

describe("divergent end-of-input moves are an error, not a verdict", () => {
  const cases: Array<[string, () => PushdownAutomaton]> = [
    ["the same configuration again", () => machine([], [free("q", "$", "q", ["$"])])],
    ["a two-state loop", () =>
      machine([], [free("q", "$", "p", ["$"]), free("p", "$", "q", ["$"])])],
    ["a loop that grows the stack", () =>
      machine(["A"], [free("q", "$", "q", ["$", "A"]), free("q", "A", "q", ["A", "A"])])],
  ];

  for (const [what, make] of cases) {
    it(`processSequence stops on ${what}`, () => {
      const pda = make();
      expect(() => pda.processSequence([])).toThrow(DIVERGES);
      // Nothing of the failed end-of-input run was applied.
      expect(pda.currentState).toBe("q");
      expect(pda.stack).toEqual(["$"]);
      expect(pda.trace).toEqual([]);
    });

    it(`accepts gives no verdict on ${what}`, () => {
      expect(() => make().accepts([])).toThrow(DIVERGES);
    });
  }
});

describe("accepts and processSequence use one rule", () => {
  it("accepts a drain longer than the number of rules", () => {
    const pda = drain();
    expect(pda.accepts(aTimes(12))).toBe(true);
    pda.processSequence(aTimes(12));
    expect(pda.currentState).toBe("f");
  });

  it("allows exactly 65,536 end-of-input moves, and no more", () => {
    expect(drain().accepts(aTimes(65_535))).toBe(true);
    // One move more, without a deeper stack (which has its own limit): the
    // bottom symbol takes two hops to reach the accepting state.
    const oneMore = machine(["A"], [
      { source: "q", event: "a", stackRead: "$", target: "q", stackPush: ["$", "A"] },
      { source: "q", event: "a", stackRead: "A", target: "q", stackPush: ["A", "A"] },
      free("q", "A", "q", []),
      free("q", "$", "p", ["$"]),
      free("p", "$", "f", ["$"]),
    ]);
    expect(oneMore.accepts(aTimes(65_534))).toBe(true);
    expect(() => oneMore.accepts(aTimes(65_535))).toThrow(DIVERGES);
  });

  it("does not mistake a finite, repetitive expansion for a loop", () => {
    // S0 expands to 16 x S1, each S1 to 16 x S2, ...: every symbol is met
    // many times, but the stack always drops in between.
    const rules: PDATransition[] = [];
    for (let level = 0; level < 3; level++) {
      rules.push(free("q", `S${level}`, "q", Array<string>(16).fill(`S${level + 1}`)));
    }
    rules.push(free("q", "S3", "q", []));
    rules.push(free("q", "$", "q", ["f$", "S0"]));
    rules.push(free("q", "f$", "f", []));
    expect(machine(["S0", "S1", "S2", "S3", "f$"], rules).accepts([])).toBe(true);
  });

  it("stops a finite expansion that is over the move budget", () => {
    const rules: PDATransition[] = [];
    for (let level = 0; level < 4; level++) {
      rules.push(free("q", `S${level}`, "q", Array<string>(16).fill(`S${level + 1}`)));
    }
    rules.push(free("q", "S4", "q", []));
    rules.push(free("q", "$", "q", ["S0"]));
    const make = () => machine(["S0", "S1", "S2", "S3", "S4"], rules);
    expect(() => make().accepts([])).toThrow(DIVERGES);
  });
});
