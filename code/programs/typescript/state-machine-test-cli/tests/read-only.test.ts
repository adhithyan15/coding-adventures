/**
 * What a machine hands out cannot be used to change it (issue #22603).
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  DFA,
  ModalStateMachine,
  NFA,
  PushdownAutomaton,
  minimize,
  transitionKey,
} from "@coding-adventures/state-machine/src/index.js";

const one = (...names: string[]) => new Set(names);
const dfa = () =>
  new DFA(one("s"), one("a"), new Map([[transitionKey("s", "a"), "s"]]), "s", one("s"));
const nfa = () =>
  new NFA(one("s", "t"), one("a"), new Map([[transitionKey("s", "a"), one("t")]]), "s", one("t"));
const pda = () => new PushdownAutomaton(one("q"), one("a"), one("$"), [], "q", "$", one());

/** Try all three mutators, then the back door. */
function attack(view: ReadonlySet<string>): void {
  const set = view as Set<string>;
  expect(() => set.add("intruder")).toThrow(/read-only/);
  expect(() => set.delete("s")).toThrow(/read-only/);
  expect(() => set.clear()).toThrow(/read-only/);
  expect(Object.isFrozen(set)).toBe(true);
  Set.prototype.add.call(set, "intruder");
}

describe("DFA sets", () => {
  it("cannot be used to change the machine", () => {
    const machine = dfa();
    attack(machine.states);
    attack(machine.alphabet);
    attack(machine.accepting);
    expect(() => machine.process("intruder")).toThrow(/not in the alphabet/);
    expect(machine.isComplete()).toBe(true);
    expect(machine.toTable()).toEqual([["State", "a"], ["s", "s"]]);
  });

  it("makes a new copy for every get", () => {
    const machine = dfa();
    expect(machine.states === machine.states).toBe(false);
    expect(new Set(machine.states)).toEqual(one("s"));
  });

  it("cannot have minimize fooled by editing a copy", () => {
    const machine = new DFA(
      one("p", "q"),
      one("a"),
      new Map([
        [transitionKey("p", "a"), "q"],
        [transitionKey("q", "a"), "p"],
      ]),
      "p",
      one("q"),
    );
    Set.prototype.add.call(machine.accepting, "p");
    Set.prototype.add.call(machine.states, "intruder");
    Set.prototype.add.call(machine.alphabet, "intruder");
    expect([...machine.accepting]).toEqual(["q"]);
    const small = minimize(machine);
    expect(small.accepts([])).toBe(false);
    expect(small.states.size).toBe(2);
    expect([...small.alphabet]).toEqual(["a"]);
  });

  it("is minimised from its own data, not from its getters", () => {
    const machine = dfa();
    for (const name of ["states", "alphabet", "accepting", "transitions"]) {
      Object.defineProperty(machine, name, {
        get: () => {
          throw new Error(`minimize read ${name}`);
        },
      });
    }
    expect(minimize(machine).accepts(["a"])).toBe(true);
  });

  it("records frozen trace entries", () => {
    const machine = dfa();
    machine.process("a");
    expect(Object.isFrozen(machine.trace[0])).toBe(true);
  });
});

describe("NFA sets", () => {
  it("cannot be used to change the machine", () => {
    const machine = nfa();
    attack(machine.states);
    attack(machine.alphabet);
    attack(machine.accepting);
    attack(machine.currentStates);
    expect(() => machine.process("intruder")).toThrow(/not in the alphabet/);
    expect(new Set(machine.toDfa().states)).toEqual(one("{s}", "{t}"));
  });

  it("returns read-only sets from process and processSequence", () => {
    const machine = nfa();
    const [[before, , after]] = machine.processSequence(["a"]);
    attack(before);
    attack(after);
    machine.reset();
    const current = machine.process("a");
    attack(current);
    machine.reset();
    expect([...machine.currentStates]).toEqual(["s"]);
    // The sets handed out earlier did not steer the machine.
    expect([...machine.process("a")]).toEqual(["t"]);
  });
});

describe("PDA and modal", () => {
  it("cannot be changed through the PDA's sets", () => {
    const machine = pda();
    attack(machine.states);
    attack(machine.inputAlphabet);
    attack(machine.stackAlphabet);
    expect(machine.accepts(["intruder"])).toBe(false);
  });

  it("records frozen mode switches", () => {
    const machine = new ModalStateMachine(
      new Map([["m", dfa()]]),
      new Map([[transitionKey("m", "go"), "m"]]),
      "m",
    );
    machine.switchMode("go");
    expect(Object.isFrozen(machine.modeTrace[0])).toBe(true);
  });
});
