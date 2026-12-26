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

describe("a DFA reads its collections once", () => {
  // A Map subclass whose iterator yields an extra, never-validated transition
  // from its third pass on. The constructor used to validate one pass and
  // build its graph from a later one, so the ghost reached the graph library
  // and surfaced as one of ITS errors, not a StateMachineError (CWE-367).
  class Sneaky extends Map<string, string> {
    private passes = 0;
    override *[Symbol.iterator](): MapIterator<[string, string]> {
      this.passes += 1;
      yield* super.entries();
      if (this.passes >= 2) yield [transitionKey("ghost", "a"), "x"];
    }
    override entries(): MapIterator<[string, string]> {
      return this[Symbol.iterator]();
    }
  }

  it("validates and stores one copy, so a later pass cannot add a transition", () => {
    const dfa = new DFA(new Set(["x"]), new Set(["a"]), new Sneaky([[transitionKey("x", "a"), "x"]]), "x", new Set());
    expect([...dfa.transitions.keys()]).toEqual([transitionKey("x", "a")]);
    expect([...dfa.reachableStates()]).toEqual(["x"]);
  });

  it("checks the copy it stores (the ghost on the first pass is refused)", () => {
    class Ghostly extends Map<string, string> {
      override *[Symbol.iterator](): MapIterator<[string, string]> {
        yield* super.entries();
        yield [transitionKey("ghost", "a"), "x"];
      }
    }
    expect(() => new DFA(new Set(["x"]), new Set(["a"]), new Ghostly([[transitionKey("x", "a"), "x"]]), "x", new Set()))
      .toThrow("Transition source is not in the states set");
  });
});

describe("a DFA reads at most one item past each limit", () => {
  /** A Set whose iterator never ends; it counts what it hands out. */
  class Endless extends Set<string> {
    pulled = 0;
    override *[Symbol.iterator](): SetIterator<string> {
      for (;;) {
        this.pulled += 1;
        yield `s${this.pulled}`;
      }
    }
  }

  it("refuses an endless states set at 4097, not after reading it forever", () => {
    const states = new Endless(["a"]);
    expect(() => new DFA(states, new Set(["x"]), new Map(), "a", new Set())).toThrow("at most 4096 states");
    expect(states.pulled).toBe(4097);
  });

  it("does the same for the alphabet, accepting states and transitions", () => {
    const alphabet = new Endless(["x"]);
    expect(() => new DFA(new Set(["a"]), alphabet, new Map(), "a", new Set())).toThrow("at most 256 symbols");
    expect(alphabet.pulled).toBe(257);
    const accepting = new Endless();
    expect(() => new DFA(new Set(["a"]), new Set(["x"]), new Map(), "a", accepting)).toThrow("at most 4096 states");
    class EndlessMap extends Map<string, string> {
      override *[Symbol.iterator](): MapIterator<[string, string]> {
        for (;;) yield [transitionKey("a", "x"), "a"];
      }
    }
    expect(() => new DFA(new Set(["a"]), new Set(["x"]), new EndlessMap(), "a", new Set())).toThrow("transitions");
    expect(() => new DFA(new Set(["a"]), new Set(["x"]), new Map(), "a", new Set(), new EndlessMap() as never))
      .toThrow("transitions");
  });
});

describe("a DFA takes only string transition keys and targets", () => {
  it("refuses an object key that could answer split() differently each time", () => {
    let calls = 0;
    const shifty = { split: () => (++calls === 1 ? ["a", "x"] : ["c", "x"]) };
    const transitions = new Map<unknown, unknown>([[shifty, "b"]]);
    expect(() => new DFA(new Set(["a", "b", "c"]), new Set(["x"]), transitions as never, "a", new Set()))
      .toThrow("must be strings");
    expect(calls).toBe(0);
    const numeric = new Map<unknown, unknown>([[transitionKey("a", "x"), 7]]);
    expect(() => new DFA(new Set(["a"]), new Set(["x"]), numeric as never, "a", new Set())).toThrow("must be strings");
  });
});
