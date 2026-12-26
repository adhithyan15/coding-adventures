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
 * ---------------------------
 *
 * `new Graph(options)` reads each option once, and only the caller's OWN
 * properties (the package's input.ts). The kit must not read them a second
 * time -- a getter could answer differently, or throw, the second time --
 * and it must still put its own meter in place of the caller's. So it hands
 * the package a stand-in: a Proxy that answers every question by asking the
 * caller's object at that moment, and wraps `meter` if it is a function.
 *
 *     package asks the stand-in       stand-in asks the caller's options
 *     Object.hasOwn(o, "limits")  ──▶ getOwnPropertyDescriptor(options, "limits")
 *     o.limits                    ──▶ options.limits
 *     o.meter                     ──▶ options.meter, then shattered (dimensions.ts)
 *
 * However the package reads its options, the caller's object sees the same
 * reads in the same order, and a caller's getter that throws still throws
 * inside the package, where it becomes the package's own refusal. A value
 * that is not an object (undefined, null, a number) is passed on as it is.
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
 * The stand-in for a caller's options (see above). The Proxy's own target is
 * an empty object nobody else sees; descriptors are reported configurable,
 * which is what lets a Proxy describe properties its target does not have.
 */
export function forwardOptions(given: unknown, dims: Dimensions): unknown {
  if (typeof given !== "object" || given === null) return given;
  const source = given;
  return new Proxy({}, {
    get: (_target, key) => {
      const value: unknown = Reflect.get(source, key);
      return key === "meter" && typeof value === "function" ? dims.meter(value as StepMeter) : value;
    },
    has: (_target, key) => Reflect.has(source, key),
    ownKeys: () => Reflect.ownKeys(source),
    getOwnPropertyDescriptor: (_target, key) => {
      const descriptor = Reflect.getOwnPropertyDescriptor(source, key);
      return descriptor === undefined ? undefined : { ...descriptor, configurable: true };
    },
    getPrototypeOf: () => Reflect.getPrototypeOf(source),
  });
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
      const forwarded = forwardOptions(options, dims) as GraphOptions;
      return shimGraph(guarded(dims, () => new Graph(forwarded)), dims);
    },
    labeledGraph: (options?: LabeledGraphOptions): LabeledGraphPort => {
      const forwarded = forwardOptions(options, dims) as LabeledGraphOptions;
      return shimLabeledGraph(guarded(dims, () => new LabeledDirectedGraph(forwarded)), dims);
    },
    toDot: (graph: RenderableGraph, options?: DotOptions): string =>
      guarded(dims, () => toDot(unwrap(graph) as Graph, options)),
    toMermaid: (graph: RenderableGraph, options?: MermaidOptions): string =>
      guarded(dims, () => toMermaid(unwrap(graph) as Graph, options)),
    toAsciiTable: (graph: RenderableGraph, options?: AsciiTableOptions): string => {
      const forwarded = forwardOptions(options, dims) as AsciiTableOptions;
      return guarded(dims, () => toAsciiTable(unwrap(graph) as Graph, forwarded));
    },
  });
}
