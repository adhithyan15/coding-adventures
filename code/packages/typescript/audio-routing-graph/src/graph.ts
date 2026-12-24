/**
 * §4. General DAG Audio/MIDI/Sidechain Routing Graph, Iterative Kahn
 * Topological Sort & Exact Longest-Path PDC Solver
 *
 * ```text
 *   Node u (own_latency L(u))
 *     ├── Audio/Midi/Sidechain edge (u -> v) ──► branch_delay = A(v) - (A(u) + L(u))
 *     └── Sink node s (out_degree == 0)      ──► sink_delay   = L_graph - (A(s) + L(s))
 * ```
 *
 * Zero-CVE structural invariants:
 * - **Zero recursion (CWE-674)**: Cycle checking (`addEdge`), topological
 *   sorting (`compile`), and PDC propagation are strictly iterative.
 * - **Zero `O(N^2)` full-graph clones**: Incremental edits validate bounds and
 *   reachability in-place without cloning existing node/edge payloads.
 * - **Deterministic Kahn tie-breaking**: Zero-indegree nodes are popped from a
 *   binary min-heap keyed by ascending `NodeId.value`.
 * - **Transactional atomicity & `WorkBudget`**: Every mutation validates
 *   bounds, port compatibility, and acyclicity before mutating graph state and
 *   invalidating `cachedPlan()`, while spent `WorkBudget` units never roll back.
 */

import { WorkBudget, resolveWorkBudget } from "./budget.js";
import {
  AllocTracker,
  MAX_EDGES,
  MAX_LATENCY_SAMPLES,
  MAX_NODES,
  MAX_PORTS_PER_NODE,
  RoutingError,
  U32_MAX,
  copyDenseArray,
  safeFormatValue,
  validateChannelCount,
  validateLabel,
  validateNonNegSafeInt,
  validateU32,
} from "./error.js";
import {
  advancePdcLatencyU64,
  computeBranchDelayU64,
  validateEdgeBudgetU64,
  validateNodeBudgetU64,
  validateTopoStepU64,
} from "./warrant_ops.js";

const NODE_RECORD_BASE_BYTES = 64;
const PORT_SPEC_BASE_BYTES = 32;
const EDGE_SPEC_BYTES = 64;

const utf8Encoder = new TextEncoder();

/** Signal type carried by a node port or routing edge. */
export enum PortKind {
  /** Multichannel audio stream. */
  Audio = "Audio",
  /** Sample-aligned MIDI event stream. */
  Midi = "Midi",
  /** Sidechain detector / modulation feed (accepts `Sidechain` or `Audio` sources). */
  Sidechain = "Sidechain",
}

/** Direction of a port on a routing node. */
export enum PortDirection {
  /** Consumes an incoming signal edge. */
  Input = "Input",
  /** Produces an outgoing signal edge. */
  Output = "Output",
}

const VALID_PORT_KINDS = new Set<PortKind>([
  PortKind.Audio,
  PortKind.Midi,
  PortKind.Sidechain,
]);
const VALID_PORT_DIRECTIONS = new Set<PortDirection>([
  PortDirection.Input,
  PortDirection.Output,
]);

const validNodeIds = new WeakSet<NodeId>();
const validPortIds = new WeakSet<PortId>();
const validEdgeIds = new WeakSet<EdgeId>();
const validPortSpecs = new WeakSet<PortSpec>();
const validNodeSpecs = new WeakSet<NodeSpec>();
const validEdgeSpecs = new WeakSet<EdgeSpec>();
const validNodeRecords = new WeakSet<NodeRecord>();
const validPdcNodeLatencies = new WeakSet<PdcNodeLatency>();
const validPdcEdgeDelays = new WeakSet<PdcEdgeDelay>();
const validRoutingPlans = new WeakSet<RoutingPlan>();
const validRoutingGraphs = new WeakSet<RoutingGraph>();

/** Stable unsigned 32-bit identifier of a node inside `RoutingGraph`. */
export class NodeId {
  readonly value: number;

  constructor(value: number) {
    this.value = validateU32("node_id", value);
    validNodeIds.add(this);
    Object.freeze(this);
  }

  /** Return `true` when `other` is a `NodeId` with equal value. */
  equals(other: NodeId): boolean {
    return assertNodeId(other).value === this.value;
  }
}

/** Validate that `value` is a genuine `NodeId` via `instanceof` + `WeakSet`. */
export function assertNodeId(value: unknown): NodeId {
  if (!(value instanceof NodeId) || !validNodeIds.has(value)) {
    throw RoutingError.invalidParameter(
      "node_id",
      `expected NodeId, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Zero-based unsigned 32-bit port index within a node's port table. */
export class PortId {
  readonly value: number;

  constructor(value: number) {
    this.value = validateU32("port_id", value);
    validPortIds.add(this);
    Object.freeze(this);
  }

  /** Return `true` when `other` is a `PortId` with equal value. */
  equals(other: PortId): boolean {
    return assertPortId(other).value === this.value;
  }
}

/** Validate that `value` is a genuine `PortId` via `instanceof` + `WeakSet`. */
export function assertPortId(value: unknown): PortId {
  if (!(value instanceof PortId) || !validPortIds.has(value)) {
    throw RoutingError.invalidParameter(
      "port_id",
      `expected PortId, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Stable identifier of a directed edge inside `RoutingGraph`. */
export class EdgeId {
  readonly value: number;

  constructor(value: number) {
    this.value = validateNonNegSafeInt("edge_id", value);
    validEdgeIds.add(this);
    Object.freeze(this);
  }

  /** Return `true` when `other` is an `EdgeId` with equal value. */
  equals(other: EdgeId): boolean {
    return assertEdgeId(other).value === this.value;
  }
}

/** Validate that `value` is a genuine `EdgeId` via `instanceof` + `WeakSet`. */
export function assertEdgeId(value: unknown): EdgeId {
  if (!(value instanceof EdgeId) || !validEdgeIds.has(value)) {
    throw RoutingError.invalidParameter(
      "edge_id",
      `expected EdgeId, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Port declaration on a routing node. */
export class PortSpec {
  readonly name: string;
  readonly kind: PortKind;
  readonly direction: PortDirection;
  readonly channels: number;

  constructor(
    name: string,
    kind: PortKind,
    direction: PortDirection,
    channels: number,
  ) {
    this.name = validateLabel("port.name", name);
    if (!VALID_PORT_KINDS.has(kind)) {
      throw RoutingError.invalidParameter(
        "port.kind",
        `expected PortKind, got ${safeFormatValue(kind)}`,
      );
    }
    if (!VALID_PORT_DIRECTIONS.has(direction)) {
      throw RoutingError.invalidParameter(
        "port.direction",
        `expected PortDirection, got ${safeFormatValue(direction)}`,
      );
    }
    this.kind = kind;
    this.direction = direction;
    this.channels = validateChannelCount(channels);
    validPortSpecs.add(this);
    Object.freeze(this);
  }

  /** Construct and validate a `PortSpec`. */
  static new(
    name: string,
    kind: PortKind,
    direction: PortDirection,
    channels: number,
  ): PortSpec {
    return new PortSpec(name, kind, direction, channels);
  }

  /** Convenience constructor for an audio input port. */
  static audioIn(name: string, channels: number): PortSpec {
    return new PortSpec(name, PortKind.Audio, PortDirection.Input, channels);
  }

  /** Convenience constructor for an audio output port. */
  static audioOut(name: string, channels: number): PortSpec {
    return new PortSpec(name, PortKind.Audio, PortDirection.Output, channels);
  }

  /** Convenience constructor for a 1-channel MIDI input port. */
  static midiIn(name: string): PortSpec {
    return new PortSpec(name, PortKind.Midi, PortDirection.Input, 1);
  }

  /** Convenience constructor for a 1-channel MIDI output port. */
  static midiOut(name: string): PortSpec {
    return new PortSpec(name, PortKind.Midi, PortDirection.Output, 1);
  }

  /** Convenience constructor for a sidechain input port. */
  static sidechainIn(name: string, channels: number): PortSpec {
    return new PortSpec(
      name,
      PortKind.Sidechain,
      PortDirection.Input,
      channels,
    );
  }

  /** Convenience constructor for a sidechain output port. */
  static sidechainOut(name: string, channels: number): PortSpec {
    return new PortSpec(
      name,
      PortKind.Sidechain,
      PortDirection.Output,
      channels,
    );
  }
}

/** Validate that `value` is a genuine `PortSpec` via `instanceof` + `WeakSet`. */
export function assertPortSpec(value: unknown): PortSpec {
  if (!(value instanceof PortSpec) || !validPortSpecs.has(value)) {
    throw RoutingError.invalidParameter(
      "port",
      `expected PortSpec, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

function validateLatencySamples(field: string, value: unknown): number {
  const lat = validateNonNegSafeInt(field, value);
  if (lat > MAX_LATENCY_SAMPLES) {
    throw RoutingError.limitExceeded(
      "MAX_LATENCY_SAMPLES",
      lat,
      MAX_LATENCY_SAMPLES,
    );
  }
  return lat;
}

/** Specification used to insert a node into `RoutingGraph`. */
export class NodeSpec {
  readonly label: string;
  readonly latencySamples: number;
  readonly ports: readonly PortSpec[];

  constructor(
    label: string,
    latencySamples: number,
    ports: readonly PortSpec[],
  ) {
    this.label = validateLabel("node.label", label);
    this.latencySamples = validateLatencySamples(
      "latency_samples",
      latencySamples,
    );
    const rawPorts = copyDenseArray(
      ports,
      "ports",
      MAX_PORTS_PER_NODE,
      "MAX_PORTS_PER_NODE",
    );
    const cleanPorts: PortSpec[] = new Array(rawPorts.length);
    for (let i = 0; i < rawPorts.length; i++) {
      const p = assertPortSpec(rawPorts[i]);
      cleanPorts[i] = new PortSpec(p.name, p.kind, p.direction, p.channels);
    }
    this.ports = Object.freeze(cleanPorts);
    validNodeSpecs.add(this);
    Object.freeze(this);
  }

  /** Construct and validate a `NodeSpec`. */
  static new(
    label: string,
    latencySamples: number,
    ports: readonly PortSpec[],
  ): NodeSpec {
    return new NodeSpec(label, latencySamples, ports);
  }
}

/** Validate that `value` is a genuine `NodeSpec` via `instanceof` + `WeakSet`. */
export function assertNodeSpec(value: unknown): NodeSpec {
  if (!(value instanceof NodeSpec) || !validNodeSpecs.has(value)) {
    throw RoutingError.invalidParameter(
      "spec",
      `expected NodeSpec, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Validated directed edge stored in `RoutingGraph`. */
export class EdgeSpec {
  readonly id: EdgeId;
  readonly srcNode: NodeId;
  readonly srcPort: PortId;
  readonly dstNode: NodeId;
  readonly dstPort: PortId;
  readonly kind: PortKind;

  constructor(
    id: EdgeId,
    srcNode: NodeId,
    srcPort: PortId,
    dstNode: NodeId,
    dstPort: PortId,
    kind: PortKind,
  ) {
    this.id = assertEdgeId(id);
    this.srcNode = assertNodeId(srcNode);
    this.srcPort = assertPortId(srcPort);
    this.dstNode = assertNodeId(dstNode);
    this.dstPort = assertPortId(dstPort);
    if (!VALID_PORT_KINDS.has(kind)) {
      throw RoutingError.invalidParameter(
        "kind",
        `expected PortKind, got ${safeFormatValue(kind)}`,
      );
    }
    this.kind = kind;
    validEdgeSpecs.add(this);
    Object.freeze(this);
  }
}

/** Validate that `value` is a genuine `EdgeSpec` via `instanceof` + `WeakSet`. */
export function assertEdgeSpec(value: unknown): EdgeSpec {
  if (!(value instanceof EdgeSpec) || !validEdgeSpecs.has(value)) {
    throw RoutingError.invalidParameter(
      "edge",
      `expected EdgeSpec, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

interface NodeInternalState {
  latencySamples: number;
  outgoingEdges: number[];
  incomingEdges: number[];
  readonly allocBytes: number;
}

const nodeInternalStates = new WeakMap<NodeRecord, NodeInternalState>();

/** Stored node record exposed via read-only accessors. */
export class NodeRecord {
  readonly id: NodeId;
  readonly label: string;
  readonly ports: readonly PortSpec[];

  constructor(
    id: NodeId,
    label: string,
    latencySamples: number,
    ports: readonly PortSpec[],
    allocBytes: number,
  ) {
    this.id = assertNodeId(id);
    this.label = validateLabel("node.label", label);
    const lat = validateLatencySamples("latency_samples", latencySamples);
    const bytes = validateNonNegSafeInt("alloc_bytes", allocBytes);
    const rawPorts = copyDenseArray(
      ports,
      "ports",
      MAX_PORTS_PER_NODE,
      "MAX_PORTS_PER_NODE",
    );
    const cleanPorts: PortSpec[] = new Array(rawPorts.length);
    for (let i = 0; i < rawPorts.length; i++) {
      cleanPorts[i] = assertPortSpec(rawPorts[i]);
    }
    this.ports = Object.freeze(cleanPorts);
    nodeInternalStates.set(this, {
      latencySamples: lat,
      outgoingEdges: [],
      incomingEdges: [],
      allocBytes: bytes,
    });
    validNodeRecords.add(this);
    Object.freeze(this);
  }

  /** Intrinsic processing latency of this node in samples. */
  get latencySamples(): number {
    const state = nodeInternalStates.get(this);
    return state !== undefined ? state.latencySamples : 0;
  }
}

function getNodeState(record: NodeRecord): NodeInternalState {
  if (!(record instanceof NodeRecord) || !validNodeRecords.has(record)) {
    throw RoutingError.invalidParameter("node", "invalid NodeRecord");
  }
  const state = nodeInternalStates.get(record);
  if (state === undefined) {
    throw RoutingError.invalidParameter("node", "missing NodeRecord state");
  }
  return state;
}

/** Computed PDC latency record for one node in a compiled `RoutingPlan`. */
export class PdcNodeLatency {
  readonly nodeId: NodeId;
  readonly topoRank: number;
  readonly ownLatencySamples: number;
  readonly arrivalLatencySamples: number;
  readonly outputLatencySamples: number;
  readonly sinkDelaySamples: number;
  readonly isSink: boolean;

  constructor(
    nodeId: NodeId,
    topoRank: number,
    ownLatencySamples: number,
    arrivalLatencySamples: number,
    outputLatencySamples: number,
    sinkDelaySamples: number,
    isSink: boolean,
  ) {
    this.nodeId = assertNodeId(nodeId);
    const rank = validateNonNegSafeInt("topo_rank", topoRank);
    if (rank >= MAX_NODES) {
      throw RoutingError.outOfBounds("topo_rank out of bounds");
    }
    this.topoRank = rank;
    this.ownLatencySamples = validateLatencySamples(
      "own_latency_samples",
      ownLatencySamples,
    );
    this.arrivalLatencySamples = validateLatencySamples(
      "arrival_latency_samples",
      arrivalLatencySamples,
    );
    this.outputLatencySamples = validateLatencySamples(
      "output_latency_samples",
      outputLatencySamples,
    );
    this.sinkDelaySamples = validateLatencySamples(
      "sink_delay_samples",
      sinkDelaySamples,
    );
    if (typeof isSink !== "boolean") {
      throw RoutingError.invalidParameter(
        "is_sink",
        `expected boolean, got ${safeFormatValue(isSink)}`,
      );
    }
    this.isSink = isSink;
    validPdcNodeLatencies.add(this);
    Object.freeze(this);
  }
}

function assertPdcNodeLatency(value: unknown): PdcNodeLatency {
  if (!(value instanceof PdcNodeLatency) || !validPdcNodeLatencies.has(value)) {
    throw RoutingError.invalidParameter(
      "node_latency",
      `expected PdcNodeLatency, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Computed PDC delay-line compensation for one edge in a `RoutingPlan`. */
export class PdcEdgeDelay {
  readonly edgeId: EdgeId;
  readonly srcNode: NodeId;
  readonly dstNode: NodeId;
  readonly kind: PortKind;
  readonly edgeArrivalSamples: number;
  readonly targetArrivalSamples: number;
  readonly branchDelaySamples: number;

  constructor(
    edgeId: EdgeId,
    srcNode: NodeId,
    dstNode: NodeId,
    kind: PortKind,
    edgeArrivalSamples: number,
    targetArrivalSamples: number,
    branchDelaySamples: number,
  ) {
    this.edgeId = assertEdgeId(edgeId);
    this.srcNode = assertNodeId(srcNode);
    this.dstNode = assertNodeId(dstNode);
    if (!VALID_PORT_KINDS.has(kind)) {
      throw RoutingError.invalidParameter(
        "kind",
        `expected PortKind, got ${safeFormatValue(kind)}`,
      );
    }
    this.kind = kind;
    this.edgeArrivalSamples = validateLatencySamples(
      "edge_arrival_samples",
      edgeArrivalSamples,
    );
    this.targetArrivalSamples = validateLatencySamples(
      "target_arrival_samples",
      targetArrivalSamples,
    );
    this.branchDelaySamples = validateLatencySamples(
      "branch_delay_samples",
      branchDelaySamples,
    );
    validPdcEdgeDelays.add(this);
    Object.freeze(this);
  }
}

function assertPdcEdgeDelay(value: unknown): PdcEdgeDelay {
  if (!(value instanceof PdcEdgeDelay) || !validPdcEdgeDelays.has(value)) {
    throw RoutingError.invalidParameter(
      "edge_delay",
      `expected PdcEdgeDelay, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Compiled deterministic topological execution order and exact PDC solution. */
export class RoutingPlan {
  readonly topoOrder: readonly NodeId[];
  readonly totalLatencySamples: number;
  readonly nodeLatencies: readonly PdcNodeLatency[];
  readonly edgeDelays: readonly PdcEdgeDelay[];

  constructor(
    topoOrder: readonly NodeId[],
    totalLatencySamples: number,
    nodeLatencies: readonly PdcNodeLatency[],
    edgeDelays: readonly PdcEdgeDelay[],
  ) {
    const rawTopo = copyDenseArray(
      topoOrder,
      "topo_order",
      MAX_NODES,
      "MAX_NODES",
    );
    const cleanTopo: NodeId[] = new Array(rawTopo.length);
    for (let i = 0; i < rawTopo.length; i++) {
      cleanTopo[i] = assertNodeId(rawTopo[i]);
    }
    this.topoOrder = Object.freeze(cleanTopo);
    this.totalLatencySamples = validateLatencySamples(
      "total_latency_samples",
      totalLatencySamples,
    );

    const rawNodeLat = copyDenseArray(
      nodeLatencies,
      "node_latencies",
      MAX_NODES,
      "MAX_NODES",
    );
    const cleanNodeLat: PdcNodeLatency[] = new Array(rawNodeLat.length);
    for (let i = 0; i < rawNodeLat.length; i++) {
      cleanNodeLat[i] = assertPdcNodeLatency(rawNodeLat[i]);
    }
    this.nodeLatencies = Object.freeze(cleanNodeLat);

    const rawEdgeDelays = copyDenseArray(
      edgeDelays,
      "edge_delays",
      MAX_EDGES,
      "MAX_EDGES",
    );
    const cleanEdgeDelays: PdcEdgeDelay[] = new Array(rawEdgeDelays.length);
    for (let i = 0; i < rawEdgeDelays.length; i++) {
      cleanEdgeDelays[i] = assertPdcEdgeDelay(rawEdgeDelays[i]);
    }
    this.edgeDelays = Object.freeze(cleanEdgeDelays);

    validRoutingPlans.add(this);
    Object.freeze(this);
  }

  /** Look up the compiled `PdcNodeLatency` for `nodeId`. */
  nodeLatency(nodeId: NodeId): PdcNodeLatency | undefined {
    const nid = assertNodeId(nodeId);
    for (let i = 0; i < this.nodeLatencies.length; i++) {
      if (this.nodeLatencies[i].nodeId.value === nid.value) {
        return this.nodeLatencies[i];
      }
    }
    return undefined;
  }

  /** Look up the compiled `PdcEdgeDelay` for `edgeId`. */
  edgeDelay(edgeId: EdgeId): PdcEdgeDelay | undefined {
    const eid = assertEdgeId(edgeId);
    for (let i = 0; i < this.edgeDelays.length; i++) {
      if (this.edgeDelays[i].edgeId.value === eid.value) {
        return this.edgeDelays[i];
      }
    }
    return undefined;
  }
}

/** Validate that `value` is a genuine `RoutingPlan` via `instanceof` + `WeakSet`. */
export function assertRoutingPlan(value: unknown): RoutingPlan {
  if (!(value instanceof RoutingPlan) || !validRoutingPlans.has(value)) {
    throw RoutingError.invalidParameter(
      "plan",
      `expected RoutingPlan, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/**
 * Iterative binary min-heap keyed by ascending `NodeId.value` (tie-breaking by
 * index) so Kahn topological sort is deterministic and recursion-free (**CWE-674**).
 */
class MinNodeHeap {
  readonly #nodeIds: number[] = [];
  readonly #indices: number[] = [];

  get size(): number {
    return this.#nodeIds.length;
  }

  push(nodeIdValue: number, idx: number): void {
    this.#nodeIds.push(nodeIdValue);
    this.#indices.push(idx);
    let i = this.#nodeIds.length - 1;
    while (i > 0) {
      const parent = (i - 1) >> 1;
      if (!this.#lessThan(i, parent)) {
        break;
      }
      this.#swap(i, parent);
      i = parent;
    }
  }

  pop(): readonly [number, number] | undefined {
    const n = this.#nodeIds.length;
    if (n === 0) {
      return undefined;
    }
    const topId = this.#nodeIds[0];
    const topIdx = this.#indices[0];
    const lastId = this.#nodeIds.pop()!;
    const lastIdx = this.#indices.pop()!;
    if (n > 1) {
      this.#nodeIds[0] = lastId;
      this.#indices[0] = lastIdx;
      let i = 0;
      const len = this.#nodeIds.length;
      while (true) {
        const left = 2 * i + 1;
        if (left >= len) {
          break;
        }
        const right = left + 1;
        let smallest = left;
        if (right < len && this.#lessThan(right, left)) {
          smallest = right;
        }
        if (!this.#lessThan(smallest, i)) {
          break;
        }
        this.#swap(i, smallest);
        i = smallest;
      }
    }
    return [topId, topIdx];
  }

  #lessThan(a: number, b: number): boolean {
    if (this.#nodeIds[a] !== this.#nodeIds[b]) {
      return this.#nodeIds[a] < this.#nodeIds[b];
    }
    return this.#indices[a] < this.#indices[b];
  }

  #swap(a: number, b: number): void {
    const tid = this.#nodeIds[a];
    this.#nodeIds[a] = this.#nodeIds[b];
    this.#nodeIds[b] = tid;
    const tidx = this.#indices[a];
    this.#indices[a] = this.#indices[b];
    this.#indices[b] = tidx;
  }
}

function validatePortConnection(src: PortSpec, dst: PortSpec): PortKind {
  if (src.direction !== PortDirection.Output) {
    throw RoutingError.portMismatch(
      `source port '${src.name}' must be an Output port`,
    );
  }
  if (dst.direction !== PortDirection.Input) {
    throw RoutingError.portMismatch(
      `destination port '${dst.name}' must be an Input port`,
    );
  }
  let kind: PortKind;
  if (src.kind === PortKind.Audio && dst.kind === PortKind.Audio) {
    kind = PortKind.Audio;
  } else if (src.kind === PortKind.Midi && dst.kind === PortKind.Midi) {
    kind = PortKind.Midi;
  } else if (
    (src.kind === PortKind.Sidechain || src.kind === PortKind.Audio) &&
    dst.kind === PortKind.Sidechain
  ) {
    kind = PortKind.Sidechain;
  } else {
    throw RoutingError.portMismatch(
      `incompatible port kinds: ${src.kind} -> ${dst.kind}`,
    );
  }
  if (src.channels !== dst.channels) {
    throw RoutingError.portMismatch(
      `channel count mismatch: src '${src.name}' has ${src.channels}, dst '${dst.name}' has ${dst.channels}`,
    );
  }
  return kind;
}

/**
 * Headless Audio/MIDI/Sidechain DAG routing graph with incremental validation,
 * iterative cycle rejection, atomic node/edge removal, deterministic min-`NodeId`
 * Kahn topological sorting, and exact longest-path PDC compilation.
 */
export class RoutingGraph {
  readonly #nodes: NodeRecord[] = [];
  readonly #edges: EdgeSpec[] = [];
  #nextNodeId = 0;
  #nextEdgeId = 0;
  readonly #alloc = new AllocTracker();
  #dirty = false;
  #cachedPlan: RoutingPlan | undefined = undefined;

  constructor() {
    validRoutingGraphs.add(this);
  }

  /** Active node count (`<= MAX_NODES`). */
  nodeCount(): number {
    return this.#nodes.length;
  }

  /** Active edge count (`<= MAX_EDGES`). */
  edgeCount(): number {
    return this.#edges.length;
  }

  /** Cumulative tracked allocation bytes across nodes, ports, and edges. */
  allocatedBytes(): number {
    return this.#alloc.allocatedBytes();
  }

  /** Whether the graph changed since the last successful `compile`. */
  isDirty(): boolean {
    return this.#dirty;
  }

  /** Most recently compiled `RoutingPlan`, if clean and available. */
  cachedPlan(): RoutingPlan | undefined {
    return this.#dirty ? undefined : this.#cachedPlan;
  }

  /** Look up a node by `NodeId` via binary search (`O(log N)`). */
  node(nodeId: NodeId): NodeRecord | undefined {
    const nid = assertNodeId(nodeId);
    const idx = this.#nodeIndex(nid);
    return idx !== undefined ? this.#nodes[idx] : undefined;
  }

  /** Read-only snapshot of active edges. */
  edges(): readonly EdgeSpec[] {
    return Object.freeze([...this.#edges]);
  }

  /** Look up an edge by `EdgeId`. */
  edge(edgeId: EdgeId): EdgeSpec | undefined {
    const eid = assertEdgeId(edgeId);
    for (let i = 0; i < this.#edges.length; i++) {
      if (this.#edges[i].id.value === eid.value) {
        return this.#edges[i];
      }
    }
    return undefined;
  }

  #nodeIndex(nodeId: NodeId): number | undefined {
    const target = nodeId.value;
    let lo = 0;
    let hi = this.#nodes.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      const midVal = this.#nodes[mid].id.value;
      if (midVal === target) {
        return mid;
      }
      if (midVal < target) {
        lo = mid + 1;
      } else {
        hi = mid;
      }
    }
    return undefined;
  }

  /** Insert a validated node without cloning existing nodes or edges. */
  addNode(spec: NodeSpec, budget?: WorkBudget): NodeId {
    const b = resolveWorkBudget(budget);
    const s = assertNodeSpec(spec);
    validateNodeBudgetU64(BigInt(this.#nodes.length), 1n);

    const validated = NodeSpec.new(s.label, s.latencySamples, s.ports);
    const workUnits = Math.max(validated.ports.length, 1);
    b.checkAvailable(workUnits);

    const nodeIdRaw = this.#nextNodeId;
    if (nodeIdRaw > U32_MAX) {
      throw RoutingError.arithmeticOverflow("next_node_id");
    }
    const nextId = nodeIdRaw + 1;

    let portBytes = 0;
    for (let i = 0; i < validated.ports.length; i++) {
      portBytes +=
        PORT_SPEC_BASE_BYTES +
        utf8Encoder.encode(validated.ports[i].name).byteLength;
    }
    const nodeBytes =
      NODE_RECORD_BASE_BYTES +
      utf8Encoder.encode(validated.label).byteLength +
      portBytes;

    this.#alloc.reserve(nodeBytes);
    b.charge(workUnits);

    const nid = new NodeId(nodeIdRaw);
    this.#nextNodeId = nextId;
    this.#nodes.push(
      new NodeRecord(
        nid,
        validated.label,
        validated.latencySamples,
        validated.ports,
        nodeBytes,
      ),
    );
    this.#dirty = true;
    this.#cachedPlan = undefined;
    return nid;
  }

  /** Update a node's intrinsic processing latency atomically. */
  setNodeLatency(nodeId: NodeId, latencySamples: number): void {
    const nid = assertNodeId(nodeId);
    const lat = validateLatencySamples("latency_samples", latencySamples);
    const idx = this.#nodeIndex(nid);
    if (idx === undefined) {
      throw RoutingError.notFound("node", nid.value);
    }
    getNodeState(this.#nodes[idx]).latencySamples = lat;
    this.#dirty = true;
    this.#cachedPlan = undefined;
  }

  /**
   * Add a typed directed edge `(srcNode:srcPort -> dstNode:dstPort)`.
   *
   * Performs upfront budget checks, port compatibility checks, duplicate edge
   * detection, and iterative reachability cycle checks before mutating state.
   */
  addEdge(
    srcNode: NodeId,
    srcPort: PortId,
    dstNode: NodeId,
    dstPort: PortId,
    budget?: WorkBudget,
  ): EdgeId {
    const b = resolveWorkBudget(budget);
    const sNode = assertNodeId(srcNode);
    const sPort = assertPortId(srcPort);
    const dNode = assertNodeId(dstNode);
    const dPort = assertPortId(dstPort);

    validateEdgeBudgetU64(BigInt(this.#edges.length), 1n);
    b.checkAvailable(1);

    const srcIdx = this.#nodeIndex(sNode);
    if (srcIdx === undefined) {
      throw RoutingError.notFound("node", sNode.value);
    }
    const dstIdx = this.#nodeIndex(dNode);
    if (dstIdx === undefined) {
      throw RoutingError.notFound("node", dNode.value);
    }

    const srcPorts = this.#nodes[srcIdx].ports;
    if (sPort.value >= srcPorts.length) {
      throw RoutingError.notFound("port", sPort.value);
    }
    const dstPorts = this.#nodes[dstIdx].ports;
    if (dPort.value >= dstPorts.length) {
      throw RoutingError.notFound("port", dPort.value);
    }

    const edgeKind = validatePortConnection(
      srcPorts[sPort.value],
      dstPorts[dPort.value],
    );

    if (sNode.value === dNode.value) {
      b.charge(1);
      throw RoutingError.cycleDetected(sNode.value, dNode.value);
    }

    const srcState = getNodeState(this.#nodes[srcIdx]);
    for (let i = 0; i < srcState.outgoingEdges.length; i++) {
      b.charge(1);
      const e = this.#edges[srcState.outgoingEdges[i]];
      if (
        e.srcPort.value === sPort.value &&
        e.dstNode.value === dNode.value &&
        e.dstPort.value === dPort.value
      ) {
        throw RoutingError.duplicateEdge(
          sNode.value,
          sPort.value,
          dNode.value,
          dPort.value,
        );
      }
    }

    if (this.#isReachableIterative(dstIdx, srcIdx, b)) {
      throw RoutingError.cycleDetected(sNode.value, dNode.value);
    }

    const edgeIdRaw = this.#nextEdgeId;
    if (edgeIdRaw >= Number.MAX_SAFE_INTEGER) {
      throw RoutingError.arithmeticOverflow("next_edge_id");
    }
    const nextEdgeId = edgeIdRaw + 1;

    this.#alloc.reserve(EDGE_SPEC_BYTES);
    const edgeIdx = this.#edges.length;
    const eid = new EdgeId(edgeIdRaw);
    this.#nextEdgeId = nextEdgeId;
    this.#edges.push(new EdgeSpec(eid, sNode, sPort, dNode, dPort, edgeKind));
    srcState.outgoingEdges.push(edgeIdx);
    getNodeState(this.#nodes[dstIdx]).incomingEdges.push(edgeIdx);
    this.#dirty = true;
    this.#cachedPlan = undefined;
    return eid;
  }

  /** Remove a directed edge by `EdgeId` atomically, charging scan & repair work. */
  removeEdge(edgeId: EdgeId, budget?: WorkBudget): void {
    const b = resolveWorkBudget(budget);
    const eid = assertEdgeId(edgeId);
    b.checkAvailable(1);

    let foundPos: number | undefined = undefined;
    for (let i = 0; i < this.#edges.length; i++) {
      b.charge(1);
      if (this.#edges[i].id.value === eid.value) {
        foundPos = i;
        break;
      }
    }
    if (foundPos === undefined) {
      throw RoutingError.notFound("edge", eid.value);
    }

    const repairWork = Math.max(this.#edgeRemovalRepairCost(foundPos), 1);
    b.checkAvailable(repairWork);
    b.charge(repairWork);

    this.#removeEdgeAtIndex(foundPos);
    this.#dirty = true;
    this.#cachedPlan = undefined;
  }

  /**
   * Remove a node and all incident edges atomically without cloning remaining
   * nodes. Computes and charges the full incident-edge and node removal work
   * upfront before mutating graph state.
   */
  removeNode(nodeId: NodeId, budget?: WorkBudget): void {
    const b = resolveWorkBudget(budget);
    const nid = assertNodeId(nodeId);
    b.checkAvailable(1);
    b.charge(1);

    const idx = this.#nodeIndex(nid);
    if (idx === undefined) {
      throw RoutingError.notFound("node", nid.value);
    }

    const state = getNodeState(this.#nodes[idx]);
    const incidentSet = new Set<number>();
    for (let i = 0; i < state.outgoingEdges.length; i++) {
      incidentSet.add(state.outgoingEdges[i]);
    }
    for (let i = 0; i < state.incomingEdges.length; i++) {
      incidentSet.add(state.incomingEdges[i]);
    }
    const incident = Array.from(incidentSet);
    incident.sort((a, c) => c - a);

    let mutationWork = this.#nodes.length - idx;
    for (let i = 0; i < incident.length; i++) {
      const stepCost = 1 + this.#edgeRemovalRepairCost(incident[i]);
      if (stepCost > Number.MAX_SAFE_INTEGER - mutationWork) {
        throw RoutingError.arithmeticOverflow("remove_node work cost");
      }
      mutationWork += stepCost;
    }

    b.checkAvailable(mutationWork);
    b.charge(mutationWork);

    for (let i = 0; i < incident.length; i++) {
      this.#removeEdgeAtIndex(incident[i]);
    }

    const removed = this.#nodes.splice(idx, 1)[0];
    this.#alloc.release(getNodeState(removed).allocBytes);
    this.#dirty = true;
    this.#cachedPlan = undefined;
  }

  #edgeRemovalRepairCost(edgeIdx: number): number {
    const edge = this.#edges[edgeIdx];
    let cost = 0;
    const srcIdx = this.#nodeIndex(edge.srcNode);
    if (srcIdx !== undefined) {
      cost += getNodeState(this.#nodes[srcIdx]).outgoingEdges.length;
    }
    const dstIdx = this.#nodeIndex(edge.dstNode);
    if (dstIdx !== undefined) {
      cost += getNodeState(this.#nodes[dstIdx]).incomingEdges.length;
    }
    const lastIdx = Math.max(0, this.#edges.length - 1);
    if (edgeIdx < lastIdx) {
      const moved = this.#edges[lastIdx];
      const mSrc = this.#nodeIndex(moved.srcNode);
      if (mSrc !== undefined) {
        cost += getNodeState(this.#nodes[mSrc]).outgoingEdges.length;
      }
      const mDst = this.#nodeIndex(moved.dstNode);
      if (mDst !== undefined) {
        cost += getNodeState(this.#nodes[mDst]).incomingEdges.length;
      }
    }
    return cost;
  }

  #removeEdgeAtIndex(edgeIdx: number): void {
    const lastIdx = this.#edges.length - 1;
    let removed: EdgeSpec;
    if (edgeIdx === lastIdx) {
      removed = this.#edges.pop()!;
    } else {
      removed = this.#edges[edgeIdx];
      this.#edges[edgeIdx] = this.#edges.pop()!;
    }

    const srcIdx = this.#nodeIndex(removed.srcNode);
    if (srcIdx !== undefined) {
      const out = getNodeState(this.#nodes[srcIdx]).outgoingEdges;
      const filtered: number[] = [];
      for (let i = 0; i < out.length; i++) {
        if (out[i] !== edgeIdx) {
          filtered.push(out[i]);
        }
      }
      getNodeState(this.#nodes[srcIdx]).outgoingEdges = filtered;
    }
    const dstIdx = this.#nodeIndex(removed.dstNode);
    if (dstIdx !== undefined) {
      const inc = getNodeState(this.#nodes[dstIdx]).incomingEdges;
      const filtered: number[] = [];
      for (let i = 0; i < inc.length; i++) {
        if (inc[i] !== edgeIdx) {
          filtered.push(inc[i]);
        }
      }
      getNodeState(this.#nodes[dstIdx]).incomingEdges = filtered;
    }

    if (edgeIdx < this.#edges.length) {
      const oldIdx = this.#edges.length;
      const moved = this.#edges[edgeIdx];
      const mSrc = this.#nodeIndex(moved.srcNode);
      if (mSrc !== undefined) {
        const outList = getNodeState(this.#nodes[mSrc]).outgoingEdges;
        for (let i = 0; i < outList.length; i++) {
          if (outList[i] === oldIdx) {
            outList[i] = edgeIdx;
          }
        }
      }
      const mDst = this.#nodeIndex(moved.dstNode);
      if (mDst !== undefined) {
        const inList = getNodeState(this.#nodes[mDst]).incomingEdges;
        for (let i = 0; i < inList.length; i++) {
          if (inList[i] === oldIdx) {
            inList[i] = edgeIdx;
          }
        }
      }
    }

    this.#alloc.release(EDGE_SPEC_BYTES);
  }

  #isReachableIterative(
    startIdx: number,
    goalIdx: number,
    budget: WorkBudget,
  ): boolean {
    const n = this.#nodes.length;
    const visited = new Uint8Array(n);
    const stack: number[] = [startIdx];
    visited[startIdx] = 1;

    while (stack.length > 0) {
      const curIdx = stack.pop()!;
      budget.charge(1);
      if (curIdx === goalIdx) {
        return true;
      }
      const outgoing = getNodeState(this.#nodes[curIdx]).outgoingEdges;
      for (let i = 0; i < outgoing.length; i++) {
        budget.charge(1);
        const nextNode = this.#edges[outgoing[i]].dstNode;
        const nextIdx = this.#nodeIndex(nextNode);
        if (nextIdx === undefined) {
          throw RoutingError.notFound("node", nextNode.value);
        }
        if (nextIdx === goalIdx) {
          return true;
        }
        if (visited[nextIdx] === 0) {
          visited[nextIdx] = 1;
          stack.push(nextIdx);
        }
      }
    }
    return false;
  }

  /**
   * Compile deterministic iterative Kahn topological order and exact longest-path
   * PDC solution.
   *
   * Returns the cached `RoutingPlan` in `O(1)` when clean; when dirty, checks
   * upfront `WorkBudget`, runs iterative Kahn's algorithm with min-`NodeId`
   * tie-breaking, solves longest-path latencies, and caches the result.
   */
  compile(budget?: WorkBudget): RoutingPlan {
    const b = resolveWorkBudget(budget);
    if (!this.#dirty && this.#cachedPlan !== undefined) {
      b.charge(1);
      return this.#cachedPlan;
    }

    const n = this.#nodes.length;
    const m = this.#edges.length;
    const needed = Math.max(3 * n + 2 * m, 1);
    b.checkAvailable(needed);

    if (n === 0) {
      b.charge(1);
      const plan = new RoutingPlan([], 0, [], []);
      this.#cachedPlan = plan;
      this.#dirty = false;
      return plan;
    }

    const indegree = new Int32Array(n);
    const heap = new MinNodeHeap();
    for (let idx = 0; idx < n; idx++) {
      const deg = getNodeState(this.#nodes[idx]).incomingEdges.length;
      indegree[idx] = deg;
      if (deg === 0) {
        heap.push(this.#nodes[idx].id.value, idx);
      }
    }

    const topoOrder: NodeId[] = [];
    const topoIndices: number[] = [];
    const rankOfIdx = new Int32Array(n);
    const arrivalOfIdx = new Float64Array(n);

    let rank = 0;
    while (heap.size > 0) {
      const popped = heap.pop()!;
      const uIdx = popped[1];
      b.charge(1);

      const uNode = this.#nodes[uIdx];
      const uState = getNodeState(uNode);
      const uOutputLat = Number(
        advancePdcLatencyU64(
          BigInt(arrivalOfIdx[uIdx]),
          BigInt(uState.latencySamples),
        ).samples,
      );

      rankOfIdx[uIdx] = rank;
      topoOrder.push(uNode.id);
      topoIndices.push(uIdx);

      for (let i = 0; i < uState.outgoingEdges.length; i++) {
        b.charge(1);
        const edge = this.#edges[uState.outgoingEdges[i]];
        const vIdx = this.#nodeIndex(edge.dstNode);
        if (vIdx === undefined) {
          throw RoutingError.notFound("node", edge.dstNode.value);
        }

        if (uOutputLat > arrivalOfIdx[vIdx]) {
          arrivalOfIdx[vIdx] = uOutputLat;
        }

        const step = validateTopoStepU64(
          BigInt(indegree[vIdx]),
          BigInt(rank),
          BigInt(n),
        );
        const nextDeg = Number(step.nextIndegree);
        indegree[vIdx] = nextDeg;
        if (nextDeg === 0) {
          heap.push(this.#nodes[vIdx].id.value, vIdx);
        }
      }

      rank += 1;
    }

    if (topoOrder.length !== n) {
      throw RoutingError.cycleDetected(0, 0);
    }

    const outputOfIdx = new Float64Array(n);
    let totalLatencySamples = 0;
    for (let i = 0; i < topoIndices.length; i++) {
      const uIdx = topoIndices[i];
      b.charge(1);
      const outLat = Number(
        advancePdcLatencyU64(
          BigInt(arrivalOfIdx[uIdx]),
          BigInt(getNodeState(this.#nodes[uIdx]).latencySamples),
        ).samples,
      );
      outputOfIdx[uIdx] = outLat;
      if (outLat > totalLatencySamples) {
        totalLatencySamples = outLat;
      }
    }

    const nodeLatencies: PdcNodeLatency[] = new Array(topoIndices.length);
    for (let i = 0; i < topoIndices.length; i++) {
      const uIdx = topoIndices[i];
      b.charge(1);
      const node = this.#nodes[uIdx];
      const uState = getNodeState(node);
      const isSink = uState.outgoingEdges.length === 0;
      let sinkDelay = 0;
      if (isSink) {
        if (totalLatencySamples < outputOfIdx[uIdx]) {
          throw RoutingError.arithmeticOverflow("sink delay subtraction");
        }
        sinkDelay = totalLatencySamples - outputOfIdx[uIdx];
      }
      nodeLatencies[i] = new PdcNodeLatency(
        node.id,
        rankOfIdx[uIdx],
        uState.latencySamples,
        arrivalOfIdx[uIdx],
        outputOfIdx[uIdx],
        sinkDelay,
        isSink,
      );
    }

    const edgeDelays: PdcEdgeDelay[] = new Array(m);
    for (let i = 0; i < m; i++) {
      b.charge(1);
      const edge = this.#edges[i];
      const srcIdx = this.#nodeIndex(edge.srcNode);
      if (srcIdx === undefined) {
        throw RoutingError.notFound("node", edge.srcNode.value);
      }
      const dstIdx = this.#nodeIndex(edge.dstNode);
      if (dstIdx === undefined) {
        throw RoutingError.notFound("node", edge.dstNode.value);
      }
      const comp = computeBranchDelayU64(
        BigInt(arrivalOfIdx[dstIdx]),
        BigInt(arrivalOfIdx[srcIdx]),
        BigInt(getNodeState(this.#nodes[srcIdx]).latencySamples),
      );
      edgeDelays[i] = new PdcEdgeDelay(
        edge.id,
        edge.srcNode,
        edge.dstNode,
        edge.kind,
        Number(comp.edgeArrival),
        arrivalOfIdx[dstIdx],
        Number(comp.branchDelay),
      );
    }

    const plan = new RoutingPlan(
      topoOrder,
      totalLatencySamples,
      nodeLatencies,
      edgeDelays,
    );
    this.#cachedPlan = plan;
    this.#dirty = false;
    return plan;
  }
}

/** Validate that `value` is a genuine `RoutingGraph` via `instanceof` + `WeakSet`. */
export function assertRoutingGraph(value: unknown): RoutingGraph {
  if (!(value instanceof RoutingGraph) || !validRoutingGraphs.has(value)) {
    throw RoutingError.invalidParameter(
      "graph",
      `expected RoutingGraph, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}
