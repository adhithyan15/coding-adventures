/**
 * property.test.ts -- the contract's claims, checked on generated graphs
 * =====================================================================
 *
 * `code/specs/contracts/directed-graph/directed-graph.warrant` ends with
 * twenty `claim` blocks: statements that must hold for EVERY graph, not just
 * the handful an example test builds. This file checks all twenty on many
 * generated graphs (VER31d F5a); each test names the claims it covers.
 *
 * How a property test works, in one picture:
 *
 *     seed ──▶ generator ──▶ graph #1 ──▶ claim holds?  yes
 *                       ──▶ graph #2 ──▶ claim holds?  yes
 *                       ...
 *                       ──▶ graph #k ──▶ claim holds?  NO ──▶ shrink to the
 *                                                          smallest failing
 *                                                          operation list
 *
 * The seed is fixed, so a run is reproducible: the same seed builds the same
 * graphs on every machine.
 *
 * Graphs are generated from operation lists (graph-model.ts), so every graph
 * checked is one that public operations can reach -- the claims' binders
 * range over exactly those graphs (contract section 2).
 */

import { describe, it, expect, Gen, assertProperty } from "@coding-adventures/test-bootstrap";
import {
  CycleError,
  EdgeLimitExceededError,
  Graph,
  InvalidNameError,
  NodeLimitExceededError,
  LabeledDirectedGraph,
  OutputLimitExceededError,
  toAsciiTable,
  toDot,
} from "@coding-adventures/directed-graph/src/index.js";
import {
  apply,
  build,
  genName,
  genOps,
  genWeight,
  Reference,
  sameMembers,
  type Op,
} from "./graph-model.js";

/** Enough cases to hit cycles, empty graphs and long chains many times over,
 * while the whole file still runs in about a second. */
const CASES = { numTests: 400, seed: 0x5eed_0001n };

/** A graph's observable state: its nodes and its weighted edges, in sorted
 * order so that two graphs with the same content compare equal. */
function snapshot(g: Graph): string {
  const nodes = [...g.nodes()].sort();
  const edges = g
    .edgesWeighted()
    .map(([a, b, w]) => `${a}>${b}@${w}`)
    .sort();
  return JSON.stringify({ nodes, edges });
}

/** Runs `fn` and returns the error it threw, or `undefined`. */
function thrown(fn: () => unknown): unknown {
  try {
    fn();
    return undefined;
  } catch (error) {
    return error;
  }
}

const genCase = <T>(extra: Gen<T>): Gen<{ ops: Op[]; x: T }> =>
  new Gen((rng) => ({ ops: genOps(24).sample(rng), x: extra.sample(rng) }));

describe("contract claims on generated graphs", () => {
  it("added_node_is_present", () => {
    assertProperty(genCase(genName), ({ ops, x }) => {
      const g = build(ops);
      g.addNode(x);
      return g.hasNode(x) && g.nodes().includes(x);
    }, CASES);
  });

  it("add_node_is_idempotent: adding a present node changes nothing", () => {
    assertProperty(genCase(genName), ({ ops, x }) => {
      const g = build(ops);
      g.addNode(x);
      const before = snapshot(g);
      g.addNode(x);
      return snapshot(g) === before;
    }, CASES);
  });

  it("removed_node_is_absent, and takes every edge touching it", () => {
    assertProperty(genCase(genName), ({ ops, x }) => {
      const g = build(ops);
      if (!g.hasNode(x)) return true;
      g.removeNode(x);
      return !g.hasNode(x) && g.edges().every(([a, b]) => a !== x && b !== x);
    }, CASES);
  });

  it("added_edge_is_present_with_its_weight", () => {
    const extra = new Gen((rng) => ({ a: genName.sample(rng), b: genName.sample(rng), w: genWeight.sample(rng) }));
    assertProperty(genCase(extra), ({ ops, x }) => {
      if (x.a === x.b) return true; // self-loops are refused on a plain graph
      const g = build(ops);
      g.addEdge(x.a, x.b, x.w);
      return g.hasEdge(x.a, x.b) && g.edgeWeight(x.a, x.b) === x.w;
    }, CASES);
  });

  it("remove_edge_keeps_every_node", () => {
    const extra = new Gen((rng) => ({ a: genName.sample(rng), b: genName.sample(rng) }));
    assertProperty(genCase(extra), ({ ops, x }) => {
      const g = build(ops);
      if (!g.hasEdge(x.a, x.b)) return true;
      const before = new Set(g.nodes());
      g.removeEdge(x.a, x.b);
      return sameMembers(before, g.nodes()) && !g.hasEdge(x.a, x.b);
    }, CASES);
  });

  it("a_new_edge_reaches_its_target", () => {
    const extra = new Gen((rng) => ({ a: genName.sample(rng), b: genName.sample(rng) }));
    assertProperty(genCase(extra), ({ ops, x }) => {
      if (x.a === x.b) return true;
      const g = build(ops);
      g.addEdge(x.a, x.b);
      return g.transitiveClosure(x.a).has(x.b);
    }, CASES);
  });

  it("nodes, edges, hasNode, hasEdge, successors and predecessors agree", () => {
    assertProperty(genOps(24), (ops) => {
      const g = build(ops);
      const ref = new Reference(g);
      for (const n of ref.nodes) {
        if (!g.hasNode(n)) return false;
        const out = ref.edges.filter(([a]) => a === n).map(([, b]) => b);
        const inn = ref.edges.filter(([, b]) => b === n).map(([a]) => a);
        if (!sameMembers(out, g.successors(n)) || !sameMembers(inn, g.predecessors(n))) return false;
      }
      return ref.edges.every(([a, b]) => ref.nodes.has(a) && ref.nodes.has(b) && g.hasEdge(a, b)) &&
        g.size === ref.nodes.size;
    }, CASES);
  });

  it("cycle_exactly_when_there_is_no_order, against a brute-force model", () => {
    assertProperty(genOps(24), (ops) => {
      const g = build(ops);
      const sortFailed = thrown(() => g.topologicalSort()) instanceof CycleError;
      return g.hasCycle() === sortFailed && g.hasCycle() === new Reference(g).hasCycle();
    }, CASES);
  });

  it("an order lists every node once and puts every edge forward", () => {
    // Stronger than the contract's an_order_lists_every_node_once_by_count:
    // it checks which nodes, not only how many, and that edges point forward.
    assertProperty(genOps(24), (ops) => {
      const g = build(ops);
      if (g.hasCycle()) return true;
      const order = g.topologicalSort();
      const at = new Map(order.map((n, i) => [n, i] as const));
      return order.length === g.size && sameMembers(order, g.nodes()) &&
        g.edges().every(([a, b]) => (at.get(a) as number) < (at.get(b) as number));
    }, CASES);
  });

  it("cycle_exactly_when_one_is_found, and the sort's error is CYCLE exactly then", () => {
    assertProperty(genOps(24), (ops) => {
      const g = build(ops);
      const found = g.findCycle() !== null;
      const error = thrown(() => g.topologicalSort());
      return g.hasCycle() === found && (error instanceof CycleError) === found &&
        (error === undefined || error instanceof CycleError);
    }, CASES);
  });

  it("a found cycle is closed, short enough, and every step is an edge", () => {
    // a_found_cycle_is_closed and every_step_of_a_found_cycle_is_an_edge.
    assertProperty(genOps(24), (ops) => {
      const g = build(ops);
      const c = g.findCycle();
      if (c === null) return true;
      if (c.length < 2 || c.length > g.size + 1 || c[0] !== c[c.length - 1]) return false;
      if (new Set(c.slice(0, -1)).size !== c.length - 1) return false; // each node once
      for (let i = 0; i + 1 < c.length; i++) if (!g.hasEdge(c[i], c[i + 1])) return false;
      return true;
    }, CASES);
  });

  it("closure and dependents equal brute-force reachability, never holding the start", () => {
    // closure_never_holds_the_start and dependents_never_hold_the_start, plus
    // exact agreement with the reference model.
    assertProperty(genCase(genName), ({ ops, x }) => {
      const g = build(ops);
      if (!g.hasNode(x)) return true;
      const ref = new Reference(g);
      const forward = ref.reachableFrom(x, true);
      const backward = ref.reachableFrom(x, false);
      forward.delete(x);
      backward.delete(x);
      const closure = g.transitiveClosure(x);
      const dependents = g.transitiveDependents(x);
      return !closure.has(x) && !dependents.has(x) &&
        sameMembers(closure, forward) && sameMembers(dependents, backward);
    }, CASES);
  });

  it("affected nodes are the known changed names plus their dependents", () => {
    // affected_is_no_larger_than_the_graph, and the exact set from section 6.
    const changed = Gen.list(0, 4, genName);
    assertProperty(genCase(changed), ({ ops, x }) => {
      const g = build(ops);
      const ref = new Reference(g);
      const expected = new Set<string>();
      for (const n of x) {
        if (!ref.nodes.has(n)) continue; // unknown names are ignored
        expected.add(n);
        for (const d of ref.reachableFrom(n, false)) expected.add(d);
      }
      const affected = g.affectedNodes(new Set(x));
      return affected.size <= g.size && sameMembers(affected, expected);
    }, CASES);
  });

  it("independent groups slice a valid order into levels with no edge inside a level", () => {
    assertProperty(genOps(24), (ops) => {
      const g = build(ops);
      if (g.hasCycle()) return true;
      const groups = g.independentGroups();
      const flat = groups.flat();
      const level = new Map<string, number>();
      groups.forEach((group, i) => group.forEach((n) => level.set(n, i)));
      return sameMembers(flat, g.nodes()) && flat.length === g.size &&
        g.edges().every(([a, b]) => (level.get(a) as number) < (level.get(b) as number));
    }, CASES);
  });

  it("a_labeled_edge_is_present", () => {
    const extra = new Gen((rng) => ({
      a: genName.sample(rng),
      b: genName.sample(rng),
      label: ["x", "y", "\u{1f600}", "→"][rng.bounded(4)],
    }));
    assertProperty(Gen.list(0, 8, extra), (edges) => {
      const lg = new LabeledDirectedGraph();
      for (const e of edges) {
        if (e.a === e.b) continue;
        lg.addEdge(e.a, e.b, e.label);
        if (!lg.hasEdge(e.a, e.b, e.label) || !lg.labels(e.a, e.b).has(e.label)) return false;
      }
      return true;
    }, CASES);
  });

  it("table_output_is_within_budget, or the budget error is raised", () => {
    const extra = new Gen((rng) => rng.bounded(400));
    assertProperty(genCase(extra), ({ ops, x }) => {
      const g = build(ops);
      const error = thrown(() => toAsciiTable(g, { maxOutputBytes: x }));
      if (error !== undefined) return error instanceof OutputLimitExceededError;
      return Buffer.byteLength(toAsciiTable(g, { maxOutputBytes: x }), "utf8") <= x;
    }, CASES);
  });
});

describe("contract claims about names and limits", () => {
  /** A name of up to 6 characters drawn from a set that includes every
   * kind of forbidden character next to ordinary ones. */
  const ALPHABET = ["a", "b", "\u00e9", "\u{1f600}", "\u0000", "\n", "\u001f", "\u007f",
    "\u0085", "\u009f", "\u2028", "\u2029", "\ud800", "\udfff", "\u200b", "\u202e"];
  const genRawName = Gen.list(0, 6, new Gen((rng) => ALPHABET[rng.bounded(ALPHABET.length)]))
    .map((parts: string[]) => parts.join(""));

  /** The contract's control_byte and lone-surrogate tests, written out
   * independently of the package's own regular expression. */
  function forbidden(name: string): boolean {
    if (name.length === 0) return true;
    for (let i = 0; i < name.length; i++) {
      const c = name.charCodeAt(i);
      if (c <= 0x1f || (c >= 0x7f && c <= 0x9f) || c === 0x2028 || c === 0x2029) return true;
      if (c >= 0xd800 && c <= 0xdbff) {
        const d = name.charCodeAt(i + 1);
        if (!(d >= 0xdc00 && d <= 0xdfff)) return true;
        i++;
      } else if (c >= 0xdc00 && c <= 0xdfff) {
        return true;
      }
    }
    return false;
  }

  it("control_bytes_are_never_admitted, and every other short name is", () => {
    const seen = { refused: 0, admitted: 0 };
    assertProperty(genCase(genRawName), ({ ops, x }) => {
      const g = build(ops);
      const before = snapshot(g);
      const error = thrown(() => g.addNode(x));
      if (forbidden(x)) {
        seen.refused++;
        return error instanceof InvalidNameError && snapshot(g) === before;
      }
      seen.admitted++;
      return error === undefined && g.hasNode(x);
    }, CASES);
    // Not vacuous: both sides of the rule were exercised.
    expect([seen.refused > 50, seen.admitted > 10]).toEqual([true, true]);
  });

  it("node_count and edge_count stay within the limit, whatever is added", () => {
    const genLimits = new Gen((rng) => ({ maxNodes: rng.bounded(6), maxEdges: rng.bounded(6) }));
    assertProperty(genCase(genLimits), ({ ops, x }) => {
      const g = new Graph({ limits: x });
      for (const op of ops) {
        const error = thrown(() => apply(g, op));
        // A refusal must be a limit error; exceeding a limit is never allowed.
        if (error !== undefined && !(error instanceof NodeLimitExceededError) &&
          !(error instanceof EdgeLimitExceededError)) return false;
        if (g.size > x.maxNodes || g.edgeCount > x.maxEdges) return false;
        if (g.edges().length !== g.edgeCount) return false;
      }
      return true;
    }, CASES);
  });

  it("dot_output_is_within_budget, or the budget error is raised", () => {
    const extra = new Gen((rng) => rng.bounded(400));
    assertProperty(genCase(extra), ({ ops, x }) => {
      const g = build(ops);
      const error = thrown(() => toDot(g, { maxOutputBytes: x }));
      if (error !== undefined) return error instanceof OutputLimitExceededError;
      return Buffer.byteLength(toDot(g, { maxOutputBytes: x }), "utf8") <= x;
    }, CASES);
  });
});

describe("the property runner itself", () => {
  it("reports a falsified claim, so a pass above is not vacuous", () => {
    // Negative control: a claim that is false for some graph must fail.
    let caught: unknown;
    try {
      assertProperty(genOps(24), (ops) => !build(ops).hasCycle(), CASES);
    } catch (error) {
      caught = error;
    }
    expect(caught instanceof Error).toBe(true);
    expect(String((caught as Error).message)).toContain("property-counterexample");
  });

  it("generates graphs that have cycles, orders, removals and empty graphs", () => {
    // The claims above are only as good as the graphs they ran on.
    const rng = { cyclic: 0, acyclic: 0, empty: 0 };
    assertProperty(genOps(24), (ops) => {
      const g = build(ops);
      if (g.size === 0) rng.empty++;
      else if (g.hasCycle()) rng.cyclic++;
      else rng.acyclic++;
      return true;
    }, CASES);
    expect(rng.cyclic > 40).toBe(true);
    expect(rng.acyclic > 40).toBe(true);
    expect(rng.empty > 0).toBe(true);
  });
});
