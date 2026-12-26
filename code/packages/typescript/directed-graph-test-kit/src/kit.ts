/**
 * kit.ts -- what a shimmed test body is handed
 * ============================================
 *
 * A test body never builds a graph itself. It asks the kit, and the kit
 * hands back a real graph inside a shattering wrapper (graphs.ts), built for
 * this schedule:
 *
 *     shimTest("plans the build", (kit) => {
 *       const g = kit.graph();             // a real Graph, shimmed
 *       g.addEdge("compile", "link");
 *       expect(g.topologicalSort()).toEqual(["compile", "link"]);   // promised
 *       expect(kit.toDot(g)).toContain('"compile" -> "link"');       // promised
 *     });
 *
 * The kit's renderers are the package's own, called with the REAL graph
 * behind a wrapper, and their refusals are shattered like any other.
 *
 * Options and the step meter
 * --------------------------
 *
 * `new Graph(options)` reads each field of `options` once (the package's
 * input.ts). The kit must not read them a second time -- a getter could
 * answer differently, or throw, the second time -- and it must still put its
 * own meter in place of the caller's. So it hands the package a stand-in
 * whose getters read the caller's fields at the moment the package reads
 * them, once each, and wrap the meter if it is a function:
 *
 *     caller's options              stand-in given to the package
 *     { limits: L,           ──▶    { get limits()  { return options.limits },
 *       meter: m }                    get meter()   { return shatter(options.meter) } }
 *
 * A caller's value that is not an object (undefined, null, a number) is
 * passed on as it is, so the package refuses it exactly as it would have.
 */

import {
  Graph,
  LabeledDirectedGraph,
  toAsciiTable,
  toDot,
  toMermaid,
  type AsciiTableOptions,
  type DotOptions,
  type GraphOptions,
  type LabeledGraphOptions,
  type MermaidOptions,
  type StepMeter,
} from "@coding-adventures/directed-graph";
import type { Dimensions } from "./dimensions.js";
import { shimGraph, shimLabeledGraph, unwrap, type GraphPort, type LabeledGraphPort } from "./graphs.js";
import { seedText, type Schedule } from "./seeds.js";

/** A graph the kit's renderers accept: one the kit handed out, or a real one. */
export type RenderableGraph = GraphPort | LabeledGraphPort;

/** What a shimmed test body is given. */
export interface Kit {
  /** This schedule's seed, as sixteen hex digits, for messages. */
  readonly seed: string;
  /** This schedule: its index (for `replay`), kind, seed and meter mode. */
  readonly schedule: Schedule;
  /** A new plain graph, shimmed. Takes what `new Graph(options)` takes. */
  graph(options?: GraphOptions): GraphPort;
  /** A new labeled graph, shimmed. */
  labeledGraph(options?: LabeledGraphOptions): LabeledGraphPort;
  /** The package's `toDot`, with its refusals shattered. */
  toDot(graph: RenderableGraph, options?: DotOptions): string;
  /** The package's `toMermaid`, with its refusals shattered. */
  toMermaid(graph: RenderableGraph, options?: MermaidOptions): string;
  /** The package's `toAsciiTable`, with its meter and refusals shattered. */
  toAsciiTable(graph: RenderableGraph, options?: AsciiTableOptions): string;
}

/**
 * The stand-in for a caller's options: `fields` are read through, `meter`
 * is read through and shattered.
 */
function forwardOptions(given: unknown, fields: readonly string[], dims: Dimensions): unknown {
  if (typeof given !== "object" || given === null) return given;
  const source = given as Record<string, unknown>;
  const stand: Record<string, unknown> = {};
  for (const field of fields) {
    Object.defineProperty(stand, field, { enumerable: true, get: () => source[field] });
  }
  Object.defineProperty(stand, "meter", {
    enumerable: true,
    get: () => {
      const meter = source.meter;
      return typeof meter === "function" ? dims.meter(meter as StepMeter) : meter;
    },
  });
  return Object.freeze(stand);
}

/** Calls `operation`; a refusal is thrown shattered. */
function guarded<T>(dims: Dimensions, operation: () => T): T {
  try {
    return operation();
  } catch (thrown) {
    throw dims.error(thrown);
  }
}

/**
 * The kit for one schedule. `dims` decides what is shattered; the shim
 * passes `shatteringDimensions(schedule)`.
 */
export function createKit(schedule: Schedule, dims: Dimensions): Kit {
  return Object.freeze({
    seed: seedText(schedule.seed),
    schedule,
    graph: (options?: GraphOptions): GraphPort => {
      const forwarded = forwardOptions(options, ["allowSelfLoops", "limits"], dims) as GraphOptions;
      return shimGraph(guarded(dims, () => new Graph(forwarded)), dims);
    },
    labeledGraph: (options?: LabeledGraphOptions): LabeledGraphPort => {
      const forwarded = forwardOptions(options, ["limits"], dims) as LabeledGraphOptions;
      return shimLabeledGraph(guarded(dims, () => new LabeledDirectedGraph(forwarded)), dims);
    },
    toDot: (graph: RenderableGraph, options?: DotOptions): string =>
      guarded(dims, () => toDot(unwrap(graph) as Graph, options)),
    toMermaid: (graph: RenderableGraph, options?: MermaidOptions): string =>
      guarded(dims, () => toMermaid(unwrap(graph) as Graph, options)),
    toAsciiTable: (graph: RenderableGraph, options?: AsciiTableOptions): string => {
      const forwarded = forwardOptions(options, ["maxOutputBytes"], dims) as AsciiTableOptions;
      return guarded(dims, () => toAsciiTable(unwrap(graph) as Graph, forwarded));
    },
  });
}
