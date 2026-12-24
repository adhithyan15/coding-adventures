/**
 * NUL separates the two halves of a transition key, so it may not appear in a
 * name (issue #22603, item 7). Otherwise ("a", "b\0c") and ("a\0b", "c") are
 * the same key.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { DFA } from "@coding-adventures/state-machine/src/dfa.js";
import { ModalStateMachine } from "@coding-adventures/state-machine/src/modal.js";
import { NFA } from "@coding-adventures/state-machine/src/nfa.js";
import { PushdownAutomaton } from "@coding-adventures/state-machine/src/pda.js";
import { transitionKey } from "@coding-adventures/state-machine/src/types.js";

const NUL = /NUL/;
const MALFORMED = /Malformed transition key/;
const one = (name: string) => new Set([name]);

function dfa(state: string, symbol: string, keys: Array<[string, string]> = []): DFA {
  return new DFA(one(state), one(symbol), new Map(keys), state, new Set());
}

describe("NUL is refused in names", () => {
  it("in transitionKey", () => {
    expect(() => transitionKey("a\0b", "c")).toThrow(NUL);
    expect(() => transitionKey("a", "b\0c")).toThrow(NUL);
  });

  it("in DFA and NFA states and symbols", () => {
    expect(() => dfa("a\0b", "c")).toThrow(NUL);
    expect(() => dfa("a", "b\0c")).toThrow(NUL);
    expect(() => new NFA(one("a\0b"), one("c"), new Map(), "a\0b", new Set())).toThrow(NUL);
    expect(() => new NFA(one("a"), one("b\0c"), new Map(), "a", new Set())).toThrow(NUL);
  });

  it("in PDA states, input symbols and stack symbols", () => {
    const pda = (state: string, input: string, stack: string) =>
      new PushdownAutomaton(one(state), one(input), one(stack), [], state, stack, new Set());
    expect(() => pda("a\0b", "x", "$")).toThrow(NUL);
    expect(() => pda("a", "x\0y", "$")).toThrow(NUL);
    expect(() => pda("a", "x", "$\0")).toThrow(NUL);
  });

  it("in mode names", () => {
    expect(
      () => new ModalStateMachine(new Map([["m\0n", dfa("a", "c")]]), new Map(), "m\0n"),
    ).toThrow(NUL);
  });
});

describe("a key that is not one (state, symbol) pair is refused", () => {
  // With no NUL at all, the old split gave source "" and the whole key as event.
  it("DFA", () => {
    expect(() => new DFA(new Set(["", "q"]), one("x"), new Map([["x", "q"]]), "q", new Set()))
      .toThrow(MALFORMED);
    expect(() => dfa("a", "c", [["a\0c\0d", "a"]])).toThrow(MALFORMED);
  });

  it("NFA", () => {
    expect(
      () => new NFA(new Set(["", "q"]), one("x"), new Map([["x", one("q")]]), "q", new Set()),
    ).toThrow(MALFORMED);
  });

  it("modal switches", () => {
    const modes = new Map([["", dfa("a", "c")], ["m", dfa("a", "c")]]);
    expect(() => new ModalStateMachine(modes, new Map([["go", "m"]]), "m")).toThrow(MALFORMED);
    expect(() => new ModalStateMachine(modes, new Map([["m\0g\0h", "m"]]), "m"))
      .toThrow(MALFORMED);
  });
});
