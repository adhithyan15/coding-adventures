/**
 * graph-model.ts -- generated graphs and an independent reference model
 * =====================================================================
 *
 * The property, fuzz and solver tests need two things the hand-written
 * example tests do not:
 *
 * 1. **Graphs a caller could really build.** The contract's claims range over
 *    graphs that are *reachable*: made by `new Graph()` and a sequence of
 *    operations, never by filling in internal fields (contract section 2 and
 *    gap G5: "a claim cannot restrict a Graph binder to reachable graphs: the
 *    generator must"). So a generated graph here is a generated *list of
 *    operations*, replayed on a fresh graph.
 *
 * 2. **An answer to compare with that does not share the package's code.**
 *    `Reference` below keeps a plain list of edges and answers reachability
 *    questions by brute force. It is slow and obviously right, which is the
 *    point: if the package and the reference disagree, one of them is wrong,
 *    and the reference is short enough to check by eye.
 *
 * Names come from a small alphabet on purpose. With six names, random
 * operations collide often, so removals hit real nodes, edges repeat, and
 * cycles appear; with random strings almost every operation would touch a
 * fresh node and the interesting paths would never run.
 *
 *     operation   what it does on the graph
 *     ---------   ----------------------------------------------
 *     node n      addNode(n)
 *     edge a b w  addEdge(a, b, w), skipped when a == b
 *     cut a b     removeEdge(a, b) if the edge exists
 *     drop n      removeNode(n) if the node exists
 */

import { Gen } from "@coding-adventures/test-bootstrap";
import { Graph } from "@coding-adventures/directed-graph/src/index.js";

/** The alphabet of node names. Includes names that matter to the contract:
 * `__proto__` and `constructor` must behave as ordinary data (CWE-1321), and
 * a multi-byte name checks that nothing assumes one byte per character. */
export const NAMES = ["a", "b", "c", "d", "__proto__", "ü→"] as const;

export type Op =
  | { kind: "node"; n: string }
  | { kind: "edge"; a: string; b: string; w: number }
  | { kind: "cut"; a: string; b: string }
  | { kind: "drop"; n: string };

/** One name from the alphabet. */
export const genName: Gen<string> = new Gen((rng) => NAMES[rng.bounded(NAMES.length)]);

/** A finite weight. Whole numbers and halves keep the values exact, and the
 * sign varies because the contract allows any finite binary64. */
export const genWeight: Gen<number> = new Gen((rng) => (rng.bounded(41) - 20) / 2);

/** One operation. Edges are the most common, so graphs get dense enough to
 * have cycles and long paths. */
export const genOp: Gen<Op> = new Gen((rng): Op => {
  const pick = rng.bounded(10);
  if (pick < 2) return { kind: "node", n: genName.sample(rng) };
  if (pick < 8) {
    return { kind: "edge", a: genName.sample(rng), b: genName.sample(rng), w: genWeight.sample(rng) };
  }
  if (pick < 9) return { kind: "cut", a: genName.sample(rng), b: genName.sample(rng) };
  return { kind: "drop", n: genName.sample(rng) };
});

/** A list of up to `max` operations. */
export function genOps(max: number): Gen<Op[]> {
  return Gen.list(0, max, genOp);
}

/** Replays operations on a fresh graph. Operations that the package would
 * refuse in a *documented* way (a self-loop, removing something absent) are
 * skipped, so every generated graph is one an ordinary caller can build. */
export function build(ops: readonly Op[]): Graph {
  const g = new Graph();
  for (const op of ops) apply(g, op);
  return g;
}

export function apply(g: Graph, op: Op): void {
  switch (op.kind) {
    case "node":
      g.addNode(op.n);
      return;
    case "edge":
      if (op.a !== op.b) g.addEdge(op.a, op.b, op.w);
      return;
    case "cut":
      if (g.hasEdge(op.a, op.b)) g.removeEdge(op.a, op.b);
      return;
    case "drop":
      if (g.hasNode(op.n)) g.removeNode(op.n);
      return;
  }
}

/**
 * The reference model: the node set and edge list read back from a graph,
 * with reachability by brute force.
 *
 * Reading the graph back through `nodes()` and `edges()` is deliberate. Those
 * two methods are checked separately (`hasNode`, `hasEdge` must agree with
 * them), and everything else -- closure, dependents, cycles, orders -- is then
 * checked against this independent model.
 */
export class Reference {
  readonly nodes: ReadonlySet<string>;
  readonly edges: readonly (readonly [string, string])[];

  constructor(g: Graph) {
    this.nodes = new Set(g.nodes());
    this.edges = g.edges().map(([a, b]) => [a, b] as const);
  }

  /** Every node reachable from `start` by one or more edges. The start is in
   * the answer only if a path leaves it and comes back -- and the contract
   * then still excludes it, so callers subtract it themselves. */
  reachableFrom(start: string, forward = true): Set<string> {
    const seen = new Set<string>();
    const work = [start];
    while (work.length > 0) {
      const at = work.pop() as string;
      for (const [a, b] of this.edges) {
        const [from, to] = forward ? [a, b] : [b, a];
        if (from === at && !seen.has(to)) {
          seen.add(to);
          work.push(to);
        }
      }
    }
    return seen;
  }

  /** True when some node can reach itself: the graph has a cycle. */
  hasCycle(): boolean {
    for (const n of this.nodes) if (this.reachableFrom(n).has(n)) return true;
    return false;
  }
}

/** The two sets hold the same members. */
export function sameMembers(a: Iterable<string>, b: Iterable<string>): boolean {
  const left = new Set(a);
  const right = new Set(b);
  if (left.size !== right.size) return false;
  for (const x of left) if (!right.has(x)) return false;
  return true;
}
