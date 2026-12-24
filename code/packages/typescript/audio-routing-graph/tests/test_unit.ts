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
  MAX_ALLOC_BYTES,
  MAX_AUTOMATION_POINTS,
  MAX_BEZIER_ITERATIONS,
  MAX_CHANNELS,
  MAX_EDGES,
  MAX_LATENCY_SAMPLES,
  MAX_NODES,
  MAX_PORTS_PER_NODE,
  MAX_RENDER_BLOCK_FRAMES,
  MAX_WORK_BUDGET,
  NodeId,
  NodeSpec,
  PortDirection,
  PortId,
  PortKind,
  PortSpec,
  RoutingError,
  RoutingGraph,
  SUBNORMAL_THRESHOLD,
  WorkBudget,
  advancePdcLatencyU64,
  canonicalizeF64,
  checkedAllocBytes,
  computeBranchDelayU64,
  computeDelayBufferFrames,
  computeDryWetAlignment,
  flushFtzF64,
  interpolateSegment,
  resolveWorkBudget,
  validateAutomationSegmentU64,
  validateChannelCount,
  validateEdgeBudgetU64,
  validateNodeBudgetU64,
  validateTopoStepU64,
  validateWorkBudgetU64,
} from "../src/index.js";

describe("AUD08 Unit Tests", () => {
  it("compiles diamond DAG with deterministic Kahn tie-breaking and exact PDC alignment", () => {
    const g = new RoutingGraph();
    const budget = WorkBudget.defaultMax();

    const src = g.addNode(
      NodeSpec.new("src", 0, [PortSpec.audioOut("out", 2)]),
      budget,
    );
    const slow = g.addNode(
      NodeSpec.new("slow", 512, [
        PortSpec.audioIn("in", 2),
        PortSpec.audioOut("out", 2),
      ]),
      budget,
    );
    const fast = g.addNode(
      NodeSpec.new("fast", 64, [
        PortSpec.audioIn("in", 2),
        PortSpec.audioOut("out", 2),
      ]),
      budget,
    );
    const master = g.addNode(
      NodeSpec.new("master", 128, [
        PortSpec.audioIn("in_a", 2),
        PortSpec.audioIn("in_b", 2),
      ]),
      budget,
    );

    const eSrcSlow = g.addEdge(src, new PortId(0), slow, new PortId(0), budget);
    const eSrcFast = g.addEdge(src, new PortId(0), fast, new PortId(0), budget);
    const eSlowMaster = g.addEdge(
      slow,
      new PortId(1),
      master,
      new PortId(0),
      budget,
    );
    const eFastMaster = g.addEdge(
      fast,
      new PortId(1),
      master,
      new PortId(1),
      budget,
    );

    assert.equal(g.isDirty(), true);
    assert.equal(g.cachedPlan(), undefined);
    assert.equal(g.nodeCount(), 4);
    assert.equal(g.edgeCount(), 4);
    assert.ok(g.allocatedBytes() > 0);
    assert.equal(g.edges().length, 4);
    assert.equal(g.node(src)?.label, "src");
    assert.equal(g.node(new NodeId(999)), undefined);
    assert.equal(g.edge(new EdgeId(999)), undefined);

    const plan = g.compile(budget);
    assert.equal(g.isDirty(), false);
    assert.equal(g.cachedPlan(), plan);
    assert.deepEqual(
      plan.topoOrder.map((n) => n.value),
      [src.value, slow.value, fast.value, master.value],
    );
    assert.equal(plan.totalLatencySamples, 640);

    const masterLat = plan.nodeLatency(master);
    assert.ok(masterLat !== undefined);
    assert.equal(masterLat.arrivalLatencySamples, 512);
    assert.equal(masterLat.outputLatencySamples, 640);
    assert.equal(masterLat.isSink, true);
    assert.equal(masterLat.sinkDelaySamples, 0);
    assert.equal(plan.nodeLatency(new NodeId(999)), undefined);
    assert.equal(plan.edgeDelay(new EdgeId(999)), undefined);

    assert.equal(plan.edgeDelay(eSrcSlow)?.branchDelaySamples, 0);
    assert.equal(plan.edgeDelay(eSrcFast)?.branchDelaySamples, 0);
    assert.equal(plan.edgeDelay(eSlowMaster)?.branchDelaySamples, 0);
    assert.equal(plan.edgeDelay(eFastMaster)?.branchDelaySamples, 448);

    // Clean compile returns cached plan in O(1), charging 1 unit.
    const cleanBudget = WorkBudget.new(10);
    const plan2 = g.compile(cleanBudget);
    assert.equal(plan2, plan);
    assert.equal(cleanBudget.spent(), 1);
  });

  it("handles empty graph, sidechain/MIDI ports, latency mutations, and atomic removals", () => {
    const g = new RoutingGraph();
    const emptyPlan = g.compile();
    assert.equal(emptyPlan.topoOrder.length, 0);
    assert.equal(emptyPlan.totalLatencySamples, 0);
    assert.equal(emptyPlan.nodeLatencies.length, 0);
    assert.equal(emptyPlan.edgeDelays.length, 0);

    const n0 = g.addNode(
      NodeSpec.new("n0", 10, [
        PortSpec.sidechainOut("sc", 1),
        PortSpec.midiOut("m_out"),
      ]),
    );
    const n1 = g.addNode(
      NodeSpec.new("n1", 20, [
        PortSpec.sidechainIn("sc", 1),
        PortSpec.midiIn("m_in"),
      ]),
    );
    const n2 = g.addNode(
      NodeSpec.new("n2", 5, [
        PortSpec.new("a_out", PortKind.Audio, PortDirection.Output, 1),
      ]),
    );

    const e0 = g.addEdge(n0, new PortId(0), n1, new PortId(0));
    const e1 = g.addEdge(n0, new PortId(1), n1, new PortId(1));
    const e2 = g.addEdge(n2, new PortId(0), n1, new PortId(0));
    assert.equal(g.edge(e0)?.kind, PortKind.Sidechain);
    assert.equal(g.edge(e1)?.kind, PortKind.Midi);
    assert.equal(g.edge(e2)?.kind, PortKind.Sidechain);
    assert.ok(n0.equals(new NodeId(0)));
    assert.ok(e0.equals(new EdgeId(0)));
    assert.ok(new PortId(1).equals(new PortId(1)));

    g.setNodeLatency(n0, 100);
    assert.equal(g.isDirty(), true);
    assert.equal(g.node(n0)?.latencySamples, 100);
    const plan2 = g.compile();
    assert.equal(plan2.totalLatencySamples, 120);

    // Remove first edge (exercises swap-remove adjacency repair).
    g.removeEdge(e0);
    assert.equal(g.edgeCount(), 2);
    assert.equal(g.compile().totalLatencySamples, 120);

    // Remove node n0 (removes remaining incident edge e1).
    g.removeNode(n0);
    assert.equal(g.nodeCount(), 2);
    assert.equal(g.edgeCount(), 1);
    assert.equal(g.compile().totalLatencySamples, 25);
  });

  it("supports DelayLine and DryWetAligner with FTZ and Float64Array buffers", () => {
    const budget = WorkBudget.defaultMax();
    assert.equal(computeDelayBufferFrames(128, 256), 384);
    const align = computeDryWetAlignment(0, 3);
    assert.equal(align.dryDelaySamples, 3);
    assert.equal(align.wetDelaySamples, 0);
    assert.equal(align.alignedLatencySamples, 3);
    assert.ok(align instanceof DryWetAlignment);

    const alloc = new AllocTracker();
    const aligner = DryWetAligner.newTracked(2, 0, 3, alloc);
    assert.equal(aligner.alignment().dryDelaySamples, 3);
    assert.equal(alloc.allocatedBytes(), 2 * 3 * 8);

    const dryL = new Float64Array([1.0, 2.0, 3.0, 4.0, 5.0]);
    const dryR = new Float64Array([-1.0, -2.0, -3.0, -4.0, -5.0]);
    const wetL = [0.5, 0.5, 0.5, 0.5, 0.5];
    const wetR = [-0.5, -0.5, -0.5, -0.5, -0.5];
    const outL = new Float64Array(5);
    const outR = [0.0, 0.0, 0.0, 0.0, 0.0];

    aligner.mixBlocks([dryL, dryR], [wetL, wetR], 0.5, [outL, outR], budget);
    assert.deepEqual(Array.from(outL), [0.25, 0.25, 0.25, 0.75, 1.25]);
    assert.deepEqual(outR, [-0.25, -0.25, -0.25, -0.75, -1.25]);

    aligner.reset();
    aligner.mixBlocks([[], []], [[], []], 0.5, [[], []], budget);

    // Zero-delay pass-through DelayLine with FTZ canonicalization.
    const passthrough = DelayLine.new(1, 0);
    assert.equal(passthrough.channels(), 1);
    assert.equal(passthrough.delaySamples(), 0);
    assert.equal(passthrough.allocatedBytes(), 0);
    const outPt = [0.0, 0.0, 0.0];
    passthrough.processBlock(
      [[-0.0, 0.5 * SUBNORMAL_THRESHOLD, 1.25]],
      [outPt],
      budget,
    );
    assert.equal(Object.is(outPt[0], 0), true);
    assert.equal(Object.is(outPt[1], 0), true);
    assert.equal(outPt[2], 1.25);

    // Empty block and tracked release.
    const dl = DelayLine.newTracked(1, 4, alloc);
    assert.equal(dl.allocatedBytes(), 32);
    dl.processBlock([[]], [[]], budget);
    dl.reset();
    dl.releaseTracked(alloc);
    assert.equal(dl.allocatedBytes(), 0);
    assert.equal(alloc.allocatedBytes(), 48);
  });

  it("evaluates AutomationLane across Step, Linear, Exponential, Logarithmic, and CubicBezier curves", () => {
    const budget = WorkBudget.defaultMax();
    const alloc = new AllocTracker();

    const emptyLane = AutomationLane.new(0.25);
    assert.equal(emptyLane.defaultValue(), 0.25);
    assert.equal(emptyLane.evaluateAt(100, budget), 0.25);
    const emptyOut = new Float64Array(4);
    emptyLane.evaluateRange(0, emptyOut, budget);
    assert.deepEqual(Array.from(emptyOut), [0.25, 0.25, 0.25, 0.25]);

    const lane = AutomationLane.fromPointsTracked(
      0.0,
      [
        AutomationPoint.new(10, 0.0, AutomationCurve.Step),
        AutomationPoint.new(20, 10.0, AutomationCurve.Linear),
        AutomationPoint.new(30, 20.0, AutomationCurve.exponential(3.0)),
        AutomationPoint.new(40, 30.0, AutomationCurve.logarithmic(9.0)),
        AutomationPoint.new(
          50,
          0.0,
          AutomationCurve.cubicBezier(0.42, 0.0, 0.58, 1.0),
        ),
        AutomationPoint.new(150, 1.0, AutomationCurve.Linear),
      ],
      budget,
      alloc,
    );
    assert.ok(lane.allocatedBytes() > 0);
    assert.equal(alloc.allocatedBytes(), lane.allocatedBytes());
    assert.equal(lane.evaluateAt(0, budget), 0.0);
    assert.equal(lane.evaluateAt(15, budget), 0.0);
    assert.equal(lane.evaluateAt(25, budget), 15.0);
    assert.ok(Math.abs(lane.evaluateAt(100, budget) - 0.5) < 1e-9);
    assert.equal(lane.evaluateAt(500, budget), 1.0);

    const out = new Float64Array(160);
    lane.evaluateRange(0, out, budget);
    for (let s = 0; s < 160; s++) {
      assert.equal(out[s], lane.evaluateAt(s, budget));
    }

    // Empty evaluateRange is a valid no-op charging 1 unit.
    lane.evaluateRange(0, [], budget);

    // Near-zero steepness and clamped steepness branches.
    assert.equal(
      interpolateSegment(0.0, 10.0, 0.5, AutomationCurve.Exponential(1e-9)),
      5.0,
    );
    assert.equal(
      interpolateSegment(0.0, 10.0, 0.5, AutomationCurve.Logarithmic(1e-9)),
      5.0,
    );
    assert.equal(
      interpolateSegment(2.0, 8.0, 0.0, AutomationCurve.Step),
      2.0,
    );
    assert.equal(
      interpolateSegment(2.0, 8.0, 1.0, AutomationCurve.Step),
      2.0,
    );
    assert.equal(
      interpolateSegment(2.0, 8.0, 1.0, AutomationCurve.Linear),
      8.0,
    );

    // addPointTracked & clear & releaseTracked.
    lane.addPointTracked(
      AutomationPoint.new(200, 2.0, AutomationCurve.Linear),
      alloc,
    );
    assert.equal(lane.points().length, 7);
    lane.releaseTracked(alloc);
    assert.equal(lane.points().length, 0);
    assert.equal(alloc.allocatedBytes(), 0);
  });

  it("verifies all 7 Warrant v1 U64 operations and numeric hygiene constants", () => {
    assert.equal(MAX_NODES, 512);
    assert.equal(MAX_EDGES, 4096);
    assert.equal(MAX_PORTS_PER_NODE, 64);
    assert.equal(MAX_CHANNELS, 16);
    assert.equal(MAX_LATENCY_SAMPLES, 1_048_576);
    assert.equal(MAX_AUTOMATION_POINTS, 65_536);
    assert.equal(MAX_RENDER_BLOCK_FRAMES, 65_536);
    assert.equal(MAX_BEZIER_ITERATIONS, 64);
    assert.equal(MAX_WORK_BUDGET, 268_435_456);
    assert.equal(MAX_ALLOC_BYTES, 134_217_728);
    assert.equal(SUBNORMAL_THRESHOLD, 1.0e-30);

    assert.equal(validateNodeBudgetU64(511n, 1n).nodes, 512n);
    assert.equal(validateEdgeBudgetU64(4095n, 1n).edges, 4096n);
    assert.deepEqual(validateTopoStepU64(3n, 4n, 10n), {
      nextIndegree: 2n,
      nextRank: 5n,
    });
    assert.equal(advancePdcLatencyU64(512n, 256n).samples, 768n);
    assert.deepEqual(computeBranchDelayU64(1024n, 256n, 128n), {
      edgeArrival: 384n,
      branchDelay: 640n,
    });
    assert.deepEqual(validateAutomationSegmentU64(1000n, 2000n, 1250n, 16n), {
      segmentLen: 1000n,
      offset: 250n,
    });
    assert.equal(validateWorkBudgetU64(1000n, 250n).remaining, 750n);

    assert.equal(Object.is(flushFtzF64(-0.0), 0), true);
    assert.equal(Object.is(canonicalizeF64("x", 1e-35, 1.0), 0), true);
    assert.equal(validateChannelCount(8), 8);
    assert.equal(checkedAllocBytes(10, 8, "test"), 80);
    assert.equal(resolveWorkBudget(undefined).limit(), MAX_WORK_BUDGET);

    const err = RoutingError.invalidParameter("f", "r");
    assert.equal(err.kind, "InvalidParameter");
    assert.equal(err.code, "INVALID_PARAMETER");
  });
});
