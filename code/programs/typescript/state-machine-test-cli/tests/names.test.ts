/**
 * Names: not empty, bounded in bytes, and ordered by their UTF-8 bytes
 * (issue #22603). The limits are the Warrant contract's: 4,096 bytes for one
 * name and 4,194,304 for all the names of a definition.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  DFA,
  MAX_DEFINITION_BYTES,
  MAX_NAME_BYTES,
  ModalStateMachine,
  NFA,
  PushdownAutomaton,
  SmError,
  minimize,
  stateSetName,
  transitionKey,
} from "@coding-adventures/state-machine/src/index.js";

/** The code an operation is refused with, or "accepted". */
function code(run: () => unknown): string {
  try {
    run();
  } catch (error) {
    return (error as { code?: string }).code ?? "uncoded";
  }
  return "accepted";
}

const one = (...names: string[]) => new Set(names);
const state = (name: string) => new DFA(one(name), one("a"), new Map(), name, one());

/** Each way to introduce a name, by kind. */
const KINDS: Array<[string, (name: string) => unknown]> = [
  ["DFA state", (n) => state(n)],
  ["DFA symbol", (n) => new DFA(one("s"), one(n), new Map(), "s", one())],
  ["NFA state", (n) => new NFA(one(n), one("a"), new Map(), n, one())],
  ["PDA state", (n) => new PushdownAutomaton(one(n), one(), one("$"), [], n, "$", one())],
  ["PDA input symbol", (n) => new PushdownAutomaton(one("q"), one(n), one("$"), [], "q", "$", one())],
  ["PDA stack symbol", (n) => new PushdownAutomaton(one("q"), one(), one(n), [], "q", n, one())],
  ["mode", (n) => new ModalStateMachine(new Map([[n, state("s")]]), new Map(), n)],
  ["mode trigger", (n) => new ModalStateMachine(new Map([["m", state("s")]]), new Map([[transitionKey("m", n), "m"]]), "m")],
];

describe("each name", () => {
  for (const [kind, make] of KINDS) {
    it(`${kind}: empty and lone surrogates are refused`, () => {
      expect(code(() => make(""))).toBe(SmError.INVALID_NAME);
      expect(code(() => make("\uD800"))).toBe(SmError.INVALID_NAME);
    });

    it(`${kind}: at most 4096 bytes of UTF-8`, () => {
      expect(MAX_NAME_BYTES).toBe(4096);
      // Two bytes each: 2048 of them fit exactly, one more byte does not.
      expect(code(() => make("é".repeat(2048)))).toBe("accepted");
      expect(code(() => make("é".repeat(2048) + "x"))).toBe(SmError.NAME_LIMIT_EXCEEDED);
      expect(code(() => make("x".repeat(100_000)))).toBe(SmError.NAME_LIMIT_EXCEEDED);
    });
  }

  it("counts three and four byte characters", () => {
    expect(code(() => state("\u20AC".repeat(1365)))).toBe("accepted");
    expect(code(() => state("\u20AC".repeat(1366)))).toBe(SmError.NAME_LIMIT_EXCEEDED);
    expect(code(() => state("\u{1F600}".repeat(1024)))).toBe("accepted");
    expect(code(() => state("\u{1F600}".repeat(1025)))).toBe(SmError.NAME_LIMIT_EXCEEDED);
  });

  it("checks action names too", () => {
    const action = () => {};
    Object.defineProperty(action, "name", { value: "x".repeat(4097) });
    const key = transitionKey("s", "a");
    expect(
      code(() => new DFA(one("s"), one("a"), new Map([[key, "s"]]), "s", one(), new Map([[key, action]]))),
    ).toBe(SmError.NAME_LIMIT_EXCEEDED);
  });
});

describe("all the names of a definition", () => {
  const long = (i: number) => String(i).padStart(4096, "x");
  const states = (count: number) => new Set(Array.from({ length: count }, (_, i) => long(i)));

  it("may not exceed 4 MiB together", () => {
    expect(MAX_DEFINITION_BYTES).toBe(4_194_304);
    // 1023 states, and the initial one named once more, are exactly 4 MiB.
    const full = new DFA(states(1023), one(), new Map(), long(0), one());
    expect(full.definitionBytes).toBe(MAX_DEFINITION_BYTES);
    expect(code(() => new DFA(states(1024), one(), new Map(), long(0), one()))).toBe(
      SmError.DEFINITION_LIMIT_EXCEEDED,
    );
  });

  it("counts the machines of every mode", () => {
    const half = new DFA(states(600), one(), new Map(), long(0), one());
    expect(
      code(() => new ModalStateMachine(new Map([["a", half], ["b", half]]), new Map(), "a")),
    ).toBe(SmError.DEFINITION_LIMIT_EXCEEDED);
  });

  it("bounds what minimisation would write", () => {
    // 41 equivalent states merge into one with a name of about 4 KiB, which
    // every one of 1100 distinct states then points at.
    const merged = Array.from({ length: 41 }, (_, i) => `m${i}`.padEnd(98, "x"));
    const chain = Array.from({ length: 1100 }, (_, i) => `c${i}`);
    const symbols = ["a", "b"];
    const rules = new Map<string, string>();
    for (const m of merged) rules.set(transitionKey(m, "a"), m);
    chain.forEach((c, i) => {
      rules.set(transitionKey(c, "a"), chain[i + 1] ?? merged[0]);
      rules.set(transitionKey(c, "b"), merged[i % merged.length]);
    });
    const big = new DFA(new Set([...chain, ...merged]), new Set(symbols), rules, "c0", new Set(merged));
    expect(code(() => minimize(big))).toBe(SmError.DEFINITION_LIMIT_EXCEEDED);
  });
});

describe("a state set name", () => {
  it("may not exceed the name limit", () => {
    expect(code(() => stateSetName(one("x".repeat(4094))))).toBe("accepted");
    expect(code(() => stateSetName(one("x".repeat(4095))))).toBe(SmError.NAME_LIMIT_EXCEEDED);
    const many = new Set(Array.from({ length: 4097 }, (_, i) => `${i}`));
    expect(code(() => stateSetName(many))).toBe(SmError.NAME_LIMIT_EXCEEDED);
  });
});

describe("order is by UTF-8 bytes, not UTF-16 units", () => {
  // UTF-16 puts the emoji (D83D) before U+FFFD; UTF-8 (F0 after EF) does not.
  const low = "\uFFFD";
  const high = "\u{1F600}";

  it("in set names", () => {
    expect(stateSetName(one(high, low))).toBe(`{${low},${high}}`);
    expect(stateSetName(one("ab", "a", high + "b", high))).toBe(`{a,ab,${high},${high}b}`);
  });

  it("in tables, warnings and drawings", () => {
    const machine = new DFA(one(high, low), one(high, low), new Map(), low, one());
    expect(machine.toTable()[0]).toEqual(["State", low, high]);
    expect(machine.toTable()[1][0]).toBe(low);
    expect(machine.toDot().indexOf(`"${low}" [`) < machine.toDot().indexOf(`"${high}" [`)).toBe(true);
    expect(machine.validate()[1].includes(`(${low}, ${low}), (${low}, ${high})`)).toBe(true);
  });

  it("in a minimised machine's merged names", () => {
    const rules = new Map([
      [transitionKey("s", "a"), low],
      [transitionKey("s", "b"), high],
      [transitionKey(low, "a"), low],
      [transitionKey(high, "a"), high],
    ]);
    const small = minimize(new DFA(one("s", low, high), one("a", "b"), rules, "s", one(low, high)));
    expect(small.states.has(`{${low},${high}}`)).toBe(true);
  });
});
