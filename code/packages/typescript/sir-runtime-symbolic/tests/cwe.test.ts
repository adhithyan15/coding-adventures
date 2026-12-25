/**
 * Hostile terms and rules, by CWE class.
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  MAX_TERM_DEPTH,
  apply,
  blank,
  int,
  isDepthLimitError,
  isRewriteCycleError,
  named,
  replaceAll,
  replaceRepeated,
  rule,
  sym,
  unwrap,
  type IRNode,
} from "../src/index.js";

const x = named("x", blank());
const f = sym("f");
const g = sym("g");

const tower = (levels: number): IRNode => {
  let term: IRNode = int(0);
  for (let i = 0; i < levels; i += 1) term = apply(f, [term]);
  return term;
};

describe("CWE-674: very deep terms", () => {
  it("CWE-674: reports a 100,000 level term instead of overflowing", () => {
    const deep = tower(100_000);
    for (const result of [replaceAll(deep, []), replaceRepeated(deep, [])]) {
      expect(isDepthLimitError(result)).toBe(true);
      expect(() => unwrap(result)).toThrow("depth-limit");
    }
    expect(MAX_TERM_DEPTH).toBe(512);
  });
});

describe("CWE-835 and CWE-776: rules that never settle", () => {
  it("CWE-835: stops two rules that undo each other", () => {
    const rules = [rule(apply(f, [x]), apply(g, [x])), rule(apply(g, [x]), apply(f, [x]))];
    expect(isRewriteCycleError(replaceRepeated(apply(f, [int(1)]), rules))).toBe(true);
  });

  it("CWE-776: stops a rule that doubles the term every time it fires", () => {
    const doubling = rule(apply(f, [x]), apply(f, [apply(g, [x, x])]));
    const result = replaceRepeated(apply(f, [int(1)]), [doubling]);
    expect(isRewriteCycleError(result) || isDepthLimitError(result)).toBe(true);
  });
});
