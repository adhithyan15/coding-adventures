/**
 * The types say "string", but JavaScript callers can pass anything. A value
 * that is turned into text while building a lookup key can then pose as a
 * different one: JSON writes undefined, NaN and Infinity as `null` (which
 * means "end of input" in the PDA's index), and a template string writes
 * undefined as the word "undefined".
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { DFA } from "@coding-adventures/state-machine/src/dfa.js";
import { ModalStateMachine } from "@coding-adventures/state-machine/src/modal.js";
import { NFA } from "@coding-adventures/state-machine/src/nfa.js";
import { PushdownAutomaton } from "@coding-adventures/state-machine/src/pda.js";
import type { PDATransition } from "@coding-adventures/state-machine/src/pda.js";
import { transitionKey } from "@coding-adventures/state-machine/src/types.js";

const NOT_STRINGS = [undefined, null, NaN, Infinity, 7, ["a"]] as unknown as string[];
const INPUT = /^Input symbols must be strings$/;

/** One end-of-input rule: it must fire for the end of input and nothing else. */
function epsilonOnly(): PushdownAutomaton {
  return new PushdownAutomaton(
    new Set(["q", "f"]),
    new Set(["a"]),
    new Set(["$"]),
    [{ source: "q", event: null, stackRead: "$", target: "f", stackPush: [] }],
    "q",
    "$",
    new Set(["f"]),
  );
}

describe("the PDA refuses input that is not a string", () => {
  it("in process, processSequence and accepts, without moving", () => {
    for (const value of NOT_STRINGS) {
      const pda = epsilonOnly();
      expect(() => pda.accepts([value])).toThrow(INPUT);
      expect(() => pda.accepts(["a", value])).toThrow(INPUT);
      expect(() => pda.process(value)).toThrow(INPUT);
      expect(() => pda.processSequence([value])).toThrow(INPUT);
      expect(pda.currentState).toBe("q");
    }
  });
});

describe("other keys cannot be built from non-strings", () => {
  const dfa = () =>
    new DFA(new Set(["s"]), new Set(["a"]), new Map(), "s", new Set());

  it("a mode switch on the word 'undefined' is not fired by undefined", () => {
    const modal = new ModalStateMachine(
      new Map([["m", dfa()], ["n", dfa()]]),
      new Map([[transitionKey("m", "undefined"), "n"], [transitionKey("m", "a"), "n"]]),
      "m",
    );
    for (const value of NOT_STRINGS) {
      expect(() => modal.switchMode(value)).toThrow(/^Mode triggers must be strings$/);
    }
    expect(modal.currentMode).toBe("m");
  });

  it("transitionKey and NFA closure refuse a look-alike state", () => {
    const look = ["p"] as unknown as string;
    expect(() => transitionKey(look, "a")).toThrow(/must be strings/);
    const nfa = new NFA(
      new Set(["p", "q"]),
      new Set(["a"]),
      new Map([[transitionKey("p", ""), new Set(["q"])]]),
      "p",
      new Set(),
    );
    expect(() => nfa.epsilonClosure(new Set([look]))).toThrow(/must be strings/);
  });

  it("names given to a constructor must be strings", () => {
    const name = ["s"] as unknown as string;
    expect(
      () => new DFA(new Set([name]), new Set(["a"]), new Map(), name, new Set()),
    ).toThrow(/^State names must be strings$/);
  });
});

describe("a rule is checked as it will be stored", () => {
  /** A rule whose fields are getters on the prototype: a spread copies none. */
  class Rule implements PDATransition {
    get source(): string { return "q"; }
    get event(): string { return "a"; }
    get stackRead(): string { return "$"; }
    get target(): string { return "f"; }
    get stackPush(): string[] { return ["$"]; }
  }

  it("a class-instance rule matches after it is accepted", () => {
    const pda = new PushdownAutomaton(
      new Set(["q", "f"]),
      new Set(["a"]),
      new Set(["$"]),
      [new Rule()],
      "q",
      "$",
      new Set(["f"]),
    );
    expect(pda.accepts(["a"])).toBe(true);
    expect(pda.process("a")).toBe("f");
    expect(pda.stack).toEqual(["$"]);
  });
});
