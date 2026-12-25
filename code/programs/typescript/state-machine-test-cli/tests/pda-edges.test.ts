/**
 * Edge cases of the pushdown automaton, added when the package's tests moved
 * into this program and the gate rose to 95 % line and 95 % branch coverage.
 *
 * The interesting corner is an *empty stack*. A transition may pop the last
 * symbol and push nothing; after that no rule can ever fire again, because
 * every rule is chosen by the symbol on top.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { PushdownAutomaton } from "@coding-adventures/state-machine/src/pda.js";

/** One state, one rule: reading "x" pops the bottom marker and pushes nothing. */
function drains(): PushdownAutomaton {
  return new PushdownAutomaton(
    new Set(["q"]),
    new Set(["x"]),
    new Set(["$"]),
    [{ source: "q", event: "x", stackRead: "$", target: "q", stackPush: [] }],
    "q",
    "$",
    new Set(["q"]),
  );
}

describe("PDA empty-stack and construction edges", () => {
  it("rejects an accepting state outside the state set", () => {
    expect(
      () =>
        new PushdownAutomaton(
          new Set(["q"]),
          new Set(["x"]),
          new Set(["$"]),
          [],
          "q",
          "$",
          new Set(["nowhere"]),
        ),
    ).toThrow(/^Accepting state is not in the states set$/);
  });

  it("exposes both alphabets", () => {
    const pda = drains();
    expect([...pda.inputAlphabet]).toEqual(["x"]);
    expect([...pda.stackAlphabet]).toEqual(["$"]);
  });

  it("has no top symbol once the stack is drained", () => {
    const pda = drains();
    pda.process("x");
    expect(pda.stack).toEqual([]);
    expect(pda.stackTop).toBeNull();
  });

  it("accepts() stops at a drained stack: more input is rejected, none is fine", () => {
    const pda = drains();
    expect(pda.accepts(["x"])).toBe(true);
    expect(pda.accepts(["x", "x"])).toBe(false);
  });
});
