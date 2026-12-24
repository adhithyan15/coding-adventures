import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { checkProperty } from "@coding-adventures/test-bootstrap";
import {
  AutomationCurve,
  AutomationLane,
  AutomationPoint,
  DelayLine,
  DryWetAligner,
  MAX_AUTOMATION_POINTS,
  MAX_EDGES,
  MAX_LATENCY_SAMPLES,
  MAX_NODES,
  MAX_WORK_BUDGET,
  NodeId,
  NodeSpec,
  PortId,
  PortSpec,
  RoutingGraph,
  U64_MAX,
  WorkBudget,
  advancePdcLatencyU64,
  computeBranchDelayU64,
  validateAutomationSegmentU64,
  validateEdgeBudgetU64,
  validateNodeBudgetU64,
  validateTopoStepU64,
  validateWorkBudgetU64,
} from "../src/index.js";

describe("AUD08 Property-Based Tests (SplitMix64)", () => {
  it("PBT: all 7 Warrant v1 U64 operations match exact formal models", () => {
    const verdict = checkProperty(
      0x4155_4430_385f_5741n,
      { numTests: 400 },
      (rng) => {
        const mode = rng.bounded(6);
        let a = rng.nextU64();
        let b = rng.nextU64();
        let c = rng.nextU64();
        if (mode === 0) {
          a = BigInt(rng.bounded(MAX_NODES + 32));
          b = BigInt(rng.bounded(32));
          c = BigInt(rng.bounded(MAX_NODES + 8));
        } else if (mode === 1) {
          a = BigInt(rng.bounded(MAX_EDGES + 32));
          b = BigInt(rng.bounded(32));
          c = BigInt(rng.bounded(MAX_NODES + 8));
        } else if (mode === 2) {
          a = BigInt(rng.bounded(MAX_LATENCY_SAMPLES + 512));
          b = BigInt(rng.bounded(MAX_LATENCY_SAMPLES + 512));
          c = BigInt(rng.bounded(MAX_LATENCY_SAMPLES + 512));
        } else if (mode === 3) {
          a = BigInt(rng.bounded(2000));
          b = BigInt(rng.bounded(2000));
          c = BigInt(rng.bounded(MAX_AUTOMATION_POINTS + 16));
        } else if (mode === 4) {
          a = BigInt(rng.bounded(MAX_WORK_BUDGET + 64));
          b = BigInt(rng.bounded(MAX_WORK_BUDGET + 64));
        }
        return { a, b, c, ev: rng.nextU64() };
      },
      ({ a, b, c, ev }) => {
        // 1. validateNodeBudgetU64
        const nodeSum = a + b;
        try {
          const res = validateNodeBudgetU64(a, b);
          if (nodeSum > U64_MAX || nodeSum > BigInt(MAX_NODES)) return false;
          if (res.nodes !== nodeSum) return false;
        } catch {
          if (nodeSum <= U64_MAX && nodeSum <= BigInt(MAX_NODES)) return false;
        }

        // 2. validateEdgeBudgetU64
        try {
          const res = validateEdgeBudgetU64(a, b);
          if (nodeSum > U64_MAX || nodeSum > BigInt(MAX_EDGES)) return false;
          if (res.edges !== nodeSum) return false;
        } catch {
          if (nodeSum <= U64_MAX && nodeSum <= BigInt(MAX_EDGES)) return false;
        }

        // 3. validateTopoStepU64
        const nc = c % BigInt(MAX_NODES + 8);
        const topoOk = nc >= 1n && nc <= BigInt(MAX_NODES) && a >= 1n && b < nc;
        try {
          const res = validateTopoStepU64(a, b, nc);
          if (!topoOk || res.nextIndegree !== a - 1n || res.nextRank !== b + 1n) {
            return false;
          }
        } catch {
          if (topoOk) return false;
        }

        // 4. advancePdcLatencyU64
        const latSum = a + b;
        const pdcOk =
          a <= BigInt(MAX_LATENCY_SAMPLES) &&
          b <= BigInt(MAX_LATENCY_SAMPLES) &&
          latSum <= BigInt(MAX_LATENCY_SAMPLES);
        try {
          const res = advancePdcLatencyU64(a, b);
          if (!pdcOk || res.samples !== latSum) return false;
        } catch {
          if (pdcOk) return false;
        }

        // 5. computeBranchDelayU64
        const branchOk =
          c <= BigInt(MAX_LATENCY_SAMPLES) && pdcOk && latSum <= c;
        try {
          const res = computeBranchDelayU64(c, a, b);
          if (!branchOk || res.edgeArrival !== latSum || res.branchDelay !== c - latSum) {
            return false;
          }
        } catch {
          if (branchOk) return false;
        }

        // 6. validateAutomationSegmentU64
        const pts = c % BigInt(MAX_AUTOMATION_POINTS + 8);
        const autoOk =
          pts >= 1n &&
          pts <= BigInt(MAX_AUTOMATION_POINTS) &&
          a < b &&
          ev >= a &&
          ev <= b;
        try {
          const res = validateAutomationSegmentU64(a, b, ev, pts);
          if (!autoOk || res.segmentLen !== b - a || res.offset !== ev - a) {
            return false;
          }
        } catch {
          if (autoOk) return false;
        }

        // 7. validateWorkBudgetU64
        const wbOk = a <= BigInt(MAX_WORK_BUDGET) && b <= a;
        try {
          const res = validateWorkBudgetU64(a, b);
          if (!wbOk || res.remaining !== a - b) return false;
        } catch {
          if (wbOk) return false;
        }

        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: random DAGs match reference Kahn tie-breaking and longest-path PDC oracle", () => {
    const verdict = checkProperty(
      0x4155_4430_385f_5042n,
      { numTests: 48 },
      (rng) => {
        const n = rng.bounded(24) + 2;
        const ownLat: number[] = [];
        for (let i = 0; i < n; i++) {
          ownLat.push(rng.bounded(4096));
        }
        const rawEdges: [number, number][] = [];
        for (let u = 0; u < n; u++) {
          for (let v = u + 1; v < n; v++) {
            if (rng.bounded(4) === 0) {
              rawEdges.push([u, v]);
            }
          }
        }
        return { n, ownLat, rawEdges };
      },
      ({ n, ownLat, rawEdges }) => {
        const budget = WorkBudget.defaultMax();
        const g = new RoutingGraph();
        const ids: NodeId[] = [];
        for (let i = 0; i < n; i++) {
          const ports: PortSpec[] = [];
          for (let p = 0; p < n; p++) ports.push(PortSpec.audioIn(`i${p}`, 2));
          for (let p = 0; p < n; p++) ports.push(PortSpec.audioOut(`o${p}`, 2));
          ids.push(g.addNode(NodeSpec.new(`n${i}`, ownLat[i], ports), budget));
        }

        const adj: number[][] = Array.from({ length: n }, () => []);
        const indeg = new Array<number>(n).fill(0);
        for (const [u, v] of rawEdges) {
          g.addEdge(ids[u], new PortId(n + v), ids[v], new PortId(u), budget);
          adj[u].push(v);
          indeg[v] += 1;
        }

        const plan = g.compile(budget);

        // Reference Kahn topological sort with sorted tie-breaking.
        const ready: number[] = [];
        for (let i = 0; i < n; i++) {
          if (indeg[i] === 0) ready.push(i);
        }
        ready.sort((a, b) => ids[a].value - ids[b].value);

        const refTopo: number[] = [];
        const refRank = new Array<number>(n).fill(0);
        const refArrival = new Array<number>(n).fill(0);
        while (ready.length > 0) {
          const u = ready.shift()!;
          refRank[u] = refTopo.length;
          refTopo.push(ids[u].value);
          const outLat = refArrival[u] + ownLat[u];
          for (const v of adj[u]) {
            if (outLat > refArrival[v]) refArrival[v] = outLat;
            indeg[v] -= 1;
            if (indeg[v] === 0) {
              ready.push(v);
              ready.sort((a, b) => ids[a].value - ids[b].value);
            }
          }
        }

        if (plan.topoOrder.length !== refTopo.length) return false;
        for (let i = 0; i < refTopo.length; i++) {
          if (plan.topoOrder[i].value !== refTopo[i]) return false;
        }

        let refTotal = 0;
        for (let u = 0; u < n; u++) {
          const nl = plan.nodeLatency(ids[u]);
          if (nl === undefined) return false;
          if (nl.topoRank !== refRank[u]) return false;
          if (nl.arrivalLatencySamples !== refArrival[u]) return false;
          if (nl.outputLatencySamples !== refArrival[u] + ownLat[u]) return false;
          refTotal = Math.max(refTotal, nl.outputLatencySamples);
        }
        if (plan.totalLatencySamples !== refTotal) return false;

        for (const ed of plan.edgeDelays) {
          const su = ed.srcNode.value;
          const du = ed.dstNode.value;
          if (refRank[su] >= refRank[du]) return false;
          const expectedEdgeArr = refArrival[su] + ownLat[su];
          if (ed.edgeArrivalSamples !== expectedEdgeArr) return false;
          if (ed.targetArrivalSamples !== refArrival[du]) return false;
          if (ed.branchDelaySamples !== refArrival[du] - expectedEdgeArr) return false;
        }

        // Incremental removeEdge equivalence.
        const edges = g.edges();
        if (edges.length > 0) {
          g.removeEdge(edges[0].id, budget);
          const planAfter = g.compile(budget);
          const fresh = new RoutingGraph();
          for (let i = 0; i < n; i++) {
            const ports: PortSpec[] = [];
            for (let p = 0; p < n; p++) ports.push(PortSpec.audioIn(`i${p}`, 2));
            for (let p = 0; p < n; p++) ports.push(PortSpec.audioOut(`o${p}`, 2));
            fresh.addNode(NodeSpec.new(`n${i}`, ownLat[i], ports), budget);
          }
          for (let e = 1; e < rawEdges.length; e++) {
            const [u, v] = rawEdges[e];
            fresh.addEdge(
              new NodeId(u),
              new PortId(n + v),
              new NodeId(v),
              new PortId(u),
              budget,
            );
          }
          const freshPlan = fresh.compile(budget);
          if (planAfter.totalLatencySamples !== freshPlan.totalLatencySamples) {
            return false;
          }
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: DelayLine impulse shift and DryWetAligner phase alignment invariants", () => {
    const verdict = checkProperty(
      0x4445_4c41_595f_5042n,
      { numTests: 64 },
      (rng) => ({
        ch: 1 + rng.bounded(4),
        dryLat: rng.bounded(32),
        wetLat: rng.bounded(32),
        wetMix: rng.bounded(101) / 100.0,
      }),
      ({ ch, dryLat, wetLat, wetMix }) => {
        const budget = WorkBudget.defaultMax();
        const aligner = DryWetAligner.new(ch, dryLat, wetLat);
        const a = aligner.alignment();
        const expectedAligned = Math.max(dryLat, wetLat);
        if (a.alignedLatencySamples !== expectedAligned) return false;
        if (a.dryDelaySamples !== expectedAligned - dryLat) return false;
        if (a.wetDelaySamples !== expectedAligned - wetLat) return false;

        // Dry path already has dryLat latency and wet path has wetLat latency;
        // DryWetAligner delays each so both arrive simultaneously at expectedAligned.
        const frames = expectedAligned + 8;
        const dry = Array.from({ length: ch }, () => new Float64Array(frames));
        const wet = Array.from({ length: ch }, () => new Float64Array(frames));
        const out = Array.from({ length: ch }, () => new Float64Array(frames));
        for (let c = 0; c < ch; c++) {
          dry[c][dryLat] = 1.0;
          wet[c][wetLat] = 1.0;
        }
        aligner.mixBlocks(dry, wet, wetMix, out, budget);
        for (let c = 0; c < ch; c++) {
          for (let f = 0; f < frames; f++) {
            const expected = f === expectedAligned ? 1.0 : 0.0;
            if (Math.abs(out[c][f] - expected) > 1e-12) return false;
          }
        }

        // Direct DelayLine exact shift check for an impulse at frame 0.
        const dl = DelayLine.new(1, dryLat);
        const dlIn = new Float64Array(frames);
        dlIn[0] = 1.0;
        const dlOut = new Float64Array(frames);
        dl.processBlock([dlIn], [dlOut], budget);
        return Math.abs(dlOut[dryLat] - 1.0) < 1e-12;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: AutomationLane monotonicity, range bounds, and evaluateRange == evaluateAt equivalence", () => {
    const verdict = checkProperty(
      0x4155_544f_5f50_4254n,
      { numTests: 64 },
      (rng) => {
        const x1 = rng.bounded(1001) / 1000.0;
        const y1 = rng.bounded(1001) / 1000.0;
        const x2 = rng.bounded(1001) / 1000.0;
        const y2 = rng.bounded(1001) / 1000.0;
        const steepExp = (rng.bounded(401) - 200) / 10.0;
        const steepLog = rng.bounded(1001) / 10.0;
        return { x1, y1, x2, y2, steepExp, steepLog };
      },
      ({ x1, y1, x2, y2, steepExp, steepLog }) => {
        const budget = WorkBudget.defaultMax();
        const pts = [
          AutomationPoint.new(0, 0.0, AutomationCurve.cubicBezier(x1, y1, x2, y2)),
          AutomationPoint.new(32, 10.0, AutomationCurve.exponential(steepExp)),
          AutomationPoint.new(64, 20.0, AutomationCurve.logarithmic(steepLog)),
          AutomationPoint.new(96, 30.0, AutomationCurve.Linear),
        ];
        const lane = AutomationLane.fromPoints(-5.0, pts, budget);
        const block = new Float64Array(100);
        lane.evaluateRange(0, block, budget);

        for (let s = 0; s < block.length; s++) {
          const single = lane.evaluateAt(s, budget);
          if (block[s] !== single) return false;
          if (!Number.isFinite(single) || single < 0.0 || single > 30.0) {
            return false;
          }
          if (s > 0 && block[s] < block[s - 1] - 1e-12) {
            return false;
          }
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });
});
