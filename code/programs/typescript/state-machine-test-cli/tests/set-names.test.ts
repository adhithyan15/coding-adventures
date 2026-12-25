/**
 * Merged states get *names*, and two different sets must never get one name.
 *
 * Subset construction and minimisation both build new states out of old ones
 * and call each new state after its members. If two different sets of members
 * print the same, the two states silently become one and the machine starts to
 * accept a different language. These are the regression tests for that
 * (issue #22603, items 1 and 2).
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { DFA } from "@coding-adventures/state-machine/src/dfa.js";
import { minimize } from "@coding-adventures/state-machine/src/minimize.js";
import { NFA, stateSetName } from "@coding-adventures/state-machine/src/nfa.js";
import { transitionKey } from "@coding-adventures/state-machine/src/types.js";

describe("state set names are injective", () => {
  it("escapes the separator characters inside a member name", () => {
    expect(stateSetName(new Set(["a,b"]))).toBe("{a\\,b}");
    expect(stateSetName(new Set(["b", "a"]))).toBe("{a,b}");
    expect(stateSetName(new Set(["{x}", "\\"]))).toBe("{\\\\,\\{x\\}}");
  });

  it("toDfa keeps {\"a,b\"} and {\"a\",\"b\"} apart", () => {
    const nfa = new NFA(
      new Set(["s", "a,b", "a", "b", "f"]),
      new Set(["x", "y"]),
      new Map([
        [transitionKey("s", "x"), new Set(["a,b"])],
        [transitionKey("s", "y"), new Set(["a", "b"])],
        [transitionKey("a", "x"), new Set(["f"])],
      ]),
      "s",
      new Set(["f"]),
    );
    expect(nfa.accepts(["y", "x"])).toBe(true);
    expect(nfa.toDfa().accepts(["y", "x"])).toBe(true);
    expect(nfa.toDfa().accepts(["x", "x"])).toBe(false);
  });

  it("minimize refuses a merged name that another state already has", () => {
    // p and q are equivalent, so they merge into "{p,q}" -- but a state that
    // is *not* equivalent to them is already called exactly that.
    const dfa = new DFA(
      new Set(["i", "p", "q", "{p,q}"]),
      new Set(["a", "b"]),
      new Map([
        [transitionKey("i", "a"), "p"],
        [transitionKey("i", "b"), "{p,q}"],
        [transitionKey("p", "a"), "q"],
        [transitionKey("q", "a"), "p"],
      ]),
      "i",
      new Set(["p", "q", "{p,q}"]),
    );
    expect(() => minimize(dfa)).toThrow(/NAME_COLLISION/);
  });
});
