/**
 * Errors are a code and a fixed message; they never repeat the input
 * (issue #22603; CWE-209).
 *
 * Every test builds its bad input around one marker word and then checks that
 * the word cannot be found in anything an error prints by itself. It is still
 * there in `error.value`, for someone who asks.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  DFA,
  ModalStateMachine,
  NFA,
  PushdownAutomaton,
  SmError,
  StateMachineError,
  minimize,
  transitionKey,
} from "@coding-adventures/state-machine/src/index.js";

const MARK = "s3cr3t-token";

function caught(run: () => unknown): StateMachineError {
  try {
    run();
  } catch (error) {
    return error as StateMachineError;
  }
  throw new Error("expected an error");
}

const one = (...names: string[]) => new Set(names);
const dfa = () =>
  new DFA(one("s", "t"), one("a", "b"), new Map([[transitionKey("s", "a"), "t"]]), "s", one("t"));
const nfa = () => new NFA(one("s"), one("a"), new Map(), "s", one());
const pda = () => new PushdownAutomaton(one("q"), one("a"), one("$"), [], "q", "$", one());

const key = transitionKey("s", "a");

const CASES: Array<[string, SmError, () => unknown]> = [
  ["DFA initial", SmError.UNKNOWN_STATE, () => new DFA(one("s"), one("a"), new Map(), MARK, one())],
  ["DFA accepting", SmError.UNKNOWN_STATE, () => new DFA(one("s"), one("a"), new Map(), "s", one(MARK))],
  ["DFA source", SmError.UNKNOWN_STATE, () => new DFA(one("s"), one("a"), new Map([[transitionKey(MARK, "a"), "s"]]), "s", one())],
  ["DFA event", SmError.UNKNOWN_SYMBOL, () => new DFA(one("s"), one("a"), new Map([[transitionKey("s", MARK), "s"]]), "s", one())],
  ["DFA target", SmError.UNKNOWN_STATE, () => new DFA(one("s"), one("a"), new Map([[key, MARK]]), "s", one())],
  ["DFA action", SmError.NO_TRANSITION, () => new DFA(one("s", MARK), one("a"), new Map(), "s", one(), new Map([[transitionKey(MARK, "a"), () => {}]]))],
  ["DFA process symbol", SmError.UNKNOWN_SYMBOL, () => dfa().process(MARK)],
  ["DFA accepts symbol", SmError.UNKNOWN_SYMBOL, () => dfa().accepts([MARK])],
  ["DFA no rule", SmError.NO_TRANSITION, () => dfa().process("b")],
  ["NFA initial", SmError.UNKNOWN_STATE, () => new NFA(one("s"), one("a"), new Map(), MARK, one())],
  ["NFA accepting", SmError.UNKNOWN_STATE, () => new NFA(one("s"), one("a"), new Map(), "s", one(MARK))],
  ["NFA source", SmError.UNKNOWN_STATE, () => new NFA(one("s"), one("a"), new Map([[transitionKey(MARK, "a"), one("s")]]), "s", one())],
  ["NFA event", SmError.UNKNOWN_SYMBOL, () => new NFA(one("s"), one("a"), new Map([[transitionKey("s", MARK), one("s")]]), "s", one())],
  ["NFA target", SmError.UNKNOWN_STATE, () => new NFA(one("s"), one("a"), new Map([[key, one(MARK)]]), "s", one())],
  ["NFA process", SmError.UNKNOWN_SYMBOL, () => nfa().process(MARK)],
  ["NFA accepts", SmError.UNKNOWN_SYMBOL, () => nfa().accepts([MARK])],
  ["PDA initial", SmError.UNKNOWN_STATE, () => new PushdownAutomaton(one("q"), one(), one("$"), [], MARK, "$", one())],
  ["PDA initial stack", SmError.UNKNOWN_STACK_SYMBOL, () => new PushdownAutomaton(one("q"), one(), one("$"), [], "q", MARK, one())],
  ["PDA rule", SmError.UNKNOWN_STATE, () => new PushdownAutomaton(one("q"), one("a"), one("$"), [{ source: MARK, event: "a", stackRead: "$", target: "q", stackPush: [] }], "q", "$", one())],
  ["PDA duplicate", SmError.DUPLICATE_TRANSITION, () => {
    const rule = { source: MARK, event: "a", stackRead: "$", target: MARK, stackPush: [] };
    return new PushdownAutomaton(one(MARK), one("a"), one("$"), [rule, rule], MARK, "$", one());
  }],
  ["PDA no rule", SmError.NO_TRANSITION, () => pda().process(MARK)],
  ["mode initial", SmError.UNKNOWN_MODE, () => new ModalStateMachine(new Map([["m", dfa()]]), new Map(), MARK)],
  ["mode source", SmError.UNKNOWN_MODE, () => new ModalStateMachine(new Map([["m", dfa()]]), new Map([[transitionKey(MARK, "go"), "m"]]), "m")],
  ["mode target", SmError.UNKNOWN_MODE, () => new ModalStateMachine(new Map([["m", dfa()]]), new Map([[transitionKey("m", "go"), MARK]]), "m")],
  ["mode switch", SmError.NO_TRANSITION, () => new ModalStateMachine(new Map([["m", dfa()]]), new Map(), "m").switchMode(MARK)],
  ["NUL name", SmError.INVALID_NAME, () => transitionKey(`${MARK}\0`, "a")],
];

describe("errors carry a code and a fixed message", () => {
  for (const [label, code, run] of CASES) {
    it(`${label}: ${code}, and the input is not echoed`, () => {
      const error = caught(run);
      expect(error instanceof StateMachineError).toBe(true);
      expect(error.code).toBe(code);
      expect(error.message.includes(MARK)).toBe(false);
      expect(String(error.stack).includes(MARK)).toBe(false);
      expect(JSON.stringify(error).includes(MARK)).toBe(false);
      expect(Object.keys(error).includes("value")).toBe(false);
    });
  }

  it("keeps the offending input in a field", () => {
    expect(caught(() => dfa().process(MARK)).value).toBe(MARK);
  });

  it("lists the contract's cases in its order", () => {
    expect(Object.keys(SmError).length).toBe(26);
    expect(Object.keys(SmError)[0]).toBe("EMPTY_STATE_SET");
    expect(Object.keys(SmError)[25]).toBe("TABLE_LIMIT_EXCEEDED");
  });

  it("reports a minimisation name collision by code", () => {
    const clash = new DFA(
      one("i", "p", "q", "{p,q}"),
      one("a", "b"),
      new Map([
        [transitionKey("i", "a"), "p"],
        [transitionKey("i", "b"), "{p,q}"],
        [transitionKey("p", "a"), "q"],
        [transitionKey("q", "a"), "p"],
        [transitionKey("{p,q}", "b"), "i"],
      ]),
      "i",
      one("p", "q"),
    );
    expect(caught(() => minimize(clash)).code).toBe(SmError.NAME_COLLISION);
  });
});

describe("the trace never holds a function's source", () => {
  it("records null for an action without a name", () => {
    const machine = new DFA(
      one("s"),
      one("a"),
      new Map([[key, "s"]]),
      "s",
      one(),
      new Map([[key, () => void "s3cr3t-token"]]),
    );
    machine.process("a");
    expect(machine.trace[0].actionName).toBe(null);
    expect(JSON.stringify(machine.trace).includes(MARK)).toBe(false);
  });
});
