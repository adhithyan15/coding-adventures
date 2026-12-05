import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  checkProperty,
  type CoverageBitmap,
  type FuzzOutcome,
  fuzzTarget,
  SplitMix64,
} from "@coding-adventures/test-bootstrap";
import {
  AudioBlock,
  AutomationCurve,
  AutomationLane,
  type AutomationPoint,
  AuxSend,
  ChannelStrip,
  constantPowerGains,
  CycleDetectedError,
  dbToLinear,
  MAX_CHANNELS,
  MeterDetector,
  MixerError,
  SafetyLimiter,
  SoloMode,
  StudioMixer,
  SUBNORMAL_THRESHOLD,
} from "../src/index.js";

function sampleUnit(rng: SplitMix64): number {
  return rng.bounded(1_000_001) / 1_000_000;
}

function sampleBipolar(rng: SplitMix64): number {
  return sampleUnit(rng) * 2.0 - 1.0;
}

function assertHygienic(v: number, lo: number, hi: number): void {
  assert.equal(Number.isFinite(v), true, `non-finite sample ${v}`);
  assert.ok(v >= lo && v <= hi, `sample ${v} outside [${lo}, ${hi}]`);
  assert.ok(v === 0.0 || Math.abs(v) >= SUBNORMAL_THRESHOLD, `subnormal sample ${v}`);
  assert.equal(Object.is(v, -0.0), false, "negative zero emitted");
}

describe("Property-Based Tests (SplitMix64) & Fuzzing for daw-mixer", () => {
  it("PBT: constant-power pan energy conservation & AudioBlock interleaved roundtrip", () => {
    const verdict = checkProperty(
      0xda02_0001n,
      { numTests: 80 },
      (rng) => {
        const pan = sampleBipolar(rng);
        const ch = 1 + rng.bounded(MAX_CHANNELS);
        const frames = 1 + rng.bounded(64);
        const raw = new Float64Array(ch * frames);
        for (let i = 0; i < raw.length; i++) {
          raw[i] = sampleBipolar(rng);
        }
        return { pan, ch, frames, raw };
      },
      ({ pan, ch, frames, raw }) => {
        const [l, r] = constantPowerGains(pan);
        assertHygienic(l, 0.0, 1.0);
        assertHygienic(r, 0.0, 1.0);
        if (Math.abs(l * l + r * r - 1.0) >= 1e-12) return false;

        const blk = AudioBlock.fromInterleavedF64(ch, frames, 48_000.0, raw);
        const outF64 = new Float64Array(ch * frames);
        blk.toInterleavedF64(outF64);
        for (const s of outF64) {
          assertHygienic(s, -1.0, 1.0);
        }

        const outI16 = new Int16Array(ch * frames);
        blk.toInterleavedI16(outI16);
        if (outI16.length !== ch * frames) return false;

        const outF32 = new Float32Array(ch * frames);
        blk.toInterleavedF32(outF32);
        for (const s of outF32) {
          if (!Number.isFinite(s) || s < -1.0 || s > 1.0) return false;
        }
        return true;
      }
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: StudioMixer acyclic DAGs succeed and back-edges reject atomically", () => {
    const rng = new SplitMix64(0xda02_1111_2222_3333n);
    for (let trial = 0; trial < 40; trial++) {
      const busCount = 3 + rng.bounded(12);
      const ch = 1 + rng.bounded(4);
      const frames = 8 + rng.bounded(32);
      const mixer = new StudioMixer(ch, frames, 48_000.0, busCount);

      for (let b = 1; b < busCount; b++) {
        const parent = rng.bounded(b);
        mixer.setBusParent(b, parent);
        if (b >= 2 && rng.bounded(2) === 0) {
          const auxDst = rng.bounded(b);
          if (auxDst !== b) {
            mixer.addBusSend(b, new AuxSend(auxDst, sampleUnit(rng) * 0.5, rng.bounded(2) === 0));
          }
        }
      }

      const stripCount = 1 + rng.bounded(8);
      const inputs: AudioBlock[] = [];
      for (let i = 0; i < stripCount; i++) {
        const target = rng.bounded(busCount);
        const strip = new ChannelStrip(target);
        strip.setGainLinear(sampleUnit(rng) * 2.0);
        strip.setPan(sampleBipolar(rng));
        strip.setMute(rng.bounded(4) === 0);
        strip.setPolarityInvert(rng.bounded(2) === 0);
        if (busCount >= 2 && rng.bounded(2) === 0) {
          const sendBus = rng.bounded(busCount);
          strip.addSend(new AuxSend(sendBus, sampleUnit(rng), rng.bounded(2) === 0));
        }
        mixer.addStrip(strip);

        const raw = new Float64Array(ch * frames);
        for (let k = 0; k < raw.length; k++) {
          raw[k] = sampleBipolar(rng);
        }
        inputs.push(AudioBlock.fromInterleavedF64(ch, frames, 48_000.0, raw));
      }

      if (rng.bounded(2) === 0) {
        mixer.setStripSolo(rng.bounded(stripCount), true, SoloMode.Multi);
      }

      const master = new AudioBlock(ch, frames, 48_000.0);
      mixer.process(inputs, master);
      for (const s of master.samples()) {
        assertHygienic(s, -1.0e6, 1.0e6);
      }

      const prevBuses = mixer.buses;
      assert.throws(() => mixer.setBusParent(0, busCount - 1), CycleDetectedError);
      for (let i = 0; i < prevBuses.length; i++) {
        assert.equal(mixer.buses[i].equals(prevBuses[i]), true);
      }
    }
  });

  it("PBT: AutomationLane range and monotonic segments", () => {
    const rng = new SplitMix64(0xda02_4444_5555_6666n);
    const curves = [AutomationCurve.Step, AutomationCurve.Linear, AutomationCurve.Exponential];

    for (let trial = 0; trial < 60; trial++) {
      const count = 2 + rng.bounded(24);
      const pts: AutomationPoint[] = [];
      let t = 0.0;
      let lo = Number.POSITIVE_INFINITY;
      let hi = Number.NEGATIVE_INFINITY;
      for (let i = 0; i < count; i++) {
        if (i > 0) {
          t += 0.005 + sampleUnit(rng) * 0.1;
        }
        const val = sampleBipolar(rng) * 24.0;
        lo = Math.min(lo, val);
        hi = Math.max(hi, val);
        pts.push({
          timeSeconds: t,
          value: val,
          curve: curves[rng.bounded(3)],
        });
      }
      const lane = AutomationLane.fromPoints(0.0, pts);
      const buf = new Float64Array(128);
      lane.renderBlock(0.0, 400.0, buf);
      for (const v of buf) {
        assertHygienic(v, lo - 1e-12, hi + 1e-12);
      }
    }
  });

  it("PBT: SafetyLimiter true-peak ceiling and MeterDetector invariant across lookahead modes", () => {
    const rng = new SplitMix64(0xda02_7777_8888_9999n);
    for (let trial = 0; trial < 50; trial++) {
      const ch = 1 + rng.bounded(6);
      const frames = 16 + rng.bounded(128);
      const sr = 8_000.0 + sampleUnit(rng) * 88_000.0;
      const ceilingDb = -18.0 + sampleUnit(rng) * 18.0;
      const ceiling = dbToLinear(ceilingDb);
      const lookahead = rng.bounded(2) === 0 ? 0.0 : sampleUnit(rng) * 0.01;

      const raw = new Float64Array(ch * frames);
      for (let i = 0; i < raw.length; i++) {
        raw[i] = sampleBipolar(rng) * 4.0;
      }
      const blk = AudioBlock.fromInterleavedF64(ch, frames, sr, raw);
      const pre = MeterDetector.measureBlock(blk);
      assert.ok(pre.truePeak >= pre.samplePeak);
      assert.ok(pre.rms >= 0.0 && pre.rms <= pre.samplePeak + 1e-12);

      const limiter = new SafetyLimiter(ch, sr, {
        ceilingLinear: ceiling,
        lookaheadSeconds: lookahead,
        releaseSeconds: 0.01 + sampleUnit(rng) * 0.2,
      });
      const tel = limiter.processBlock(blk);
      assert.ok(tel.outputPeak <= ceiling + 1e-12);
      for (const s of blk.samples()) {
        assertHygienic(s, -ceiling - 1e-12, ceiling + 1e-12);
      }
      const post = MeterDetector.measureBlock(blk);
      assert.ok(post.truePeak <= ceiling + 1e-9);
    }
  });

  it("PBT: CWE-20/190/400/1321 fuzzing of daw-mixer fails closed cleanly", () => {
    const report = fuzzTarget(
      [new Uint8Array([0, 1, 2, 3]), new Uint8Array([255, 254, 128, 7])],
      { maxIterations: 150, seed: 0xda02_f001n, maxInputLen: 32 },
      (input: Uint8Array, cov: CoverageBitmap): FuzzOutcome => {
        const b0 = input[0] ?? 0;
        const b1 = input[1] ?? 0;
        const probe =
          b0 === 255
            ? 1e100
            : b0 === 254
              ? Number.NaN
              : b0 === 253
                ? Number.POSITIVE_INFINITY
                : b0 === 252
                  ? -5e-324
                  : (b0 - 128) / 64;

        try {
          cov.recordEdge(1);
          const ch = Math.max(1, (b1 % 4) + 1);
          const blk = new AudioBlock(ch, 8, 48_000.0);
          blk.channelMut(0)[0] = probe;
          const strip = new ChannelStrip(0);
          strip.setPan(probe);
          strip.setGainLinear(Math.abs(probe));
          const out = new AudioBlock(ch, 8, 48_000.0);
          strip.processInto(blk, false, out);
          cov.recordEdge(2);
        } catch (err) {
          if (err instanceof MixerError) {
            cov.recordEdge(3);
            return { status: "pass" };
          }
          return {
            status: "crash",
            kind: err instanceof Error ? err.name : "UnknownError",
            frames: ["fuzzDawMixer"],
          };
        }
        cov.recordEdge(4);
        return { status: "pass" };
      }
    );

    assert.equal(report.clean, true);
    assert.equal(report.crashes.length, 0);
  });
});
