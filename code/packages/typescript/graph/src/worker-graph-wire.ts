/**
 * The wire boundary is deliberately smaller than Graph<T>. A worker cannot
 * preserve JavaScript object identity across structured cloning, so labels
 * are primitive strings and property bags are finite scalar records.
 */
import type { GraphPropertyBag, GraphPropertyValue } from "./graph.js";
import { GraphRepr } from "./graph.js";

export interface WorkerGraphSnapshot {
  readonly revision: number;
  readonly repr: GraphRepr;
  readonly graphProperties: GraphPropertyBag;
  readonly nodes: Array<{ label: string; properties: GraphPropertyBag }>;
  readonly edges: Array<{
    left: string;
    right: string;
    weight: number;
    properties: GraphPropertyBag;
  }>;
}

export type WorkerGraphRequest =
  | { id: number; kind: "addNode"; label: string; properties: GraphPropertyBag }
  | {
      id: number;
      kind: "addEdge";
      left: string;
      right: string;
      weight: number;
      properties: GraphPropertyBag;
    }
  | { id: number; kind: "snapshot" }
  | { id: number; kind: "isConnected" | "connectedComponents" | "hasCycle" }
  | { id: number; kind: "minimumSpanningTree" }
  | { id: number; kind: "shortestPath"; start: string; end: string }
  | { id: number; kind: "removeNode"; label: string }
  | { id: number; kind: "removeEdge"; left: string; right: string }
  | { id: number; kind: "hasNode"; label: string }
  | { id: number; kind: "hasEdge"; left: string; right: string }
  | { id: number; kind: "edgeWeight"; left: string; right: string }
  | { id: number; kind: "neighbors" | "neighborsWeighted" | "degree" | "bfs" | "dfs"; label: string }
  | { id: number; kind: "graphProperties" }
  | { id: number; kind: "setGraphProperty"; key: string; value: GraphPropertyValue }
  | { id: number; kind: "removeGraphProperty"; key: string }
  | { id: number; kind: "nodeProperties"; label: string }
  | { id: number; kind: "setNodeProperty"; label: string; key: string; value: GraphPropertyValue }
  | { id: number; kind: "removeNodeProperty"; label: string; key: string }
  | { id: number; kind: "edgeProperties"; left: string; right: string }
  | { id: number; kind: "setEdgeProperty"; left: string; right: string; key: string; value: GraphPropertyValue }
  | { id: number; kind: "removeEdgeProperty"; left: string; right: string; key: string }
  | { id: 0; kind: "close" };

export type WorkerGraphReply =
  | { id: number; ok: true; value: number | boolean | string[] | string[][] | Array<[string, number]> | Array<[string, string, number]> | GraphPropertyBag | WorkerGraphSnapshot | null }
  | { id: number; ok: false; error: string };

export function assertRepr(value: unknown): asserts value is GraphRepr {
  if (value !== GraphRepr.ADJACENCY_LIST && value !== GraphRepr.ADJACENCY_MATRIX) {
    throw new TypeError("WorkerGraph representation is invalid");
  }
}

export function assertLabel(value: unknown): asserts value is string {
  if (typeof value !== "string") {
    throw new TypeError("WorkerGraph labels must be primitive strings");
  }
}

export function assertWeight(value: unknown): asserts value is number {
  if (typeof value !== "number" || !Number.isFinite(value) || value < 0) {
    throw new RangeError("WorkerGraph weight must be finite and nonnegative");
  }
}

export function assertPropertyKey(value: unknown): asserts value is string {
  if (
    typeof value !== "string" ||
    value === "__proto__" || value === "constructor" || value === "prototype"
  ) {
    throw new TypeError("WorkerGraph property key is unsupported");
  }
}

export function assertPropertyValue(value: unknown): asserts value is GraphPropertyValue {
  if (
    value !== null &&
    typeof value !== "string" &&
    typeof value !== "boolean" &&
    !(typeof value === "number" && Number.isFinite(value))
  ) {
    throw new TypeError("WorkerGraph property values must be finite scalars");
  }
}

/** Copy values before posting; inspecting descriptors never invokes a getter. */
export function copyPropertyBag(value: unknown): GraphPropertyBag {
  if (value === null || typeof value !== "object") {
    throw new TypeError("WorkerGraph properties must be a plain record");
  }
  const prototype: unknown = Object.getPrototypeOf(value);
  if (prototype !== Object.prototype && prototype !== null) {
    throw new TypeError("WorkerGraph properties must be a plain record");
  }

  for (const key in value) {
    if (!Object.hasOwn(value, key)) {
      throw new TypeError("WorkerGraph properties may not inherit enumerable fields");
    }
  }

  const copy: GraphPropertyBag = Object.create(null) as GraphPropertyBag;
  for (const key of Reflect.ownKeys(value)) {
    if (typeof key !== "string" || key === "__proto__" || key === "constructor" || key === "prototype") {
      throw new TypeError("WorkerGraph property key is unsupported");
    }
    const descriptor = Object.getOwnPropertyDescriptor(value, key);
    if (descriptor === undefined || !descriptor.enumerable || !("value" in descriptor)) {
      throw new TypeError("WorkerGraph properties must be enumerable data fields");
    }
    const item: unknown = descriptor.value;
    if (
      item !== null &&
      typeof item !== "string" &&
      typeof item !== "boolean" &&
      !(typeof item === "number" && Number.isFinite(item))
    ) {
      throw new TypeError("WorkerGraph property values must be finite scalars");
    }
    copy[key] = item;
  }
  return copy;
}

export function nextSafeInteger(current: number, name: string): number {
  if (!Number.isSafeInteger(current) || current >= Number.MAX_SAFE_INTEGER) {
    throw new RangeError(`WorkerGraph ${name} exhausted safe integers`);
  }
  return current + 1;
}
