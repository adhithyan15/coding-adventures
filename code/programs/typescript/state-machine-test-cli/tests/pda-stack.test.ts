/**
 * The PDA's stack is bounded, and its trace does not copy it (issue #22603).
 *
 * These tests count symbols, never time.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  MAX_STACK_DEPTH,
  PushdownAutomaton,
  SmError,
  StackLimitError,
} from "@coding-adventures/state-machine/src/index.js";
import type { PDATraceEntry } from "@coding-adventures/state-machine/src/index.js";
import { push, toArray } from "@coding-adventures/state-machine/src/stack.js";

const one = (...names: string[]) => new Set(names);
const a = (count: number) => new Array<string>(count).fill("a");

/** Every "a" adds one symbol; "b" adds `width` at once. */
function counter(width = 2): PushdownAutomaton {
  return new PushdownAutomaton(
    one("q"),
    one("a", "b"),
    one("$"),
    [
      { source: "q", event: "a", stackRead: "$", target: "q", stackPush: ["$", "$"] },
      { source: "q", event: "b", stackRead: "$", target: "q", stackPush: new Array(width).fill("$") },
    ],
    "q",
    "$",
    one("q"),
  );
}

/** At end of input, each "$" turns into many "x"s: the stack grows by moves. */
function exploder(): PushdownAutomaton {
  return new PushdownAutomaton(
    one("p", "q", "r"),
    one(),
    one("$", "x", "y"),
    [
      { source: "p", event: null, stackRead: "$", target: "q", stackPush: new Array(40_000).fill("x") },
      { source: "q", event: null, stackRead: "x", target: "r", stackPush: new Array(40_000).fill("y") },
    ],
    "p",
    "$",
    one("r"),
  );
}

function code(run: () => unknown): string {
  try {
    run();
  } catch (error) {
    return (error as { code?: string }).code ?? "uncoded";
  }
  return "accepted";
}

describe("the stack depth limit", () => {
  it("allows exactly 65,536 symbols", () => {
    expect(MAX_STACK_DEPTH).toBe(65_536);
    const machine = counter();
    expect(machine.accepts(a(65_535))).toBe(true);
    expect(code(() => machine.accepts(a(65_536)))).toBe(SmError.STACK_LIMIT_EXCEEDED);
  });

  it("is refused by process without changing the machine", () => {
    const machine = counter(65_536);
    machine.process("b");
    expect(machine.stack.length).toBe(65_536);
    let thrown: unknown;
    try {
      machine.process("a");
    } catch (error) {
      thrown = error;
    }
    expect(thrown instanceof StackLimitError).toBe(true);
    expect(machine.stack.length).toBe(65_536);
    expect(machine.trace.length).toBe(1);
  });

  it("is refused by processSequence", () => {
    expect(code(() => counter(65_537).processSequence(["b"]))).toBe(SmError.STACK_LIMIT_EXCEEDED);
  });

  it("applies to end-of-input moves", () => {
    expect(code(() => exploder().accepts([]))).toBe(SmError.STACK_LIMIT_EXCEEDED);
    expect(code(() => exploder().processSequence([]))).toBe(SmError.STACK_LIMIT_EXCEEDED);
  });
});

/** The symbols an entry actually holds: stored arrays, not derived ones. */
function retained(entry: PDATraceEntry): number {
  return Object.values(Object.getOwnPropertyDescriptors(entry))
    .map((descriptor) => (Array.isArray(descriptor.value) ? descriptor.value.length : 0))
    .reduce((sum, length) => sum + length, 0);
}

describe("trace memory", () => {
  it("does not store a copy of the stack in each entry", () => {
    const trace = counter().processSequence(a(2_000));
    const total = trace.reduce((sum, entry) => sum + retained(entry), 0);
    // Two pushed symbols per step, not 1 + 2 + ... + 2,001.
    expect(total).toBe(4_000);
    expect(trace[0].stackPush === trace[1_999].stackPush).toBe(true);
  });

  it("still gives the whole stack after each step", () => {
    const trace = counter().processSequence(a(3));
    expect(trace.map((entry) => entry.stackAfter)).toEqual([
      ["$", "$"],
      ["$", "$", "$"],
      ["$", "$", "$", "$"],
    ]);
    expect(Object.isFrozen(trace[0])).toBe(true);
    expect(Object.isFrozen(trace[0].stackAfter)).toBe(true);
  });

  it("leaves the stacks out of a printed trace, which stays linear", () => {
    const short = JSON.stringify(counter().processSequence(a(2_500))).length;
    const trace = counter().processSequence(a(5_000));
    const long = JSON.stringify(trace).length;
    // About 100 characters a step; with stacks it was over 50 million.
    expect(long < 5_000 * 120).toBe(true);
    expect(long < 2.1 * short).toBe(true);
    expect(Object.keys(trace[0]).includes("stackAfter")).toBe(false);
    expect(trace[4_999].stackAfter.length).toBe(5_001);
  });

  it("shares what two stacks have in common", () => {
    const base = push(push(null, "$"), "x");
    const taller = push(base, "y");
    expect(taller.below === base).toBe(true);
    expect(toArray(taller)).toEqual(["$", "x", "y"]);
    expect(toArray(null)).toEqual([]);
  });
});
