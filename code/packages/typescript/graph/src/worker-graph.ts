/**
 * An asynchronous Node worker owner for the string-label graph subset.
 * Unlike sharing a Graph object, message passing keeps mutation on one thread.
 */
import { Worker } from "node:worker_threads";
import { GraphRepr, type GraphPropertyBag, type GraphPropertyValue } from "./graph.js";
import {
  assertLabel,
  assertPropertyKey,
  assertPropertyValue,
  assertRepr,
  assertWeight,
  copyPropertyBag,
  nextSafeInteger,
  type WorkerGraphReply,
  type WorkerGraphRequest,
  type WorkerGraphSnapshot,
} from "./worker-graph-wire.js";

export type { WorkerGraphSnapshot } from "./worker-graph-wire.js";

type Pending = { resolve(value: number | boolean | string[] | string[][] | Array<[string, number]> | Array<[string, string, number]> | GraphPropertyBag | WorkerGraphSnapshot): void; reject(reason: Error): void };
type State = "open" | "closing" | "closed" | "failed";
type CallRequest =
  | { kind: "addNode"; label: string; properties: GraphPropertyBag }
  | { kind: "addEdge"; left: string; right: string; weight: number; properties: GraphPropertyBag }
  | { kind: "removeNode" | "hasNode" | "neighbors" | "neighborsWeighted" | "degree" | "bfs" | "dfs"; label: string }
  | { kind: "removeEdge" | "hasEdge" | "edgeWeight"; left: string; right: string }
  | { kind: "graphProperties" }
  | { kind: "isConnected" | "connectedComponents" | "hasCycle" }
  | { kind: "minimumSpanningTree" }
  | { kind: "shortestPath"; start: string; end: string }
  | { kind: "setGraphProperty"; key: string; value: GraphPropertyValue }
  | { kind: "removeGraphProperty"; key: string }
  | { kind: "nodeProperties"; label: string }
  | { kind: "setNodeProperty"; label: string; key: string; value: GraphPropertyValue }
  | { kind: "removeNodeProperty"; label: string; key: string }
  | { kind: "edgeProperties"; left: string; right: string }
  | { kind: "setEdgeProperty"; left: string; right: string; key: string; value: GraphPropertyValue }
  | { kind: "removeEdgeProperty"; left: string; right: string; key: string }
  | { kind: "snapshot" };

export class WorkerGraph {
  private readonly worker: Worker;
  private readonly pending = new Map<number, Pending>();
  private state: State = "open";
  private nextId = 0;
  private closePromise: Promise<void> | null = null;
  private finishClose: (() => void) | null = null;

  constructor(repr: GraphRepr = GraphRepr.ADJACENCY_LIST) {
    assertRepr(repr);
    // An eval or test parent may carry flags that are invalid for a worker
    // file entry point. The owner uses no parent Node flags; environment
    // variables such as NODE_V8_COVERAGE still pass through separately.
    this.worker = new Worker(new URL("./worker-graph-runner.js", import.meta.url), { workerData: repr, execArgv: [] });
    this.worker.on("message", (raw: unknown) => this.receive(raw));
    this.worker.on("error", (error: Error) => this.fail(error));
    this.worker.on("exit", (code: number) => {
      if (this.state === "open") this.fail(new Error(`WorkerGraph worker exited: ${code}`));
      if (this.pending.size > 0) this.rejectPending(new Error(`WorkerGraph worker exited: ${code}`));
      if (this.state !== "failed") this.state = "closed";
      this.finishClose?.();
    });
  }

  addNode(label: string, properties: GraphPropertyBag = {}): Promise<number> {
    try {
      assertLabel(label);
      const owned = copyPropertyBag(properties);
      return this.request({ kind: "addNode", label, properties: owned }) as Promise<number>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  addEdge(left: string, right: string, weight = 1, properties: GraphPropertyBag = {}): Promise<number> {
    try {
      assertLabel(left);
      assertLabel(right);
      assertWeight(weight);
      const owned = copyPropertyBag(properties);
      return this.request({ kind: "addEdge", left, right, weight, properties: owned }) as Promise<number>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  removeNode(label: string): Promise<number> {
    try {
      assertLabel(label);
      return this.request({ kind: "removeNode", label }) as Promise<number>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  removeEdge(left: string, right: string): Promise<number> {
    try {
      assertLabel(left);
      assertLabel(right);
      return this.request({ kind: "removeEdge", left, right }) as Promise<number>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  hasNode(label: string): Promise<boolean> {
    try {
      assertLabel(label);
      return this.request({ kind: "hasNode", label }) as Promise<boolean>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  hasEdge(left: string, right: string): Promise<boolean> {
    try {
      assertLabel(left);
      assertLabel(right);
      return this.request({ kind: "hasEdge", left, right }) as Promise<boolean>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  edgeWeight(left: string, right: string): Promise<number> {
    try {
      assertLabel(left);
      assertLabel(right);
      return this.request({ kind: "edgeWeight", left, right }) as Promise<number>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  neighbors(label: string): Promise<string[]> {
    try {
      assertLabel(label);
      return this.request({ kind: "neighbors", label }) as Promise<string[]>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  neighborsWeighted(label: string): Promise<Array<[string, number]>> {
    try {
      assertLabel(label);
      return this.request({ kind: "neighborsWeighted", label }) as Promise<Array<[string, number]>>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  degree(label: string): Promise<number> {
    try {
      assertLabel(label);
      return this.request({ kind: "degree", label }) as Promise<number>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  bfs(start: string): Promise<string[]> {
    try {
      assertLabel(start);
      return this.request({ kind: "bfs", label: start }) as Promise<string[]>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  dfs(start: string): Promise<string[]> {
    try {
      assertLabel(start);
      return this.request({ kind: "dfs", label: start }) as Promise<string[]>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  isConnected(): Promise<boolean> {
    return this.request({ kind: "isConnected" }) as Promise<boolean>;
  }

  connectedComponents(): Promise<string[][]> {
    return this.request({ kind: "connectedComponents" }) as Promise<string[][]>;
  }

  hasCycle(): Promise<boolean> {
    return this.request({ kind: "hasCycle" }) as Promise<boolean>;
  }

  minimumSpanningTree(): Promise<Array<[string, string, number]>> {
    return this.request({ kind: "minimumSpanningTree" }) as Promise<Array<[string, string, number]>>;
  }

  shortestPath(start: string, end: string): Promise<string[]> {
    try {
      assertLabel(start);
      assertLabel(end);
      return this.request({ kind: "shortestPath", start, end }) as Promise<string[]>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  graphProperties(): Promise<GraphPropertyBag> {
    return this.request({ kind: "graphProperties" }) as Promise<GraphPropertyBag>;
  }

  setGraphProperty(key: string, value: GraphPropertyValue): Promise<number> {
    try {
      assertPropertyKey(key);
      assertPropertyValue(value);
      return this.request({ kind: "setGraphProperty", key, value }) as Promise<number>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  removeGraphProperty(key: string): Promise<number> {
    try {
      assertPropertyKey(key);
      return this.request({ kind: "removeGraphProperty", key }) as Promise<number>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  nodeProperties(label: string): Promise<GraphPropertyBag> {
    try {
      assertLabel(label);
      return this.request({ kind: "nodeProperties", label }) as Promise<GraphPropertyBag>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  setNodeProperty(label: string, key: string, value: GraphPropertyValue): Promise<number> {
    try {
      assertLabel(label);
      assertPropertyKey(key);
      assertPropertyValue(value);
      return this.request({ kind: "setNodeProperty", label, key, value }) as Promise<number>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  removeNodeProperty(label: string, key: string): Promise<number> {
    try {
      assertLabel(label);
      assertPropertyKey(key);
      return this.request({ kind: "removeNodeProperty", label, key }) as Promise<number>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  edgeProperties(left: string, right: string): Promise<GraphPropertyBag> {
    try {
      assertLabel(left);
      assertLabel(right);
      return this.request({ kind: "edgeProperties", left, right }) as Promise<GraphPropertyBag>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  setEdgeProperty(left: string, right: string, key: string, value: GraphPropertyValue): Promise<number> {
    try {
      assertLabel(left);
      assertLabel(right);
      assertPropertyKey(key);
      assertPropertyValue(value);
      if (key === "weight") assertWeight(value);
      return this.request({ kind: "setEdgeProperty", left, right, key, value }) as Promise<number>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  removeEdgeProperty(left: string, right: string, key: string): Promise<number> {
    try {
      assertLabel(left);
      assertLabel(right);
      assertPropertyKey(key);
      return this.request({ kind: "removeEdgeProperty", left, right, key }) as Promise<number>;
    } catch (error) {
      return Promise.reject(error);
    }
  }

  snapshot(): Promise<WorkerGraphSnapshot> {
    return this.request({ kind: "snapshot" }) as Promise<WorkerGraphSnapshot>;
  }

  close(): Promise<void> {
    if (this.closePromise !== null) return this.closePromise;
    if (this.state === "closed") return Promise.resolve();
    if (this.state === "failed") {
      this.closePromise = this.worker.terminate().then(() => undefined);
      return this.closePromise;
    }
    this.state = "closing";
    this.closePromise = new Promise<void>((resolve) => { this.finishClose = resolve; });
    try {
      this.worker.postMessage({ id: 0, kind: "close" } satisfies WorkerGraphRequest);
    } catch (error) {
      this.fail(error instanceof Error ? error : new Error("WorkerGraph close failed"));
      void this.worker.terminate();
    }
    return this.closePromise;
  }

  private request(request: CallRequest): Promise<unknown> {
    if (this.state !== "open") return Promise.reject(new Error("WorkerGraph is closed"));
    let id: number;
    try {
      id = nextSafeInteger(this.nextId, "request ID");
    } catch (error) {
      return Promise.reject(error);
    }
    this.nextId = id;
    return new Promise<unknown>((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      try {
        this.worker.postMessage({ ...request, id });
      } catch (error) {
        this.pending.delete(id);
        reject(error);
      }
    });
  }

  private receive(raw: unknown): void {
    if (raw === null || typeof raw !== "object") {
      this.fail(new Error("WorkerGraph reply is malformed"));
      return;
    }
    const reply = raw as Partial<WorkerGraphReply>;
    if (reply.id === 0 && this.state === "closing") return;
    if (typeof reply.id !== "number" || !Number.isSafeInteger(reply.id)) {
      this.fail(new Error("WorkerGraph reply ID is malformed"));
      return;
    }
    const pending = this.pending.get(reply.id);
    if (pending === undefined) {
      this.fail(new Error("WorkerGraph reply ID is unknown"));
      return;
    }
    if (reply.ok === true && reply.value !== undefined && reply.value !== null) {
      this.pending.delete(reply.id);
      pending.resolve(reply.value);
    } else if (reply.ok === false && typeof reply.error === "string") {
      this.pending.delete(reply.id);
      pending.reject(new Error(reply.error));
    } else {
      // Keep the matched request in the map so fail() rejects it too.
      this.fail(new Error("WorkerGraph reply is malformed"));
    }
  }

  private rejectPending(error: Error): void {
    for (const pending of this.pending.values()) pending.reject(error);
    this.pending.clear();
  }

  private fail(error: Error): void {
    if (this.state === "closed" || this.state === "failed") return;
    this.state = "failed";
    this.rejectPending(error);
    void this.worker.terminate();
  }
}
