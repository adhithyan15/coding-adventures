/**
 * A PDA's rules are checked when it is built, and no input can spell
 * "end of input" (issue #22603, items 5 and 6).
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { PushdownAutomaton } from "@coding-adventures/state-machine/src/pda.js";
import type { PDATransition } from "@coding-adventures/state-machine/src/pda.js";

const GOOD: PDATransition = {
  source: "q", event: "a", stackRead: "$", target: "q", stackPush: ["$"],
};

function build(rules: PDATransition[]): PushdownAutomaton {
  return new PushdownAutomaton(
    new Set(["q", "f"]),
    new Set(["a"]),
    new Set(["$"]),
    rules,
    "q",
    "$",
    new Set(["f"]),
  );
}

describe("PDA rule validation", () => {
  const bad: Array<[string, Partial<PDATransition>, RegExp]> = [
    ["source state", { source: "zz" }, /source state/],
    ["target state", { target: "zz" }, /target state/],
    ["input symbol", { event: "zz" }, /input symbol/],
    ["stack symbol read", { stackRead: "zz" }, /reads a stack symbol/],
    ["stack symbol pushed", { stackPush: ["$", "zz"] }, /pushes a stack symbol/],
  ];
  for (const [what, change, message] of bad) {
    it(`rejects an unknown ${what}`, () => {
      expect(() => build([GOOD, { ...GOOD, ...change }])).toThrow(message);
    });
  }

  it("keeps its own copy of the rules it checked", () => {
    const rule = { ...GOOD, stackPush: ["$"] };
    const pda = build([rule]);
    rule.stackPush.push("zz");
    rule.target = "zz";
    pda.process("a");
    expect(pda.currentState).toBe("q");
    expect(pda.stack).toEqual(["$"]);
  });
});

describe("the end-of-input move cannot be typed", () => {
  it("does not fire an end-of-input rule for any input string", () => {
    const rules: PDATransition[] = [
      { source: "q", event: null, stackRead: "$", target: "f", stackPush: [] },
    ];
    for (const event of ["\0null", "null", ""]) {
      const pda = build(rules);
      expect(() => pda.process(event)).toThrow(/No transition/);
      expect(pda.accepts([event])).toBe(false);
      expect(pda.currentState).toBe("q");
    }
  });
});
