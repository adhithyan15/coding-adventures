import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  checkProperty,
  CoverageBitmap,
  fuzzTarget,
  SplitMix64,
  type FuzzOutcome,
} from "@coding-adventures/test-bootstrap";
import {
  CurveShape,
  CycleDetectedError,
  DahdsrEnvelope,
  EnvelopeLfoError,
  LfoEngine,
  LfoPolarity,
  LfoRate,
  LfoWaveform,
  LinearRampSmoother,
  MAX_MOD_NODES,
  MAX_MOD_ROUTES,
  MAX_STAGES,
  ModulationMatrix,
  MsegEnvelope,
  OnePoleSmoother,
  SUBNORMAL_THRESHOLD,
  TempoDivision,
  TriggerMode,
} from "../src/index.js";

function sampleUnit(rng: SplitMix64): number {
  return rng.bounded(1_000_001) / 1_000_000;
}

function sampleBipolar(rng: SplitMix64): number {
  return sampleUnit(rng) * 2.0 - 1.0;
}

function assertHygienic(v: number, lo: number, hi: number): boolean {
  if (!Number.isFinite(v)) return false;
  if (v < lo || v > hi) return false;
  if (v !== 0.0 && Math.abs(v) < SUBNORMAL_THRESHOLD) return false;
  if (Object.is(v, -0)) return false;
  return true;
}

describe("Property-Based Tests (SplitMix64) & Fuzzing for DAW01", () => {
  it("PBT: DAHDSR invariants across curves and trigger modes", () => {
    const curves = [CurveShape.Linear, CurveShape.Exponential, CurveShape.Logarithmic];
    const modes = [TriggerMode.Retrigger, TriggerMode.Legato, TriggerMode.Steal];

    const verdict = checkProperty(
      0xda01_0001_0002_0003n,
      { numTests: 80 },
      (rng) => ({
        sr: 100.0 + sampleUnit(rng) * 96_000.0,
        delaySeconds: sampleUnit(rng) * 0.01,
        attackSeconds: sampleUnit(rng) * 0.02,
        holdSeconds: sampleUnit(rng) * 0.01,
        decaySeconds: sampleUnit(rng) * 0.02,
        sustainLevel: sampleUnit(rng),
        releaseSeconds: sampleUnit(rng) * 0.02,
        attackCurve: curves[rng.bounded(3)],
        decayCurve: curves[rng.bounded(3)],
        releaseCurve: curves[rng.bounded(3)],
        triggerMode: modes[rng.bounded(3)],
      }),
      (cfg) => {
        const env = new DahdsrEnvelope(cfg.sr, cfg);
        const block = new Float64Array(128);
        env.noteOn();
        env.processBlock(block);
        for (const s of block) {
          if (!assertHygienic(s, 0.0, 1.0)) return false;
        }
        env.noteOn();
        env.processBlock(block);
        for (const s of block) {
          if (!assertHygienic(s, 0.0, 1.0)) return false;
        }
        env.noteOff();
        env.processBlock(block);
        for (const s of block) {
          if (!assertHygienic(s, 0.0, 1.0)) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: MSEG monotonic breakpoints produce hygienic bounded outputs", () => {
    const curves = [CurveShape.Linear, CurveShape.Exponential, CurveShape.Logarithmic];
    const verdict = checkProperty(
      0xda01_1111_2222_3333n,
      { numTests: 60 },
      (rng) => {
        const count = 2 + rng.bounded(MAX_STAGES - 1);
        let t = 0.0;
        const points = [];
        for (let i = 0; i < count; i++) {
          if (i > 0) {
            t += 0.001 + sampleUnit(rng) * 0.02;
          }
          points.push({
            timeSeconds: t,
            level: sampleUnit(rng),
            curve: curves[rng.bounded(3)],
          });
        }
        const sustainIndex =
          count >= 3 && rng.bounded(2) === 0 ? 1 + rng.bounded(count - 2) : null;
        return {
          sr: 1_000.0 + sampleUnit(rng) * 47_000.0,
          points,
          sustainIndex,
        };
      },
      ({ sr, points, sustainIndex }) => {
        const env = new MsegEnvelope(sr, { points, sustainIndex, loopRange: null });
        const buf = new Float64Array(256);
        env.noteOn();
        env.processBlock(buf);
        for (const s of buf) {
          if (!assertHygienic(s, 0.0, 1.0)) return false;
        }
        env.noteOff();
        env.processBlock(buf);
        for (const s of buf) {
          if (!assertHygienic(s, 0.0, 1.0)) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: LFO determinism and range across waveforms, polarities, and rate modes", () => {
    const waveforms = [
      LfoWaveform.Sine,
      LfoWaveform.Triangle,
      LfoWaveform.SawUp,
      LfoWaveform.SawDown,
      LfoWaveform.Square,
      LfoWaveform.SampleAndHold,
    ];
    const divisions = [
      TempoDivision.Whole,
      TempoDivision.Half,
      TempoDivision.Quarter,
      TempoDivision.Eighth,
      TempoDivision.Sixteenth,
      TempoDivision.DottedQuarter,
      TempoDivision.TripletEighth,
    ];

    const verdict = checkProperty(
      0xda01_4444_5555_6666n,
      { numTests: 60 },
      (rng) => ({
        sr: 1_000.0 + sampleUnit(rng) * 95_000.0,
        waveform: waveforms[rng.bounded(waveforms.length)],
        polarity: rng.bounded(2) === 0 ? LfoPolarity.Bipolar : LfoPolarity.Unipolar,
        rate:
          rng.bounded(2) === 0
            ? LfoRate.hz(sampleUnit(rng) * 50.0)
            : LfoRate.tempoSync(
                40.0 + sampleUnit(rng) * 200.0,
                divisions[rng.bounded(divisions.length)],
              ),
        phaseOffset: sampleUnit(rng),
        seed: rng.nextU64(),
      }),
      (cfg) => {
        const lfo = new LfoEngine(cfg.sr, cfg);
        const a = new Float64Array(128);
        lfo.processBlock(a);
        const lo = cfg.polarity === LfoPolarity.Bipolar ? -1.0 : 0.0;
        for (const s of a) {
          if (!assertHygienic(s, lo, 1.0)) return false;
        }
        lfo.resetPhase();
        const b = new Float64Array(128);
        lfo.processBlock(b);
        for (let i = 0; i < a.length; i++) {
          if (a[i] !== b[i]) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: Smoothers never overshoot target", () => {
    const verdict = checkProperty(
      0xda01_7777_8888_9999n,
      { numTests: 60 },
      (rng) => ({
        sr: 100.0 + sampleUnit(rng) * 48_000.0,
        time: sampleUnit(rng) * 0.05,
        init: sampleBipolar(rng) * 10.0,
        target: sampleBipolar(rng) * 10.0,
      }),
      ({ sr, time, init, target }) => {
        const lo = Math.min(init, target) - 1e-12;
        const hi = Math.max(init, target) + 1e-12;

        const op = new OnePoleSmoother(sr, time, init);
        op.setTarget(target);
        for (let i = 0; i < 128; i++) {
          if (!assertHygienic(op.nextSample(), lo, hi)) return false;
        }

        const lr = new LinearRampSmoother(sr, time, init);
        lr.setTarget(target);
        for (let i = 0; i < 128; i++) {
          if (!assertHygienic(lr.nextSample(), lo, hi)) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: ModulationMatrix DAGs accept forward edges and reject reverse edges", () => {
    const rng = new SplitMix64(0xda01_aaaa_bbbb_ccccn);
    for (let trial = 0; trial < 40; trial++) {
      const n = 4 + rng.bounded(MAX_MOD_NODES - 4);
      const mat = new ModulationMatrix(n);
      const routeCount = 1 + rng.bounded(MAX_MOD_ROUTES / 2);
      for (let r = 0; r < routeCount; r++) {
        const a = rng.bounded(n - 1);
        const b = a + 1 + rng.bounded(n - 1 - a);
        mat.addRoute({
          source: a,
          target: b,
          depth: sampleBipolar(rng) * 2.0,
          bipolar: rng.bounded(2) === 0,
        });
      }
      const base = new Float64Array(n);
      for (let i = 0; i < n; i++) {
        base[i] = sampleBipolar(rng);
      }
      const out = new Float64Array(n);
      mat.evaluate(base, out);
      for (const v of out) {
        assert.ok(assertHygienic(v, -1.0, 1.0));
      }

      const first = mat.routes()[0];
      assert.throws(
        () =>
          mat.addRoute({
            source: first.target,
            target: first.source,
            depth: 0.5,
            bipolar: true,
          }),
        CycleDetectedError,
      );
    }
  });

  it("PBT: fuzzTarget fails closed cleanly on hostile numbers and buffers", () => {
    const report = fuzzTarget(
      [new Uint8Array([0, 1, 2, 3]), new Uint8Array([255, 254, 253, 252])],
      { maxIterations: 150, seed: 0xda01_f022_0001n, maxInputLen: 16 },
      (input: Uint8Array, cov: CoverageBitmap): FuzzOutcome => {
        const b0 = input[0] ?? 0;
        const b1 = input[1] ?? 0;
        const probe =
          b0 === 255
            ? Number.NaN
            : b0 === 254
              ? Number.POSITIVE_INFINITY
              : b0 === 253
                ? -5e-324
                : b0 === 252
                  ? 1e100
                  : (b0 - 128) * 100;

        try {
          cov.recordEdge(1);
          const env = new DahdsrEnvelope(probe === 0 ? 48_000 : probe, {
            sustainLevel: (b1 % 120) / 100,
          });
          env.noteOn();
          const buf = new Float64Array(8);
          env.processBlock(buf);
          for (const s of buf) {
            if (!assertHygienic(s, 0.0, 1.0)) {
              return { status: "crash", kind: "UnhygienicSample", frames: ["DahdsrEnvelope"] };
            }
          }
          cov.recordEdge(2);
          return { status: "pass" };
        } catch (err) {
          if (err instanceof EnvelopeLfoError) {
            cov.recordEdge(3);
            return { status: "pass" };
          }
          return {
            status: "crash",
            kind: err instanceof Error ? err.name : "UnknownError",
            frames: ["fuzzDaw01"],
          };
        }
      },
    );

    assert.equal(report.clean, true);
    assert.equal(report.crashes.length, 0);
  });
});
