import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  CoverageBitmap,
  SplitMix64,
  checkProperty,
  fuzzTarget,
  type FuzzOutcome,
} from "@coding-adventures/test-bootstrap";
import {
  Compressor,
  DetectionMode,
  EqBandType,
  EqDynamicsError,
  EqTopology,
  LookaheadLimiter,
  LoudnessMeter,
  MAX_EQ_BANDS,
  NoiseGate,
  ParametricEq,
  SUBNORMAL_THRESHOLD,
  defaultCompressorConfig,
  defaultEqBand,
  defaultLookaheadLimiterConfig,
  defaultNoiseGateConfig,
  measureTruePeak,
  type EqBand,
} from "../src/index.js";

function rngUnit(rng: SplitMix64): number {
  return Number(rng.nextU64() >> 11n) / Number(1n << 53n);
}

function rngBipolar(rng: SplitMix64): number {
  return rngUnit(rng) * 2.0 - 1.0;
}

function assertHygienic(v: number): void {
  assert.ok(Number.isFinite(v), `non-finite sample ${v}`);
  assert.ok(v === 0.0 || Math.abs(v) >= SUBNORMAL_THRESHOLD, `subnormal sample ${v}`);
  assert.ok(!Object.is(v, -0.0), "negative zero emitted");
}

describe("Property-Based Tests (SplitMix64) & Fuzzing for daw-eq-dynamics (DAW05)", () => {
  it("PBT: ParametricEq all band types and topologies remain pole-stable and hygienic", () => {
    const types: EqBandType[] = [
      EqBandType.Hpf,
      EqBandType.Lpf,
      EqBandType.Bandpass,
      EqBandType.Notch,
      EqBandType.Peaking,
      EqBandType.LowShelf,
      EqBandType.HighShelf,
    ];
    const topos: EqTopology[] = [EqTopology.ZdfSvf, EqTopology.BiquadDf2t];

    const verdict = checkProperty(
      0xda05_0001_0002_0003n,
      { numTests: 80 },
      (rng) => {
        const sr = 8_000.0 + rngUnit(rng) * 184_000.0;
        const ch = 1 + rng.bounded(4);
        const nBands = 1 + rng.bounded(MAX_EQ_BANDS);
        const bands: EqBand[] = [];
        for (let i = 0; i < nBands; i++) {
          bands.push({
            enabled: true,
            bandType: types[rng.bounded(types.length)],
            topology: topos[rng.bounded(2)],
            freqHz: 20.0 + rngUnit(rng) * (0.48 * sr - 20.0),
            q: 0.2 + rngUnit(rng) * 12.0,
            gainDb: -24.0 + rngUnit(rng) * 48.0,
          });
        }
        const bufs = Array.from({ length: ch }, () => {
          const arr = new Float64Array(128);
          for (let f = 0; f < 128; f++) arr[f] = rngBipolar(rng);
          return arr;
        });
        return { sr, ch, bands, bufs };
      },
      ({ sr, ch, bands, bufs }) => {
        const eq = new ParametricEq(sr, ch, bands);
        for (let i = 0; i < bands.length; i++) {
          const r = eq.bandMaxPoleRadius(i);
          if (r === undefined || r >= 1.0) return false;
        }
        eq.processBlock(bufs);
        for (const buf of bufs) {
          for (let f = 0; f < buf.length; f++) {
            assertHygienic(buf[f]);
          }
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: Compressor preserves hygiene and non-positive gain reduction", () => {
    const verdict = checkProperty(
      0xda05_1111_2222_3333n,
      { numTests: 80 },
      (rng) => {
        const sr = 16_000.0 + rngUnit(rng) * 80_000.0;
        const ch = 1 + rng.bounded(4);
        const cfg = {
          mode: rng.bounded(2) === 0 ? DetectionMode.Peak : DetectionMode.Rms,
          thresholdDb: -48.0 + rngUnit(rng) * 48.0,
          ratio: 1.0 + rngUnit(rng) * 30.0,
          kneeDb: rngUnit(rng) * 24.0,
          attackMs: rngUnit(rng) * 25.0,
          releaseMs: 5.0 + rngUnit(rng) * 150.0,
          makeupDb: -6.0 + rngUnit(rng) * 12.0,
          lookaheadMs: rngUnit(rng) * 10.0,
          rmsWindowMs: 1.0 + rngUnit(rng) * 30.0,
          linkChannels: rng.bounded(2) === 0,
        };
        const bufs = Array.from({ length: ch }, () => {
          const arr = new Float64Array(256);
          for (let f = 0; f < 256; f++) arr[f] = rngBipolar(rng) * 2.0;
          return arr;
        });
        return { sr, ch, cfg, bufs };
      },
      ({ sr, ch, cfg, bufs }) => {
        const comp = new Compressor(sr, ch, cfg);
        const tel = comp.processBlock(bufs);
        if (tel.maxGainReductionDb > 0.0) return false;
        for (const buf of bufs) {
          for (let f = 0; f < buf.length; f++) {
            assertHygienic(buf[f]);
          }
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: LookaheadLimiter never escapes 4x true-peak ceiling", () => {
    const rng = new SplitMix64(0xda05_4444_5555_6666n);
    for (let trial = 0; trial < 120; trial++) {
      const sr = 16_000.0 + rngUnit(rng) * 80_000.0;
      const ch = 1 + rng.bounded(4);
      const cfg = {
        ceilingDb: -24.0 + rngUnit(rng) * 24.0,
        lookaheadMs: rngUnit(rng) * 50.0,
        releaseMs: 1.0 + rngUnit(rng) * 100.0,
        linkChannels: rng.bounded(2) === 0,
      };
      const lim = new LookaheadLimiter(sr, ch, cfg);
      const ceiling = lim.ceilingLinear;

      const bufs = Array.from({ length: ch }, () => {
        const arr = new Float64Array(256);
        for (let i = 0; i < 256; i++) {
          arr[i] = trial % 3 === 0 && i % 4 < 2 ? 3.0 * rngUnit(rng) : 2.5 * rngBipolar(rng);
        }
        return arr;
      });
      lim.processBlock(bufs);

      for (const buf of bufs) {
        for (let f = 0; f < buf.length; f++) {
          assertHygienic(buf[f]);
          assert.ok(Math.abs(buf[f]) <= ceiling + 1.0e-12);
        }
      }
      const postTp = measureTruePeak(bufs);
      assert.ok(
        postTp <= ceiling + 1.0e-9,
        `trial ${trial}: post true_peak ${postTp} > ceiling ${ceiling}`,
      );
    }
  });

  it("PBT: NoiseGate never amplifies and respects attenuation floor", () => {
    const rng = new SplitMix64(0xda05_7777_8888_9999n);
    for (let trial = 0; trial < 80; trial++) {
      const sr = 8_000.0 + rngUnit(rng) * 88_000.0;
      const ch = 1 + rng.bounded(4);
      const cfg = {
        thresholdDb: -60.0 + rngUnit(rng) * 50.0,
        ratio: 1.0 + rngUnit(rng) * 99.0,
        hysteresisDb: rngUnit(rng) * 12.0,
        attackMs: rngUnit(rng) * 20.0,
        holdMs: rngUnit(rng) * 50.0,
        releaseMs: rngUnit(rng) * 100.0,
        floorDb: -100.0 + rngUnit(rng) * 90.0,
        linkChannels: rng.bounded(2) === 0,
      };
      const gate = new NoiseGate(sr, ch, cfg);
      const input = Array.from({ length: ch }, () => {
        const arr = new Float64Array(256);
        for (let f = 0; f < 256; f++) arr[f] = rngBipolar(rng);
        return arr;
      });
      const out = input.map((arr) => new Float64Array(arr));
      const tel = gate.processBlock(out);
      assert.ok(tel.minGainDb >= cfg.floorDb - 1e-9 && tel.minGainDb <= 1e-9);
      for (let c = 0; c < ch; c++) {
        for (let f = 0; f < 256; f++) {
          assertHygienic(out[c][f]);
          assert.ok(Math.abs(out[c][f]) <= Math.abs(input[c][f]) + 1.0e-12);
        }
      }
    }
  });

  it("PBT: LoudnessMeter is chunk-size invariant and truePeak >= samplePeak", () => {
    const rng = new SplitMix64(0xda05_aaaa_bbbb_ccccn);
    const rates = [44_100.0, 48_000.0, 96_000.0];
    for (let trial = 0; trial < 20; trial++) {
      const sr = rates[rng.bounded(rates.length)];
      const total = Math.floor(sr * 0.6);
      const freq = 200.0 + rngUnit(rng) * 3_000.0;
      const amp = 0.05 + rngUnit(rng) * 0.9;
      const left = new Float64Array(total);
      const right = new Float64Array(total);
      for (let n = 0; n < total; n++) {
        left[n] = amp * Math.sin((2.0 * Math.PI * freq * n) / sr);
        right[n] = 0.8 * amp * Math.cos((2.0 * Math.PI * (freq * 1.1) * n) / sr);
      }

      const whole = new LoudnessMeter(sr, 2);
      const sWhole = whole.processBlock([left, right]);

      const chunked = new LoudnessMeter(sr, 2);
      let pos = 0;
      let sChunked = chunked.snapshot();
      while (pos < total) {
        const step = Math.min(1 + rng.bounded(512), total - pos);
        sChunked = chunked.processBlock([
          left.subarray(pos, pos + step),
          right.subarray(pos, pos + step),
        ]);
        pos += step;
      }

      assert.ok(sWhole.truePeak >= sWhole.samplePeak);
      assert.ok(Math.abs(sWhole.momentaryLufs - sChunked.momentaryLufs) < 1.0e-9);
      assert.ok(Math.abs(sWhole.shortTermLufs - sChunked.shortTermLufs) < 1.0e-9);
      assert.ok(Math.abs(sWhole.integratedLufs - sChunked.integratedLufs) < 1.0e-9);
      assert.ok(Math.abs(sWhole.rmsLinear - sChunked.rmsLinear) < 1.0e-12);
      assert.ok(Math.abs(sWhole.truePeak - sChunked.truePeak) < 1.0e-12);
    }
  });

  it("Fuzz: CWE-20/190/369/400/1321 fuzzing fails closed with EqDynamicsError", () => {
    const report = fuzzTarget(
      [new Uint8Array([0, 1, 2, 3]), new Uint8Array([255, 254, 128, 7])],
      { maxIterations: 150, seed: 0xda05_f022n, maxInputLen: 32 },
      (input: Uint8Array, cov: CoverageBitmap): FuzzOutcome => {
        const b0 = input[0] ?? 0;
        const b1 = input[1] ?? 0;
        const b2 = input[2] ?? 0;
        const srProbe =
          b0 === 255
            ? Number.NaN
            : b0 === 254
              ? Number.POSITIVE_INFINITY
              : b0 === 253
                ? 0.0
                : b0 === 252
                  ? -5e-324
                  : b0 === 251
                    ? 1e100
                    : 48_000.0;
        const chProbe = b1 === 255 ? 0 : b1 === 254 ? 17 : b1 === 253 ? 1.5 : 1 + (b1 % 2);
        const qProbe = b2 === 255 ? 0.0 : b2 === 254 ? -5e-324 : 0.707;

        try {
          cov.recordEdge(1);
          const eq = new ParametricEq(srProbe, chProbe, [{ ...defaultEqBand(), q: qProbe }]);
          const comp = new Compressor(srProbe, chProbe, defaultCompressorConfig());
          const lim = new LookaheadLimiter(srProbe, chProbe, defaultLookaheadLimiterConfig());
          const gate = new NoiseGate(srProbe, chProbe, defaultNoiseGateConfig());
          const meter = new LoudnessMeter(srProbe, chProbe);

          const bufs = Array.from({ length: chProbe }, () => new Float64Array([0.1, -0.2, 0.3, -0.4]));
          eq.processBlock(bufs);
          comp.processBlock(bufs);
          lim.processBlock(bufs);
          gate.processBlock(bufs);
          meter.processBlock(bufs);
          cov.recordEdge(2);
          return { status: "pass" };
        } catch (err) {
          if (err instanceof EqDynamicsError) {
            cov.recordEdge(3);
            return { status: "pass" };
          }
          return {
            status: "crash",
            kind: err instanceof Error ? err.name : "UnknownError",
            frames: ["fuzzDaw05"],
          };
        }
      },
    );
    assert.equal(report.clean, true);
    assert.equal(report.crashes.length, 0);
  });
});
