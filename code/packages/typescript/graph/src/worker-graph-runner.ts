/** The sole mutable Graph lives here, on a dedicated Node worker thread. */
import { parentPort, workerData } from "node:worker_threads";
import { Graph, type GraphPropertyBag } from "./graph.js";
import { bfs, connectedComponents, dfs, hasCycle, isConnected, minimumSpanningTree, shortestPath } from "./algorithms.js";
import {
  assertLabel,
  assertPropertyKey,
  assertPropertyValue,
  assertRepr,
  assertWeight,
  copyPropertyBag,
  nextSafeInteger,
  type WorkerGraphReply,
  type WorkerGraphSnapshot,
} from "./worker-graph-wire.js";

if (parentPort === null) {
  throw new Error("WorkerGraph runner requires a parent port");
}
assertRepr(workerData);
const port = parentPort;
const graph = new Graph<string>(workerData);
let revision = 0;

function snapshot(): WorkerGraphSnapshot {
  return {
    revision,
    repr: graph.repr,
    graphProperties: graph.graphProperties(),
    nodes: Array.from(graph.nodes(), (label) => ({ label, properties: graph.nodeProperties(label) })),
    edges: graph.edges().map(([left, right, weight]) => ({
      left,
      right,
      weight,
      properties: graph.edgeProperties(left, right),
    })),
  };
}

// A message handler is synchronous. Node runs each to completion before the
// next one, making this event loop the owner and each response a linearization
// point. No caller closure or live Graph reference crosses the port.
port.on("message", (raw: unknown) => {
  const request = raw as Record<string, unknown> | null;
  if (request === null || typeof request !== "object") return;
  const id = request.id;
  if (id === 0 && request.kind === "close") {
    port.postMessage({ id: 0, ok: true, value: null } satisfies WorkerGraphReply);
    port.close();
    return;
  }
  if (typeof id !== "number" || !Number.isSafeInteger(id) || id < 1) return;

  try {
    let value: number | boolean | string[] | string[][] | Array<[string, number]> | Array<[string, string, number]> | GraphPropertyBag | WorkerGraphSnapshot;
    switch (request.kind) {
      case "addNode": {
        assertLabel(request.label);
        const properties = copyPropertyBag(request.properties);
        const next = nextSafeInteger(revision, "revision");
        graph.addNode(request.label, properties);
        revision = next;
        value = revision;
        break;
      }
      case "addEdge": {
        assertLabel(request.left);
        assertLabel(request.right);
        assertWeight(request.weight);
        const properties = copyPropertyBag(request.properties);
        const next = nextSafeInteger(revision, "revision");
        graph.addEdge(request.left, request.right, request.weight, properties);
        revision = next;
        value = revision;
        break;
      }
      case "removeNode": {
        assertLabel(request.label);
        const next = nextSafeInteger(revision, "revision");
        graph.removeNode(request.label);
        revision = next;
        value = revision;
        break;
      }
      case "removeEdge": {
        assertLabel(request.left);
        assertLabel(request.right);
        const next = nextSafeInteger(revision, "revision");
        graph.removeEdge(request.left, request.right);
        revision = next;
        value = revision;
        break;
      }
      case "hasNode":
        assertLabel(request.label);
        value = graph.hasNode(request.label);
        break;
      case "hasEdge":
        assertLabel(request.left);
        assertLabel(request.right);
        value = graph.hasEdge(request.left, request.right);
        break;
      case "edgeWeight":
        assertLabel(request.left);
        assertLabel(request.right);
        value = graph.edgeWeight(request.left, request.right);
        break;
      case "neighbors":
        assertLabel(request.label);
        value = [...graph.neighbors(request.label)];
        break;
      case "neighborsWeighted":
        assertLabel(request.label);
        value = [...graph.neighborsWeighted(request.label)];
        break;
      case "degree":
        assertLabel(request.label);
        value = graph.degree(request.label);
        break;
      case "bfs":
        assertLabel(request.label);
        value = bfs(graph, request.label);
        break;
      case "dfs":
        assertLabel(request.label);
        value = dfs(graph, request.label);
        break;
      case "isConnected":
        value = isConnected(graph);
        break;
      case "connectedComponents":
        value = connectedComponents(graph).map((component) => [...component]);
        break;
      case "hasCycle":
        value = hasCycle(graph);
        break;
      case "minimumSpanningTree":
        value = Array.from(minimumSpanningTree(graph), ([left, right, weight]): [string, string, number] =>
          [left, right, weight]);
        break;
      case "shortestPath":
        assertLabel(request.start);
        assertLabel(request.end);
        value = shortestPath(graph, request.start, request.end);
        break;
      case "graphProperties":
        value = graph.graphProperties();
        break;
      case "setGraphProperty": {
        assertPropertyKey(request.key);
        assertPropertyValue(request.value);
        const next = nextSafeInteger(revision, "revision");
        graph.setGraphProperty(request.key, request.value);
        revision = next;
        value = revision;
        break;
      }
      case "removeGraphProperty": {
        assertPropertyKey(request.key);
        const next = nextSafeInteger(revision, "revision");
        graph.removeGraphProperty(request.key);
        revision = next;
        value = revision;
        break;
      }
      case "nodeProperties":
        assertLabel(request.label);
        value = graph.nodeProperties(request.label);
        break;
      case "setNodeProperty": {
        assertLabel(request.label);
        assertPropertyKey(request.key);
        assertPropertyValue(request.value);
        const next = nextSafeInteger(revision, "revision");
        graph.setNodeProperty(request.label, request.key, request.value);
        revision = next;
        value = revision;
        break;
      }
      case "removeNodeProperty": {
        assertLabel(request.label);
        assertPropertyKey(request.key);
        const next = nextSafeInteger(revision, "revision");
        graph.removeNodeProperty(request.label, request.key);
        revision = next;
        value = revision;
        break;
      }
      case "edgeProperties":
        assertLabel(request.left);
        assertLabel(request.right);
        value = graph.edgeProperties(request.left, request.right);
        break;
      case "setEdgeProperty": {
        assertLabel(request.left);
        assertLabel(request.right);
        assertPropertyKey(request.key);
        assertPropertyValue(request.value);
        if (request.key === "weight") assertWeight(request.value);
        const next = nextSafeInteger(revision, "revision");
        graph.setEdgeProperty(request.left, request.right, request.key, request.value);
        revision = next;
        value = revision;
        break;
      }
      case "removeEdgeProperty": {
        assertLabel(request.left);
        assertLabel(request.right);
        assertPropertyKey(request.key);
        const next = nextSafeInteger(revision, "revision");
        graph.removeEdgeProperty(request.left, request.right, request.key);
        revision = next;
        value = revision;
        break;
      }
      case "snapshot":
        value = snapshot();
        break;
      default:
        throw new TypeError("WorkerGraph request is unsupported");
    }
    port.postMessage({ id, ok: true, value } satisfies WorkerGraphReply);
  } catch (error) {
    const message = error instanceof Error ? error.message : "WorkerGraph request failed";
    port.postMessage({ id, ok: false, error: message } satisfies WorkerGraphReply);
  }
});
