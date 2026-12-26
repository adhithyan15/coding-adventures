/**
 * flag-graph.ts -- the "requires" graph of one scope, by index
 * ============================================================
 *
 * Two places need the graph of "flag A requires flag B": the spec loader,
 * which refuses a spec whose requirements go round in a circle, and the flag
 * validator, which checks that every flag a present flag needs is present
 * too. Both build it here.
 *
 * The graph never sees a flag's id. A spec's ids are text its author chose:
 * they need only be non-empty, so an id may hold characters that the graph
 * library refuses in a node name (control characters, for one). So the flag
 * at position i in the scope is the node "f<i>":
 *
 *     flags:  [ {id: "verbose"}, {id: "log\u0001file", requires: ["verbose"]} ]
 *
 *     graph:  f1 ──requires──▶ f0
 *
 * The first flag with a given id owns it, as the graph's node did when ids
 * were node names; a `requires` entry that names no flag in the scope adds
 * no edge.
 *
 * The graph's limits are set to exactly what the scope needs. The library
 * caps them (about a million nodes, four million edges); a caller can raise
 * cli-builder's own limits past that, and such a scope is refused here as
 * the SpecLimitError it is rather than as a library error.
 */

import { Graph, HARD_LIMITS } from "@coding-adventures/directed-graph";
import { SpecLimitError } from "./errors.js";
import type { FlagDef } from "./types.js";

/** A scope's requires graph, and the way between ids and nodes. */
export interface FlagGraph {
  readonly graph: Graph;
  /** The node of a flag id, or undefined for an id not in the scope. */
  nodeOf(id: string): string | undefined;
  /** The id of a node. */
  idOf(node: string): string;
  /** The number of distinct "requires" edges. */
  readonly edgeCount: number;
}

/** The most nodes and edges the graph library takes; a parameter so tests
 * can reach the refusal without building a million flags. */
export interface GraphCaps {
  readonly maxNodes: number;
  readonly maxEdges: number;
}

/** Builds the requires graph of `flags`. */
export function buildFlagGraph(
  flags: readonly FlagDef[],
  caps: GraphCaps = HARD_LIMITS,
): FlagGraph {
  const index = new Map<string, number>();
  const ids: string[] = [];
  for (const flag of flags) {
    if (!index.has(flag.id)) {
      index.set(flag.id, ids.length);
      ids.push(flag.id);
    }
  }
  // Distinct (from, to) pairs, as "i,j" keys.
  const pairs = new Set<string>();
  for (const flag of flags) {
    const from = index.get(flag.id) as number;
    for (const required of flag.requires) {
      const to = index.get(required);
      if (to !== undefined) pairs.add(`${from},${to}`);
    }
  }
  if (ids.length > caps.maxNodes || pairs.size > caps.maxEdges) {
    throw new SpecLimitError(
      "SPEC_LIMIT_EXCEEDED",
      "maxFlagsPerScope",
      "A scope has more flags or requirements than its dependency graph can hold",
    );
  }

  const graph = new Graph({
    // A flag that requires itself is refused by the loader before this
    // graph is asked anything; allowing the loop keeps the build total.
    allowSelfLoops: true,
    limits: { maxNodes: ids.length, maxEdges: pairs.size },
  });
  for (let i = 0; i < ids.length; i++) graph.addNode(`f${i}`);
  for (const pair of pairs) {
    const [from, to] = pair.split(",");
    graph.addEdge(`f${from}`, `f${to}`);
  }

  return Object.freeze({
    graph,
    edgeCount: pairs.size,
    nodeOf: (id: string): string | undefined => {
      const i = index.get(id);
      return i === undefined ? undefined : `f${i}`;
    },
    idOf: (node: string): string => ids[Number(node.slice(1))],
  });
}
