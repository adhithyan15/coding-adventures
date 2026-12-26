/**
 * Subset construction stops at a ceiling (issue #22603; CWE-400).
 *
 * The limits are the Warrant contract's: 4,096 determinised states and
 * 16,777,216 rules examined. A caller may lower them.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  MAX_CONVERSION_WORK,
  MAX_DFA_STATES,
  NFA,
  SmError,
  transitionKey,
} from "@coding-adventures/state-machine/src/index.js";

/**
 * "The k-th symbol from the end is an a": k + 1 NFA states, 2^k DFA states.
 */
function kthFromEnd(k: number): NFA {
  const names = Array.from({ length: k + 1 }, (_, i) => `q${i}`);
  const rules = new Map<string, Set<string>>([
    [transitionKey("q0", "a"), new Set(["q0", "q1"])],
    [transitionKey("q0", "b"), new Set(["q0"])],
  ]);
  for (let i = 1; i < k; i++) {
    for (const symbol of ["a", "b"]) {
      rules.set(transitionKey(`q${i}`, symbol), new Set([`q${i + 1}`]));
    }
  }
  return new NFA(new Set(names), new Set(["a", "b"]), rules, "q0", new Set([`q${k}`]));
}

const one = (...names: string[]) => new Set(names);

function code(run: () => unknown): string {
  try {
    run();
  } catch (error) {
    return (error as { code?: string }).code ?? "uncoded";
  }
  return "accepted";
}

describe("the state limit", () => {
  it("allows exactly 4,096 states", () => {
    expect(MAX_DFA_STATES).toBe(4096);
    expect(kthFromEnd(12).toDfa().states.size).toBe(4096);
  });

  it("refuses the 4,097th", () => {
    expect(code(() => kthFromEnd(13).toDfa())).toBe(SmError.STATE_LIMIT_EXCEEDED);
    // 18 NFA states, which used to give 131,072 DFA states.
    expect(code(() => kthFromEnd(17).toDfa())).toBe(SmError.STATE_LIMIT_EXCEEDED);
  });

  it("can be lowered", () => {
    expect(kthFromEnd(3).toDfa({ maxStates: 8 }).states.size).toBe(8);
    expect(code(() => kthFromEnd(3).toDfa({ maxStates: 7 }))).toBe(SmError.STATE_LIMIT_EXCEEDED);
  });
});

describe("the work budget", () => {
  // q0 --epsilon--> q1 --a--> q0. A rule costs one unit, and one more for each
  // of its targets, so each rule looked at here costs 2.
  const small = () =>
    new NFA(
      new Set(["q0", "q1"]),
      new Set(["a"]),
      new Map([
        [transitionKey("q0", ""), new Set(["q1"])],
        [transitionKey("q1", "a"), new Set(["q0"])],
      ]),
      "q0",
      new Set(["q1"]),
    );

  it("counts the rules examined", () => {
    // closure of q0: 2; a from {q0,q1}: 2; closure of q0: 2.
    expect(small().toDfa({ maxWork: 6 }).states.size).toBe(1);
    expect(code(() => small().toDfa({ maxWork: 5 }))).toBe(SmError.WORK_LIMIT_EXCEEDED);
  });

  it("drops symbol rules that have no target", () => {
    const symbols = Array.from({ length: 200 }, (_, i) => `e${i}`);
    const rules = new Map<string, Set<string>>(
      symbols.map((e) => [transitionKey("q", e), new Set<string>()]),
    );
    rules.set(transitionKey("q", "e0"), new Set(["q"]));
    const nfa = new NFA(one("q"), new Set(symbols), rules, "q", one());
    // What subset construction walks, per state: only the one real rule.
    const walked = (nfa as unknown as { _symbolRules: Map<string, Map<string, unknown>> })
      ._symbolRules;
    expect(walked.get("q")!.size).toBe(1);
    expect(nfa.toDfa({ maxWork: 2 }).toTable()[1][1]).toBe("{q}");
    expect(code(() => nfa.toDfa({ maxWork: 1 }))).toBe(SmError.WORK_LIMIT_EXCEEDED);
  });

  it("charges for an epsilon rule with no target", () => {
    const nfa = new NFA(
      one("q"),
      one(),
      new Map([[transitionKey("q", ""), new Set<string>()]]),
      "q",
      one(),
    );
    expect(nfa.toDfa({ maxWork: 1 }).states.size).toBe(1);
    const two = new NFA(
      one("q", "r"),
      one(),
      new Map([
        [transitionKey("q", ""), one("r")],
        [transitionKey("r", ""), new Set<string>()],
      ]),
      "q",
      one(),
    );
    expect(two.toDfa({ maxWork: 3 }).states.size).toBe(1);
    expect(code(() => two.toDfa({ maxWork: 2 }))).toBe(SmError.WORK_LIMIT_EXCEEDED);
  });
});

describe("limits can only be lowered", () => {
  for (const [name, ceiling] of [
    ["maxStates", MAX_DFA_STATES],
    ["maxWork", MAX_CONVERSION_WORK],
  ] as const) {
    it(`${name} accepts its ceiling and refuses anything outside`, () => {
      expect(code(() => kthFromEnd(2).toDfa({ [name]: ceiling }))).toBe("accepted");
      for (const value of [0, -1, 1.5, Number.NaN, Infinity, ceiling + 1]) {
        expect(code(() => kthFromEnd(2).toDfa({ [name]: value }))).toBe(SmError.INVALID_LIMIT);
      }
    });
  }
});

describe("the names of the result", () => {
  it("obey the name limit", () => {
    const names = Array.from({ length: 3 }, (_, i) => `${i}`.padEnd(2000, "x"));
    const nfa = new NFA(
      new Set(names),
      new Set(["a"]),
      new Map([[transitionKey(names[0], "a"), new Set(names)]]),
      names[0],
      new Set(),
    );
    expect(code(() => nfa.toDfa())).toBe(SmError.NAME_LIMIT_EXCEEDED);
  });
});

describe("the result is unchanged for ordinary machines", () => {
  it("skips a rule with no targets", () => {
    const nfa = new NFA(
      new Set(["s"]),
      new Set(["a", "b"]),
      new Map([
        [transitionKey("s", "a"), new Set<string>()],
        [transitionKey("s", "b"), new Set(["s"])],
      ]),
      "s",
      new Set(["s"]),
    );
    expect(nfa.toDfa().toTable()).toEqual([["State", "a", "b"], ["{s}", "\u2014", "{s}"]]);
  });
});
