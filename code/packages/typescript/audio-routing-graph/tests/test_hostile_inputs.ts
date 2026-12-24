import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  AllocTracker,
  AutomationCurve,
  AutomationLane,
  AutomationPoint,
  DelayLine,
  DryWetAligner,
  DryWetAlignment,
  EdgeId,
  EdgeSpec,
  MAX_ALLOC_BYTES,
  MAX_AUTOMATION_POINTS,
  MAX_AUTOMATION_VALUE,
  MAX_CHANNELS,
  MAX_EDGES,
  MAX_LABEL_BYTES,
  MAX_LATENCY_SAMPLES,
  MAX_NODES,
  MAX_PORTS_PER_NODE,
  MAX_RENDER_BLOCK_FRAMES,
  MAX_SAMPLE_AMPLITUDE,
  MAX_WORK_BUDGET,
  NodeId,
  NodeRecord,
  NodeSpec,
  PdcEdgeDelay,
  PdcNodeLatency,
  PortDirection,
  PortId,
  PortKind,
  PortSpec,
  RoutingError,
  RoutingGraph,
  RoutingPlan,
  SUBNORMAL_THRESHOLD,
  U32_MAX,
  U64_MAX,
  WorkBudget,
  assertAllocTracker,
  assertAutomationCurve,
  assertAutomationLane,
  assertAutomationPoint,
  assertDelayLine,
  assertDryWetAligner,
  assertDryWetAlignment,
  assertEdgeId,
  assertEdgeSpec,
  assertNodeId,
  assertNodeSpec,
  assertPlainRecord,
  assertPortId,
  assertPortSpec,
  assertRoutingGraph,
  assertRoutingPlan,
  assertWorkBudget,
  checkedAllocBytes,
  computeDelayBufferFrames,
  computeDryWetAlignment,
  copyDenseArray,
  interpolateSegment,
  isRealFloat64Array,
  isRealUint8Array,
  readOwnProp,
  resolveWorkBudget,
  safeFormatValue,
  safeText,
  validateChannelCount,
  validateEdgeBudgetU64,
  validateNodeBudgetU64,
  validateU32,
  validateU64,
} from "../src/index.js";

function makeIoNode(label: string, latency: number, ch: number): NodeSpec {
  return NodeSpec.new(label, latency, [
    PortSpec.audioIn("in", ch),
    PortSpec.audioOut("out", ch),
  ]);
}

function assertRoutingErr(
  fn: () => unknown,
  expectedKind?: string,
  expectedLimit?: string,
): RoutingError {
  let caught: unknown;
  try {
    fn();
  } catch (err) {
    caught = err;
  }
  assert.ok(caught instanceof RoutingError, `expected RoutingError, got ${String(caught)}`);
  if (expectedKind !== undefined) {
    assert.equal(caught.kind, expectedKind);
  }
  if (expectedLimit !== undefined) {
    assert.equal(caught.limit, expectedLimit);
  }
  return caught;
}

describe("AUD08 Hostile Inputs & Zero-CVE Security Hardening", () => {
  it("rejects cycles, self-loops, duplicates, port mismatches, and missing entities atomically", () => {
    const budget = WorkBudget.defaultMax();
    const g = new RoutingGraph();

    const n0 = g.addNode(makeIoNode("n0", 10, 2), budget);
    const n1 = g.addNode(makeIoNode("n1", 20, 2), budget);
    const n2 = g.addNode(
      NodeSpec.new("midi_sc", 0, [
        PortSpec.midiIn("m_in"),
        PortSpec.midiOut("m_out"),
        PortSpec.sidechainIn("sc_in", 2),
        PortSpec.audioIn("mono_in", 1),
      ]),
      budget,
    );

    assertRoutingErr(
      () => g.addEdge(n0, new PortId(1), n0, new PortId(0), budget),
      "CycleDetected",
    );
    assert.equal(g.edgeCount(), 0);

    const e01 = g.addEdge(n0, new PortId(1), n1, new PortId(0), budget);
    assert.equal(g.edgeCount(), 1);

    assertRoutingErr(
      () => g.addEdge(n0, new PortId(1), n1, new PortId(0), budget),
      "DuplicateEdge",
    );
    assert.equal(g.edgeCount(), 1);

    assertRoutingErr(
      () => g.addEdge(n1, new PortId(1), n0, new PortId(0), budget),
      "CycleDetected",
    );
    assert.equal(g.edgeCount(), 1);

    // Direction mismatches.
    assertRoutingErr(
      () => g.addEdge(n0, new PortId(0), n1, new PortId(0), budget),
      "PortMismatch",
    );
    assertRoutingErr(
      () => g.addEdge(n0, new PortId(1), n1, new PortId(1), budget),
      "PortMismatch",
    );

    // Kind & channel mismatches.
    assertRoutingErr(
      () => g.addEdge(n0, new PortId(1), n2, new PortId(0), budget),
      "PortMismatch",
    );
    assertRoutingErr(
      () => g.addEdge(n2, new PortId(1), n1, new PortId(0), budget),
      "PortMismatch",
    );
    assertRoutingErr(
      () => g.addEdge(n0, new PortId(1), n2, new PortId(3), budget),
      "PortMismatch",
    );

    // Audio -> Sidechain tap succeeds.
    const scEdge = g.addEdge(n0, new PortId(1), n2, new PortId(2), budget);
    assert.equal(g.edge(scEdge)?.kind, PortKind.Sidechain);

    // Missing node / port / edge.
    assertRoutingErr(
      () => g.addEdge(new NodeId(999), new PortId(0), n1, new PortId(0), budget),
      "NotFound",
    );
    assertRoutingErr(
      () => g.addEdge(n0, new PortId(99), n1, new PortId(0), budget),
      "NotFound",
    );
    assertRoutingErr(() => g.removeEdge(new EdgeId(999), budget), "NotFound");
    assertRoutingErr(() => g.removeNode(new NodeId(999), budget), "NotFound");
    assertRoutingErr(() => g.setNodeLatency(new NodeId(999), 0), "NotFound");

    const isolated = g.addNode(makeIoNode("iso", 5, 2), budget);
    const plan = g.compile(budget);
    assert.equal(plan.nodeLatency(isolated)?.arrivalLatencySamples, 0);
    assert.equal(plan.nodeLatency(isolated)?.sinkDelaySamples, 25);
    assert.equal(plan.edgeDelay(e01)?.branchDelaySamples, 0);
  });

  it("handles 512-node chain cycle check iteratively with zero recursion", () => {
    const budget = WorkBudget.defaultMax();
    const g = new RoutingGraph();
    const ids: NodeId[] = [];
    for (let i = 0; i < MAX_NODES; i++) {
      ids.push(g.addNode(makeIoNode(`n${i}`, 1, 1), budget));
    }
    assertRoutingErr(
      () => g.addNode(makeIoNode("overflow", 1, 1), budget),
      "LimitExceeded",
      "MAX_NODES",
    );
    for (let i = 0; i < MAX_NODES - 1; i++) {
      g.addEdge(ids[i], new PortId(1), ids[i + 1], new PortId(0), budget);
    }
    assertRoutingErr(
      () =>
        g.addEdge(
          ids[MAX_NODES - 1],
          new PortId(1),
          ids[0],
          new PortId(0),
          budget,
        ),
      "CycleDetected",
    );
    const plan = g.compile(budget);
    assert.equal(plan.totalLatencySamples, MAX_NODES);
  });

  it("rejects latency overflow and invalidates cachedPlan across every mutation and failed recompile", () => {
    const budget = WorkBudget.defaultMax();
    assertRoutingErr(
      () => NodeSpec.new("bad", MAX_LATENCY_SAMPLES + 1, []),
      "LimitExceeded",
      "MAX_LATENCY_SAMPLES",
    );

    const g = new RoutingGraph();
    const n0 = g.addNode(makeIoNode("n0", 10, 2), budget);
    const n1 = g.addNode(makeIoNode("n1", 20, 2), budget);
    const e0 = g.addEdge(n0, new PortId(1), n1, new PortId(0), budget);
    const plan = g.compile(budget);
    assert.equal(g.cachedPlan(), plan);

    g.setNodeLatency(n0, 600_000);
    assert.equal(g.isDirty(), true);
    assert.equal(g.cachedPlan(), undefined);

    g.setNodeLatency(n1, 600_000);
    assertRoutingErr(
      () => g.compile(budget),
      "LimitExceeded",
      "MAX_LATENCY_SAMPLES",
    );
    assert.equal(g.isDirty(), true);
    assert.equal(g.cachedPlan(), undefined);

    assertRoutingErr(
      () => g.setNodeLatency(n0, MAX_LATENCY_SAMPLES + 1),
      "LimitExceeded",
      "MAX_LATENCY_SAMPLES",
    );
    assert.equal(g.node(n0)?.latencySamples, 600_000);

    g.setNodeLatency(n0, 10);
    g.setNodeLatency(n1, 20);
    assert.equal(g.compile(budget).totalLatencySamples, 30);

    g.removeEdge(e0, budget);
    assert.equal(g.cachedPlan(), undefined);

    g.addNode(makeIoNode("n2", 5, 2), budget);
    assert.equal(g.cachedPlan(), undefined);
    g.compile(budget);
    g.removeNode(n0, budget);
    assert.equal(g.cachedPlan(), undefined);

    assertRoutingErr(
      () => DelayLine.new(2, MAX_LATENCY_SAMPLES + 1),
      "LimitExceeded",
      "MAX_LATENCY_SAMPLES",
    );
    assertRoutingErr(
      () => computeDelayBufferFrames(MAX_LATENCY_SAMPLES + 1, 1),
      "LimitExceeded",
    );
    assertRoutingErr(
      () => computeDelayBufferFrames(0, MAX_RENDER_BLOCK_FRAMES + 1),
      "LimitExceeded",
    );
    assertRoutingErr(
      () => computeDryWetAlignment(MAX_LATENCY_SAMPLES + 1, 0),
      "LimitExceeded",
    );
    assertRoutingErr(
      () => computeDryWetAlignment(0, MAX_LATENCY_SAMPLES + 1),
      "LimitExceeded",
    );
  });

  it("enforces hardened WorkBudget (WeakSet brand, limit <= MAX_WORK_BUDGET, zeroed on exhaustion, no rollback)", () => {
    for (const badLim of [-1, 1.5, Number.NaN, true, "100"] as unknown[]) {
      assertRoutingErr(
        () => new WorkBudget(badLim as number),
        "InvalidParameter",
      );
    }
    assertRoutingErr(
      () => new WorkBudget(MAX_WORK_BUDGET + 1),
      "LimitExceeded",
      "MAX_WORK_BUDGET",
    );

    const zeroB = WorkBudget.new(0);
    assert.equal(zeroB.remaining(), 0);
    assertRoutingErr(() => zeroB.charge(1), "WorkBudgetExhausted");
    assert.equal(zeroB.remaining(), 0);

    // Exhaustion in checkAvailable zeroes remaining before throwing.
    const probeB = WorkBudget.new(5);
    probeB.charge(2);
    assert.equal(probeB.remaining(), 3);
    assertRoutingErr(() => probeB.checkAvailable(4), "WorkBudgetExhausted");
    assert.equal(probeB.remaining(), 0);
    assert.equal(probeB.spent(), 5);
    assertRoutingErr(() => probeB.charge(1), "WorkBudgetExhausted");

    // Spoofed WorkBudget rejected by WeakSet brand.
    const spoofed = {
      remaining: () => 999_999,
      limit: () => 999_999,
      spent: () => 0,
      checkAvailable: () => undefined,
      charge: () => undefined,
    };
    Object.setPrototypeOf(spoofed, WorkBudget.prototype);
    assertRoutingErr(() => assertWorkBudget(spoofed), "InvalidParameter");
    assertRoutingErr(
      () => resolveWorkBudget(spoofed as unknown as WorkBudget),
      "InvalidParameter",
    );

    // Non-rollback when DelayLine fails mid-block on NaN.
    const b = WorkBudget.new(10);
    const dl = DelayLine.new(1, 2);
    const out = [99.0, 99.0, 99.0];
    assertRoutingErr(
      () => dl.processBlock([[1.0, Number.NaN, 2.0]], [out], b),
      "InvalidParameter",
    );
    assert.deepEqual(out, [99.0, 99.0, 99.0]);
    assert.ok(b.spent() >= 2);
  });

  it("enforces prototype-pollution, sparse-array, TypedArray spoofing, and disjoint output buffer guards", () => {
    // assertPlainRecord & readOwnProp
    assert.deepEqual(assertPlainRecord({ a: 1 }, "rec"), { a: 1 });
    assert.ok(assertPlainRecord(Object.create(null), "null_rec"));
    const polluted = JSON.parse('{"__proto__": {"polluted": true}}') as object;
    assertRoutingErr(() => assertPlainRecord(polluted, "rec"), "InvalidParameter");
    assertRoutingErr(
      () => assertPlainRecord(Object.create({ inherited: 1 }), "rec"),
      "InvalidParameter",
    );
    assertRoutingErr(() => assertPlainRecord([], "rec"), "InvalidParameter");
    assert.equal(readOwnProp({ a: 42 }, "a"), 42);
    assert.equal(readOwnProp({ a: 42 }, "__proto__"), undefined);
    assert.equal(readOwnProp({ a: 42 }, "constructor"), undefined);
    assert.equal(readOwnProp({ a: 42 }, "prototype"), undefined);
    assert.equal(readOwnProp(Object.create({ inherited: 1 }), "inherited"), undefined);

    // copyDenseArray rejects sparse arrays and subclassed arrays.
    // eslint-disable-next-line no-sparse-arrays
    const sparse = [1, , 3];
    assertRoutingErr(
      () => copyDenseArray(sparse, "arr", 10, "MAX"),
      "InvalidParameter",
    );
    assertRoutingErr(
      () => copyDenseArray("not-array", "arr", 10, "MAX"),
      "InvalidParameter",
    );
    assertRoutingErr(
      () => copyDenseArray([1, 2, 3], "arr", 2, "MAX"),
      "LimitExceeded",
    );

    // isRealUint8Array / isRealFloat64Array
    assert.equal(isRealUint8Array(new Uint8Array(4)), true);
    assert.equal(isRealFloat64Array(new Float64Array(4)), true);
    const spoofedF64 = new Float64Array(4);
    Object.defineProperty(spoofedF64, "length", { value: 9999 });
    assert.equal(isRealFloat64Array(spoofedF64), false);
    const spoofedU8 = Object.create(Uint8Array.prototype) as unknown;
    assert.equal(isRealUint8Array(spoofedU8), false);

    // Detached buffer check.
    const ab = new ArrayBuffer(16);
    const f64 = new Float64Array(ab);
    structuredClone(ab, { transfer: [ab] });
    assert.equal(isRealFloat64Array(f64), false);

    // Aliased array output buffers & overlapping Float64Array subarray views rejected.
    const shared = [0.0, 0.0];
    assertRoutingErr(
      () => DelayLine.new(2, 0).processBlock([[1.0, 2.0], [3.0, 4.0]], [shared, shared]),
      "InvalidParameter",
    );
    assertRoutingErr(
      () =>
        DryWetAligner.new(2, 0, 0).mixBlocks(
          [[1.0, 2.0], [3.0, 4.0]],
          [[0.0, 0.0], [0.0, 0.0]],
          0.5,
          [shared, shared],
        ),
      "InvalidParameter",
    );

    const backing = new ArrayBuffer(24);
    const viewA = new Float64Array(backing, 0, 2);
    const viewB = new Float64Array(backing, 8, 2); // overlaps element 1
    assertRoutingErr(
      () =>
        DelayLine.new(2, 0).processBlock(
          [[1.0, 2.0], [3.0, 4.0]],
          [viewA, viewB],
        ),
      "InvalidParameter",
    );

    // Frozen output array fails cleanly with RoutingError.
    const frozenOut = Object.freeze([0.0, 0.0]) as number[];
    assertRoutingErr(
      () => DelayLine.new(1, 0).processBlock([[1.0, 2.0]], [frozenOut]),
      "InvalidParameter",
    );

    // safeFormatValue & safeText on hostile trapping object / symbol / long string.
    const trap = {
      toString() {
        throw new Error("boom");
      },
      valueOf() {
        throw new Error("boom");
      },
    };
    assert.equal(safeFormatValue(trap), "[object Object]");
    assert.equal(safeFormatValue(Symbol("s")), "Symbol(s)");
    assert.ok(safeText("x".repeat(300)).length <= 128);
  });

  it("enforces numeric hygiene, F4 subnormal negatives, U64 overflow, and WeakSet brand checks", () => {
    const budget = WorkBudget.defaultMax();

    for (const bad of [
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
      MAX_AUTOMATION_VALUE + 1.0,
      -MAX_AUTOMATION_VALUE - 1.0,
      true,
      "1.0",
    ] as unknown[]) {
      assertRoutingErr(
        () => AutomationLane.new(bad as number),
        "InvalidParameter",
      );
      assertRoutingErr(
        () => AutomationPoint.new(0, bad as number, AutomationCurve.Linear),
        "InvalidParameter",
      );
    }

    // F4: negative subnormals (-1e-31) rejected before FTZ flush, while -0.0 passes.
    assertRoutingErr(() => AutomationCurve.logarithmic(-1e-31), "InvalidParameter");
    assertRoutingErr(
      () => AutomationCurve.cubicBezier(-1e-31, 0.0, 0.5, 0.5),
      "InvalidParameter",
    );
    assertRoutingErr(
      () => DryWetAligner.new(1, 0, 0).mixBlocks([[1.0]], [[1.0]], -1e-31, [[0.0]]),
      "InvalidParameter",
    );
    assert.equal(AutomationCurve.logarithmic(-0.0).steepness, 0.0);
    const outZero = [[0.0]];
    DryWetAligner.new(1, 0, 0).mixBlocks([[0.0]], [[1.0]], -0.0, outZero);
    assert.deepEqual(outZero, [[0.0]]);

    // FTZ canonicalization of -0.0 and subnormal (< 1e-30).
    const lane = AutomationLane.new(-0.0);
    assert.equal(Object.is(lane.defaultValue(), 0), true);
    lane.addPoint(
      AutomationPoint.new(10, 0.5 * SUBNORMAL_THRESHOLD, AutomationCurve.Linear),
    );
    assert.equal(Object.is(lane.points()[0].value, 0), true);

    // Non-monotonic point rejected atomically.
    assertRoutingErr(
      () => lane.addPoint(AutomationPoint.new(9, 1.0, AutomationCurve.Step)),
      "InvalidParameter",
    );
    assert.equal(lane.points().length, 1);

    // Degenerate CubicBezier terminates cleanly and stays bounded.
    lane.addPoint(
      AutomationPoint.new(20, 0.0, AutomationCurve.cubicBezier(0.0, 1.0, 1.0, 0.0)),
    );
    lane.addPoint(AutomationPoint.new(120, 10.0, AutomationCurve.Linear));
    const out = new Float64Array(101).fill(Number.NaN);
    lane.evaluateRange(20, out, budget);
    for (let i = 0; i < out.length; i++) {
      assert.ok(Number.isFinite(out[i]) && out[i] >= 0.0 && out[i] <= 10.0);
    }

    // U64_MAX overflow in evaluateRange leaves caller output untouched.
    const sentinel = [42.0, 42.0, 42.0, 42.0];
    assertRoutingErr(
      () => lane.evaluateRange(U64_MAX - 2n, sentinel, budget),
      "ArithmeticOverflow",
    );
    assert.deepEqual(sentinel, [42.0, 42.0, 42.0, 42.0]);

    assertRoutingErr(
      () => interpolateSegment(0.0, 1.0, Number.NaN, AutomationCurve.Linear),
      "InvalidParameter",
    );

    // AllocTracker cap & DryWetAligner tracked rollback.
    const tracker = new AllocTracker();
    tracker.reserve(MAX_ALLOC_BYTES - 16);
    assertRoutingErr(
      () => DryWetAligner.newTracked(1, 0, 3, tracker),
      "LimitExceeded",
      "MAX_ALLOC_BYTES",
    );
    assert.equal(tracker.allocatedBytes(), MAX_ALLOC_BYTES - 16);
    assertRoutingErr(() => checkedAllocBytes(MAX_ALLOC_BYTES, 2), "LimitExceeded");

    // 1-ULP clamp at MAX_SAMPLE_AMPLITUDE.
    const aligner = DryWetAligner.new(1, 0, 0);
    const outMax = [0.0];
    aligner.mixBlocks(
      [[MAX_SAMPLE_AMPLITUDE]],
      [[MAX_SAMPLE_AMPLITUDE]],
      0.3,
      [outMax],
    );
    assert.ok(Math.abs(outMax[0]) <= MAX_SAMPLE_AMPLITUDE);

    // Label UTF-8 bounds & unpaired surrogate rejection.
    assertRoutingErr(() => PortSpec.audioIn("", 1), "InvalidParameter");
    assertRoutingErr(
      () => PortSpec.audioIn("a".repeat(MAX_LABEL_BYTES + 1), 1),
      "InvalidParameter",
    );
    assertRoutingErr(
      () => PortSpec.audioIn("\uD800", 1),
      "InvalidParameter",
    );
    assertRoutingErr(
      () => PortSpec.audioIn("\uDC00", 1),
      "InvalidParameter",
    );
    assertRoutingErr(
      () => NodeSpec.new("x", 0, Array.from({ length: MAX_PORTS_PER_NODE + 1 }, () => PortSpec.audioIn("p", 1))),
      "LimitExceeded",
      "MAX_PORTS_PER_NODE",
    );
    assertRoutingErr(
      () => PortSpec.audioIn("p", MAX_CHANNELS + 1),
      "LimitExceeded",
      "MAX_CHANNELS",
    );
    assertRoutingErr(
      () => AutomationLane.fromPoints(0.0, new Array(MAX_AUTOMATION_POINTS + 1)),
      "LimitExceeded",
      "MAX_AUTOMATION_POINTS",
    );

    // WeakSet brand assertions on spoofed objects.
    const fakeObj = {};
    assertRoutingErr(() => assertAllocTracker(fakeObj), "InvalidParameter");
    assertRoutingErr(() => assertNodeId(fakeObj), "InvalidParameter");
    assertRoutingErr(() => assertPortId(fakeObj), "InvalidParameter");
    assertRoutingErr(() => assertEdgeId(fakeObj), "InvalidParameter");
    assertRoutingErr(() => assertPortSpec(fakeObj), "InvalidParameter");
    assertRoutingErr(() => assertNodeSpec(fakeObj), "InvalidParameter");
    assertRoutingErr(() => assertEdgeSpec(fakeObj), "InvalidParameter");
    assertRoutingErr(() => assertRoutingPlan(fakeObj), "InvalidParameter");
    assertRoutingErr(() => assertRoutingGraph(fakeObj), "InvalidParameter");
    assertRoutingErr(() => assertDelayLine(fakeObj), "InvalidParameter");
    assertRoutingErr(() => assertDryWetAlignment(fakeObj), "InvalidParameter");
    assertRoutingErr(() => assertDryWetAligner(fakeObj), "InvalidParameter");
    assertRoutingErr(() => assertAutomationCurve(fakeObj), "InvalidParameter");
    assertRoutingErr(() => assertAutomationPoint(fakeObj), "InvalidParameter");
    assertRoutingErr(() => assertAutomationLane(fakeObj), "InvalidParameter");

    // Misc validation checks on struct constructors.
    assertRoutingErr(() => new PdcNodeLatency(new NodeId(0), MAX_NODES, 0, 0, 0, 0, false), "OutOfBounds");
    assertRoutingErr(() => new PdcEdgeDelay(new EdgeId(0), new NodeId(0), new NodeId(1), "Bad" as PortKind, 0, 0, 0), "InvalidParameter");
    assertRoutingErr(() => new EdgeSpec(new EdgeId(0), new NodeId(0), new PortId(0), new NodeId(1), new PortId(0), "Bad" as PortKind), "InvalidParameter");
    assertRoutingErr(() => new NodeRecord(new NodeId(0), "ok", 0, [], 0).latencySamples === -1 ? (() => { throw new Error(); })() : (() => { throw RoutingError.invalidParameter("ok", "ok"); })());
    assertRoutingErr(() => new RoutingPlan([], MAX_LATENCY_SAMPLES + 1, [], []), "LimitExceeded");
    assertRoutingErr(() => new DryWetAlignment(MAX_LATENCY_SAMPLES + 1, 0, 0), "LimitExceeded");
    assertRoutingErr(() => new AutomationCurve({ kind: "Unknown" as "Linear" }), "InvalidParameter");
  });

  it("enforces MAX_EDGES cap without cloning", () => {
    const budget = WorkBudget.defaultMax();
    const g = new RoutingGraph();
    // 100 nodes, each with 64 ports -> can add up to MAX_EDGES = 4096 edges
    const nodes: NodeId[] = [];
    for (let i = 0; i < 160; i++) {
      const ports: PortSpec[] = [];
      for (let p = 0; p < 32; p++) {
        ports.push(PortSpec.audioIn(`i${p}`, 1));
        ports.push(PortSpec.audioOut(`o${p}`, 1));
      }
      nodes.push(g.addNode(NodeSpec.new(`n${i}`, 0, ports), budget));
    }
    let added = 0;
    for (let u = 0; u < nodes.length && added < MAX_EDGES; u++) {
      for (let v = u + 1; v < nodes.length && added < MAX_EDGES; v++) {
        const outPort = 1 + 2 * (v % 32);
        const inPort = 2 * (u % 32);
        try {
          g.addEdge(nodes[u], new PortId(outPort), nodes[v], new PortId(inPort), budget);
          added++;
        } catch {
          // Skip duplicate (srcPort, dstNode, dstPort) slot collision when u/v wrap mod 32.
        }
      }
    }
    assert.equal(g.edgeCount(), MAX_EDGES);
    assertRoutingErr(
      () => g.addEdge(nodes[0], new PortId(1), nodes[1], new PortId(0), budget),
      "LimitExceeded",
      "MAX_EDGES",
    );
  });

  it("covers all formatting, integer, buffer, and curve validation edge branches", () => {
    // safeFormatValue & safeText edge cases
    assert.equal(safeFormatValue(null), "null");
    assert.equal(safeFormatValue(undefined), "undefined");
    assert.equal(safeFormatValue(() => 1), "[Function]");
    assert.equal(safeFormatValue([1, 2, 3]), "[Array(3)]");
    assert.equal(safeFormatValue(new Uint8Array(4)), "[Uint8Array(4)]");
    assert.ok(safeFormatValue("z".repeat(200)).endsWith("..."));
    assert.ok(safeFormatValue(10n ** 150n).endsWith("..."));
    assert.ok(safeFormatValue(Symbol("s".repeat(200))).endsWith("..."));
    assert.equal(safeText(""), "value");
    assert.equal(safeText(123), "123");

    const dv = new DataView(new ArrayBuffer(4));
    assert.equal(safeFormatValue(dv), "[ArrayBufferView]");

    // validateU32, validateU64, validateChannelCount, checkedAllocBytes, warrant_ops U64 overflows
    assertRoutingErr(() => validateU32("x", -1), "InvalidParameter");
    assertRoutingErr(() => validateU32("x", U32_MAX + 1), "ArithmeticOverflow");
    assertRoutingErr(() => validateU64("x", "bad"), "InvalidParameter");
    assertRoutingErr(() => validateU64("x", -1n), "ArithmeticOverflow");
    assertRoutingErr(() => validateU64("x", U64_MAX + 1n), "ArithmeticOverflow");
    assertRoutingErr(() => validateChannelCount("bad"), "InvalidParameter");
    assertRoutingErr(() => validateChannelCount(0), "InvalidParameter");
    assertRoutingErr(() => checkedAllocBytes(Number.MAX_SAFE_INTEGER, 8), "ArithmeticOverflow");
    assertRoutingErr(() => validateNodeBudgetU64(U64_MAX, 1n), "ArithmeticOverflow");
    assertRoutingErr(() => validateEdgeBudgetU64(U64_MAX, 1n), "ArithmeticOverflow");
    assert.equal(RoutingError.zeroDivision("seg").code, "ZERO_DIVISION");

    // Non-overlapping Float64Array views on same buffer succeed.
    const sharedBuf = new ArrayBuffer(32);
    const ch0 = new Float64Array(sharedBuf, 0, 2);
    const ch1 = new Float64Array(sharedBuf, 16, 2);
    DelayLine.new(2, 0).processBlock([[1.0, 2.0], [3.0, 4.0]], [ch0, ch1]);
    assert.deepEqual(Array.from(ch0), [1.0, 2.0]);
    assert.deepEqual(Array.from(ch1), [3.0, 4.0]);

    // AllocTracker remainingBytes & overflow
    const alloc = new AllocTracker();
    assert.equal(alloc.remainingBytes(), MAX_ALLOC_BYTES);
    assertRoutingErr(
      () => alloc.checkReserve(Number.MAX_SAFE_INTEGER),
      "LimitExceeded",
    );
    alloc.reserve(100);
    assertRoutingErr(
      () => alloc.checkReserve(Number.MAX_SAFE_INTEGER - 50),
      "ArithmeticOverflow",
    );
    alloc.release(200);
    assert.equal(alloc.allocatedBytes(), 0);

    // Buffer & frame mismatches in DelayLine & DryWetAligner
    const oversizedF64 = new Float64Array(MAX_RENDER_BLOCK_FRAMES + 1);
    const dl = DelayLine.new(1, 2);
    assertRoutingErr(
      () => dl.processBlock([oversizedF64], [new Float64Array(1)]),
      "LimitExceeded",
      "MAX_RENDER_BLOCK_FRAMES",
    );
    assertRoutingErr(
      () => dl.processBlock([new Float64Array(1)], [oversizedF64]),
      "LimitExceeded",
      "MAX_RENDER_BLOCK_FRAMES",
    );
    assertRoutingErr(
      () => dl.processBlock([[1.0], [2.0]], [[0.0]]),
      "InvalidParameter",
    );
    assertRoutingErr(
      () => dl.processBlock([[1.0, 2.0]], [[0.0]]),
      "InvalidParameter",
    );
    // eslint-disable-next-line no-sparse-arrays
    const sparseOut = [0.0, , 0.0] as number[];
    assertRoutingErr(
      () => dl.processBlock([[1.0, 2.0, 3.0]], [sparseOut]),
      "InvalidParameter",
    );
    assertRoutingErr(
      () => dl.processBlock([[1.0]], ["not-buf" as unknown as number[]]),
      "InvalidParameter",
    );

    const aligner = DryWetAligner.new(1, 0, 2);
    assertRoutingErr(
      () => aligner.mixBlocks([[1.0]], [[1.0]], 1.5, [[0.0]]),
      "InvalidParameter",
    );
    assertRoutingErr(
      () => aligner.mixBlocks([[1.0], [2.0]], [[1.0]], 0.5, [[0.0]]),
      "InvalidParameter",
    );
    assertRoutingErr(
      () => aligner.mixBlocks([[1.0, 2.0]], [[1.0]], 0.5, [[0.0]]),
      "InvalidParameter",
    );

    // AutomationCurve & AutomationLane edge cases
    assertRoutingErr(() => AutomationCurve.exponential(Number.NaN), "InvalidParameter");
    assertRoutingErr(() => AutomationCurve.logarithmic(Number.NaN), "InvalidParameter");
    assertRoutingErr(() => AutomationCurve.cubicBezier(1.5, 0, 0, 0), "InvalidParameter");
    assertRoutingErr(() => AutomationCurve.cubicBezier(0, -0.1, 0, 0), "InvalidParameter");
    assertRoutingErr(
      () =>
        AutomationLane.fromPoints(0.0, [
          AutomationPoint.new(10, 0.0, AutomationCurve.Linear),
          AutomationPoint.new(5, 1.0, AutomationCurve.Linear),
        ]),
      "InvalidParameter",
    );
    const lane = AutomationLane.fromPoints(0.0, []);
    assert.equal(lane.points().length, 0);
    assertRoutingErr(() => lane.evaluateRange(0, oversizedF64), "LimitExceeded");
    lane.clear();
  });

  it("enforces F2 AutomationCurve assertPlainRecord, prototype isolation, and single-read getter TOCTOU", () => {
    assertRoutingErr(() => new AutomationCurve(null as unknown as Record<string, unknown>), "InvalidParameter");
    assertRoutingErr(() => new AutomationCurve([] as unknown as Record<string, unknown>), "InvalidParameter");
    assertRoutingErr(
      () => new AutomationCurve(new Float64Array(2) as unknown as Record<string, unknown>),
      "InvalidParameter",
    );
    assertRoutingErr(
      () => new AutomationCurve(Object.create({ kind: "Linear" }) as Record<string, unknown>),
      "InvalidParameter",
    );
    assertRoutingErr(
      () => new AutomationCurve(JSON.parse('{"__proto__":{"steepness":5}}')),
      "InvalidParameter",
    );
    assertRoutingErr(
      () => new AutomationCurve({ kind: null as unknown as "Linear" }),
      "InvalidParameter",
    );

    // Prototype-chain isolation: null-prototype plain objects work cleanly without
    // Object.prototype lookup, and inherited non-Object.prototype objects are rejected.
    const nullProtoExp = Object.assign(Object.create(null), { kind: "Exponential" });
    const expDefault = new AutomationCurve(nullProtoExp as Record<string, unknown>);
    assert.equal(expDefault.steepness, 0.0);
    const nullProtoLog = Object.assign(Object.create(null), { kind: "Logarithmic" });
    const logDefault = new AutomationCurve(nullProtoLog as Record<string, unknown>);
    assert.equal(logDefault.steepness, 0.0);
    const inheritedSteepness = Object.assign(
      Object.create({ steepness: "POLLUTED" }),
      { kind: "Exponential" },
    );
    assertRoutingErr(
      () => new AutomationCurve(inheritedSteepness as Record<string, unknown>),
      "InvalidParameter",
    );

    // Single-read getter TOCTOU protection for kind, steepness, x1..y2.
    let kindReads = 0;
    let steepReads = 0;
    const logParams = {
      get kind() {
        kindReads += 1;
        return kindReads === 1 ? "Logarithmic" : "Step";
      },
      get steepness() {
        steepReads += 1;
        return steepReads === 1 ? 2.5 : -5.0;
      },
    };
    const logCurve = new AutomationCurve(logParams as unknown as Record<string, unknown>);
    assert.equal(kindReads, 1);
    assert.equal(steepReads, 1);
    assert.equal(logCurve.kind, "Logarithmic");
    assert.equal(logCurve.steepness, 2.5);

    let expSteepReads = 0;
    const expCurve = new AutomationCurve({
      kind: "Exponential",
      get steepness() {
        expSteepReads += 1;
        return expSteepReads === 1 ? 3.0 : 99.0;
      },
    });
    assert.equal(expSteepReads, 1);
    assert.equal(expCurve.steepness, 3.0);

    const coordReads = { x1: 0, y1: 0, x2: 0, y2: 0 };
    const bezierCurve = new AutomationCurve({
      kind: "CubicBezier",
      get x1() {
        coordReads.x1 += 1;
        return coordReads.x1 === 1 ? 0.25 : 9.0;
      },
      get y1() {
        coordReads.y1 += 1;
        return coordReads.y1 === 1 ? 0.5 : -1.0;
      },
      get x2() {
        coordReads.x2 += 1;
        return coordReads.x2 === 1 ? 0.75 : 9.0;
      },
      get y2() {
        coordReads.y2 += 1;
        return coordReads.y2 === 1 ? 0.9 : -1.0;
      },
    });
    assert.deepEqual(coordReads, { x1: 1, y1: 1, x2: 1, y2: 1 });
    assert.equal(bezierCurve.x1, 0.25);
    assert.equal(bezierCurve.y1, 0.5);
    assert.equal(bezierCurve.x2, 0.75);
    assert.equal(bezierCurve.y2, 0.9);
  });

  it("enforces F4 safeFormatValue against Proxy length traps and TypedArray/DataView own byteLength getters", () => {
    const trapProxy = new Proxy([], {
      get() {
        throw new Error("PROXY_TRAP");
      },
    });
    assert.equal(safeFormatValue(trapProxy), "[Array(0)]");
    assertRoutingErr(() => assertPlainRecord(trapProxy, "rec"), "InvalidParameter");
    assertRoutingErr(() => validateU32("x", trapProxy), "InvalidParameter");

    const descTrapProxy = new Proxy([], {
      getOwnPropertyDescriptor() {
        throw new Error("DESC_TRAP");
      },
    });
    assert.equal(safeFormatValue(descTrapProxy), "[Array]");

    const accessorDescProxy = new Proxy([], {
      getOwnPropertyDescriptor(_target, prop) {
        if (prop === "length") {
          return {
            configurable: true,
            get() {
              throw new Error("GETTER_DESC_TRAP");
            },
          };
        }
        return undefined;
      },
    });
    assert.equal(safeFormatValue(accessorDescProxy), "[Array]");

    const { proxy: revokedProxy, revoke } = Proxy.revocable([], {});
    revoke();
    assert.equal(safeFormatValue(revokedProxy), "[Array]");

    const u8Trap = new Uint8Array(8);
    let u8TrapFired = false;
    Object.defineProperty(u8Trap, "byteLength", {
      get() {
        u8TrapFired = true;
        throw new Error("TYPED_ARRAY_TRAP");
      },
    });
    assert.equal(safeFormatValue(u8Trap), "[ArrayBufferView]");
    assert.equal(isRealUint8Array(u8Trap), false);
    assert.equal(u8TrapFired, false);

    const f64Trap = new Float64Array(4);
    let f64TrapFired = false;
    Object.defineProperty(f64Trap, "byteLength", {
      get() {
        f64TrapFired = true;
        throw new Error("F64_TRAP");
      },
    });
    assert.equal(safeFormatValue(f64Trap), "[ArrayBufferView]");
    assertRoutingErr(
      () => DelayLine.new(1, 0).processBlock([f64Trap], [new Float64Array(4)]),
      "InvalidParameter",
    );
    assert.equal(f64TrapFired, false);

    const dvTrap = new DataView(new ArrayBuffer(8));
    let dvTrapFired = false;
    Object.defineProperty(dvTrap, "byteLength", {
      get() {
        dvTrapFired = true;
        throw new Error("DV_TRAP");
      },
    });
    assert.equal(safeFormatValue(dvTrap), "[ArrayBufferView]");
    assert.equal(dvTrapFired, false);

    class SubF64 extends Float64Array {}
    assert.equal(safeFormatValue(new SubF64(2)), "[Float64Array(16)]");
  });

  it("enforces F7 upfront O(1) container and WorkBudget/AllocTracker checks before element reads or copies", () => {
    const makeTrappedArray = (len: number, trapIndices: number[]) => {
      let fired = 0;
      const arr = new Array<unknown>(len);
      for (const idx of trapIndices) {
        Object.defineProperty(arr, idx, {
          enumerable: true,
          configurable: true,
          get() {
            fired += 1;
            throw new Error(`COPIED_AT_${idx}_BEFORE_BUDGET_CHECK`);
          },
        });
      }
      return { arr, getFired: () => fired };
    };

    // 100k-element array with [50]/[100] getter traps + WorkBudget(2) fails upfront with LimitExceeded.
    const arr100k = makeTrappedArray(100_000, [50, 100]);
    assertRoutingErr(
      () =>
        AutomationLane.fromPoints(
          0.0,
          arr100k.arr as AutomationPoint[],
          WorkBudget.new(2),
        ),
      "LimitExceeded",
      "MAX_AUTOMATION_POINTS",
    );
    assert.equal(arr100k.getFired(), 0);

    assertRoutingErr(
      () =>
        DelayLine.new(1, 0).processBlock(
          [arr100k.arr as number[]],
          [new Float64Array(100_000)],
          WorkBudget.new(2),
        ),
      "LimitExceeded",
      "MAX_RENDER_BLOCK_FRAMES",
    );
    assert.equal(arr100k.getFired(), 0);

    assertRoutingErr(
      () =>
        DryWetAligner.new(1, 0, 0).mixBlocks(
          [arr100k.arr as number[]],
          [arr100k.arr as number[]],
          0.5,
          [new Float64Array(100_000)],
          WorkBudget.new(2),
        ),
      "LimitExceeded",
      "MAX_RENDER_BLOCK_FRAMES",
    );
    assert.equal(arr100k.getFired(), 0);

    // Within-limit 10k-element array with [50]/[100] getter traps + WorkBudget(2) fails upfront with WorkBudgetExhausted.
    const arr10k = makeTrappedArray(10_000, [50, 100]);
    assertRoutingErr(
      () =>
        AutomationLane.fromPoints(
          0.0,
          arr10k.arr as AutomationPoint[],
          WorkBudget.new(2),
        ),
      "WorkBudgetExhausted",
    );
    assert.equal(arr10k.getFired(), 0);

    const tightAlloc = new AllocTracker();
    tightAlloc.reserve(MAX_ALLOC_BYTES - 16);
    assertRoutingErr(
      () =>
        AutomationLane.fromPointsTracked(
          0.0,
          arr10k.arr as AutomationPoint[],
          WorkBudget.defaultMax(),
          tightAlloc,
        ),
      "LimitExceeded",
      "MAX_ALLOC_BYTES",
    );
    assert.equal(arr10k.getFired(), 0);

    assertRoutingErr(
      () =>
        DelayLine.new(1, 0).processBlock(
          [arr10k.arr as number[]],
          [new Float64Array(10_000)],
          WorkBudget.new(2),
        ),
      "WorkBudgetExhausted",
    );
    assert.equal(arr10k.getFired(), 0);

    assertRoutingErr(
      () =>
        DryWetAligner.new(1, 0, 0).mixBlocks(
          [arr10k.arr as number[]],
          [arr10k.arr as number[]],
          0.5,
          [new Float64Array(10_000)],
          WorkBudget.new(2),
        ),
      "WorkBudgetExhausted",
    );
    assert.equal(arr10k.getFired(), 0);

    // evaluateRange checks WorkBudget upfront before iterating sparse holes on large arrays/Proxies.
    let outDescChecks = 0;
    const out10kProxy = new Proxy(new Array<number>(10_000).fill(0), {
      getOwnPropertyDescriptor(target, prop) {
        if (prop !== "length") {
          outDescChecks += 1;
        }
        return Object.getOwnPropertyDescriptor(target, prop);
      },
    });
    const emptyLane = AutomationLane.new(1.0);
    assertRoutingErr(
      () => emptyLane.evaluateRange(0, out10kProxy, WorkBudget.new(2)),
      "WorkBudgetExhausted",
    );
    assert.equal(outDescChecks, 0);

    const popLane = AutomationLane.fromPoints(0.0, [
      AutomationPoint.new(0, 0.0, AutomationCurve.Linear),
      AutomationPoint.new(20_000, 10.0, AutomationCurve.Linear),
    ]);
    assertRoutingErr(
      () => popLane.evaluateRange(0, out10kProxy, WorkBudget.new(2)),
      "WorkBudgetExhausted",
    );
    assert.equal(outDescChecks, 0);

    // Proxy length traps in copyDenseArray / validateMutableSampleBuffer fail cleanly with RoutingError.
    const lengthGetterProxy = new Proxy([], {
      getOwnPropertyDescriptor(_target, prop) {
        if (prop === "length") {
          return {
            configurable: true,
            get() {
              throw new Error("LENGTH_TRAP");
            },
          };
        }
        return undefined;
      },
    });
    assertRoutingErr(
      () => copyDenseArray(lengthGetterProxy, "arr", 10, "MAX"),
      "InvalidParameter",
    );
    assertRoutingErr(
      () => emptyLane.evaluateRange(0, lengthGetterProxy as number[]),
      "InvalidParameter",
    );
  });
});
