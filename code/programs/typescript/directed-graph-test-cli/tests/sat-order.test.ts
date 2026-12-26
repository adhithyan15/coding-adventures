/**
 * sat-order.test.ts -- a SAT solver as an independent judge of orders
 * ===================================================================
 *
 * The contract's claim `cycle_exactly_when_there_is_no_order` says:
 *
 *     has_cycle(g)  <=>  topological_sort(g) fails with CYCLE
 *
 * The property tests check it against a brute-force model. This file checks
 * it a third way, with a SAT solver (VER31d F5d): the question "does this
 * graph have a topological order?" is written as a Boolean formula, and the
 * repository's own CDCL solver (`test-bootstrap`'s `sat.ts`) decides it. The
 * solver knows nothing about graphs, so it cannot share a bug with the
 * package.
 *
 * The encoding. For every ordered pair of distinct nodes (i, j) there is one
 * Boolean variable
 *
 *     before[i][j]   "i comes before j in the order"
 *
 * and three kinds of clauses say what an order is:
 *
 *     totality      before[i][j] OR  before[j][i]          one of them comes first
 *     antisymmetry  NOT before[i][j] OR NOT before[j][i]   not both
 *     transitivity  NOT before[i][j] OR NOT before[j][k] OR before[i][k]
 *
 * and one clause per edge a -> b says the edge points forward:
 *
 *     edge          before[a][b]
 *
 * Any assignment that satisfies every clause IS a topological order, and any
 * topological order gives a satisfying assignment. So the formula is
 * satisfiable exactly when the graph has no cycle. With n nodes the formula
 * has n(n-1) variables and about n^3 clauses, fine for the six-name graphs
 * used here.
 *
 * Two checks per graph:
 *
 *   1. satisfiable(formula)  ==  not g.hasCycle()
 *   2. when the package returns an order, pinning the solver to THAT order
 *      (unit clauses) must still be satisfiable: the solver confirms the
 *      package's answer, not just its existence.
 */

import {
  describe,
  it,
  expect,
  assertProperty,
  CnfBuilder,
  makeLit,
  type Lit,
} from "@coding-adventures/test-bootstrap";
import type { Graph } from "@coding-adventures/directed-graph/src/index.js";
import { build, genOps } from "./graph-model.js";

/** The formula for one graph, and a way to name its variables. */
interface OrderFormula {
  builder: CnfBuilder;
  before: (a: string, b: string) => Lit;
}

/** Builds the order formula of `g`, optionally pinned to a given order.
 * `omitTransitivity` exists only for the negative control below. */
function orderFormula(g: Graph, pinned?: readonly string[], omitTransitivity = false): OrderFormula {
  const builder = new CnfBuilder();
  const nodes = [...g.nodes()];
  const index = new Map(nodes.map((n, i) => [n, i] as const));
  const vars: number[][] = nodes.map(() => nodes.map(() => -1));
  for (let i = 0; i < nodes.length; i++) {
    for (let j = 0; j < nodes.length; j++) if (i !== j) vars[i][j] = builder.newVar();
  }
  const lit = (i: number, j: number, positive = true): Lit => makeLit(vars[i][j], !positive);
  const before = (a: string, b: string): Lit => lit(index.get(a) as number, index.get(b) as number);

  for (let i = 0; i < nodes.length; i++) {
    for (let j = i + 1; j < nodes.length; j++) {
      builder.addClause([lit(i, j), lit(j, i)]); // totality
      builder.addClause([lit(i, j, false), lit(j, i, false)]); // antisymmetry
    }
  }
  for (let i = 0; i < nodes.length && !omitTransitivity; i++) {
    for (let j = 0; j < nodes.length; j++) {
      for (let k = 0; k < nodes.length; k++) {
        if (i === j || j === k || i === k) continue;
        builder.addClause([lit(i, j, false), lit(j, k, false), lit(i, k)]); // transitivity
      }
    }
  }
  for (const [a, b] of g.edges()) builder.addClause([before(a, b)]); // every edge forward

  if (pinned !== undefined) {
    // A pinned order must be a permutation of the nodes; anything else is a
    // failure of the package, reported plainly instead of as a bad literal.
    if (pinned.length !== nodes.length || new Set(pinned).size !== nodes.length || !pinned.every((n) => index.has(n))) {
      throw new Error("the order is not a permutation of the graph's nodes");
    }
    for (let p = 0; p + 1 < pinned.length; p++) builder.addClause([before(pinned[p], pinned[p + 1])]);
  }
  return { builder, before };
}

function satisfiable(f: OrderFormula): boolean {
  const result = f.builder.getSolver().solve();
  if (result === "unknown") throw new Error("solver gave up on a tiny formula");
  return result === "sat";
}

const CASES = { numTests: 300, seed: 0x5a7_0002n };

describe("a SAT solver agrees with the package about orders", () => {
  it("the order formula is satisfiable exactly when the graph has no cycle", () => {
    assertProperty(genOps(20), (ops) => {
      const g = build(ops);
      return satisfiable(orderFormula(g)) === !g.hasCycle();
    }, CASES);
  });

  it("the solver accepts the very order the package returned", () => {
    assertProperty(genOps(20), (ops) => {
      const g = build(ops);
      if (g.hasCycle()) return true;
      return satisfiable(orderFormula(g, g.topologicalSort()));
    }, CASES);
  });
});

describe("the encoding is not vacuous", () => {
  it("a two-node cycle is unsatisfiable and a chain is satisfiable", () => {
    const cycle = build([
      { kind: "edge", a: "a", b: "b", w: 1 },
      { kind: "edge", a: "b", b: "a", w: 1 },
    ]);
    const chain = build([
      { kind: "edge", a: "a", b: "b", w: 1 },
      { kind: "edge", a: "b", b: "c", w: 1 },
    ]);
    expect(satisfiable(orderFormula(cycle))).toBe(false);
    expect(satisfiable(orderFormula(chain))).toBe(true);
  });

  it("pinning a wrong order is unsatisfiable", () => {
    // Negative control for the second check: the edge a -> b with the order
    // [b, a] must be refused, or the check above proves nothing.
    const g = build([{ kind: "edge", a: "a", b: "b", w: 1 }]);
    expect(satisfiable(orderFormula(g, ["a", "b"]))).toBe(true);
    expect(satisfiable(orderFormula(g, ["b", "a"]))).toBe(false);
  });

  it("dropping transitivity would accept a three-node cycle, so it matters", () => {
    // a -> b -> c -> a is refused only because of the transitivity clauses:
    // without them, before[a][b], before[b][c], before[c][a] fit together.
    const g = build([
      { kind: "edge", a: "a", b: "b", w: 1 },
      { kind: "edge", a: "b", b: "c", w: 1 },
      { kind: "edge", a: "c", b: "a", w: 1 },
    ]);
    expect(satisfiable(orderFormula(g))).toBe(false);
    expect(satisfiable(orderFormula(g, undefined, true))).toBe(true);
  });

  it("refuses a pinned order that is not a permutation", () => {
    const g = build([{ kind: "edge", a: "a", b: "b", w: 1 }]);
    let caught: unknown;
    try {
      orderFormula(g, ["a", "a"]);
    } catch (error) {
      caught = error;
    }
    expect(caught instanceof Error).toBe(true);
  });
});
