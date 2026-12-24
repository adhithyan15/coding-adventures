import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  SplitMix64,
  checkProperty,
} from "@coding-adventures/test-bootstrap";
import {
  AutoDuck,
  BandCompressorConfig,
  ConvolutionReverb,
  DitherMode,
  DitherProcessor,
  GraphicEq,
  MAX_GRAPHIC_GAIN_DB,
  MAX_IR_SAMPLES,
  MAX_SAMPLE_AMPLITUDE,
  MIN_GRAPHIC_GAIN_DB,
  MasteringError,
  MatchEq,
  MidSideImager,
  MultibandCompressor,
  NUM_GRAPHIC_BANDS,
  SUBNORMAL_THRESHOLD,
  SpectralProfile,
  decodeMidSide,
  encodeMidSide,
  measureTruePeak,
  rfftScalar,
  validateChannels,
  validateConvolverBounds,
  validateCrossoversHz,
  validateDuckDbCenti,
  validateGraphicGainCdb,
  validateInputFrames,
  validateMsWidthMilli,
  validateMultibandRatioCenti,
  validateWetDryMilli,
  validateWorkBudget,
} from "../src/index.js";

function uniformFloat(rng: SplitMix64, lo: number, hi: number): number {
  const u = Number(rng.nextU64() >> 11n) / 9007199254740992.0;
  return lo + u * (hi - lo);
}

function bipolar(rng: SplitMix64): number {
  return uniformFloat(rng, -1.0, 1.0);
}

function isHygienic(v: number): boolean {
  if (!Number.isFinite(v)) return false;
  if (Math.abs(v) > MAX_SAMPLE_AMPLITUDE) return false;
  if (Object.is(v, -0.0)) return false;
  if (v !== 0.0 && Math.abs(v) < SUBNORMAL_THRESHOLD) return false;
  return true;
}

describe("AUD05 Property-Based Tests (SplitMix64)", () => {
  it("PBT: LR4 crossover flat all-pass sum & pole stability", () => {
    const verdict = checkProperty(
      0xa0d5_0001_0002_0003n,
      { numTests: 15 },
      (rng) => {
        const sr = uniformFloat(rng, 32_000.0, 192_000.0);
        const maxHz = 0.44 * sr;
        const f0 = uniformFloat(rng, 30.0, 230.0);
        const f1 = f0 * uniformFloat(rng, 2.0, 5.0);
        const f2 = Math.min(maxHz, f1 * uniformFloat(rng, 2.0, 5.0));
        return { sr, maxHz, f0, f1, f2 };
      },
      ({ sr, maxHz, f0, f1, f2 }) => {
        if (!(f0 < f1 && f1 < f2 && f2 <= maxHz)) return true;
        const bypass = new BandCompressorConfig({ bypass: true });
        const mb = new MultibandCompressor(sr, 1, {
          crossoverHz: [f0, f1, f2],
          bands: [bypass, bypass, bypass, bypass],
        });
        if (!(mb.maxCrossoverPoleRadius() < 1.0)) return false;
        const n = 8_192;
        const impulse = new Float64Array(n);
        impulse[0] = 0.5;
        mb.processBlock([impulse]);
        for (let i = 0; i < n; i++) {
          if (!isHygienic(impulse[i])) return false;
        }
        const spec = rfftScalar(impulse);
        const binHz = sr / n;
        for (let k = 2; k <= n / 2; k++) {
          const freq = k * binHz;
          if (freq >= 30.0 && freq <= 0.44 * sr) {
            const mag = Math.hypot(spec[2 * k], spec[2 * k + 1]);
            if (Math.abs(mag - 0.5) >= 5.0e-4) return false;
          }
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: MultibandCompressor enforces ceiling and sample hygiene", () => {
    const verdict = checkProperty(
      0xa0d5_1111_2222_3333n,
      { numTests: 25 },
      (rng) => {
        const sr = uniformFloat(rng, 16_000.0, 96_000.0);
        const ch = 1 + rng.bounded(4);
        const maxHz = 0.42 * sr;
        const f0 = uniformFloat(rng, 25.0, 175.0);
        const f1 = Math.min(maxHz * 0.5, f0 + uniformFloat(rng, 100.0, 1_100.0));
        const f2 = Math.min(maxHz, f1 + uniformFloat(rng, 100.0, 3_100.0));
        const bands = [0, 1, 2, 3].map(
          () =>
            new BandCompressorConfig({
              thresholdDb: uniformFloat(rng, -48.0, 0.0),
              ratio: uniformFloat(rng, 1.0, 20.0),
              attackMs: uniformFloat(rng, 0.5, 30.5),
              releaseMs: uniformFloat(rng, 5.0, 205.0),
              makeupDb: uniformFloat(rng, -6.0, 12.0),
              kneeDb: uniformFloat(rng, 0.0, 12.0),
              solo: rng.bounded(8) === 0,
              bypass: rng.bounded(4) === 0,
            }),
        );
        const ceilingDb = uniformFloat(rng, -12.0, 0.0);
        const lookaheadMs = uniformFloat(rng, 0.0, 5.0);
        const releaseMs = uniformFloat(rng, 10.0, 110.0);
        const frames = 128;
        const bufs: Float64Array[] = [];
        for (let c = 0; c < ch; c++) {
          const b = new Float64Array(frames);
          for (let i = 0; i < frames; i++) b[i] = bipolar(rng) * 2.0;
          bufs.push(b);
        }
        return {
          sr,
          ch,
          f0,
          f1,
          f2,
          bands,
          ceilingDb,
          lookaheadMs,
          releaseMs,
          bufs,
        };
      },
      ({
        sr,
        ch,
        f0,
        f1,
        f2,
        bands,
        ceilingDb,
        lookaheadMs,
        releaseMs,
        bufs,
      }) => {
        const mb = new MultibandCompressor(sr, ch, {
          crossoverHz: [f0, f1, f2],
          bands,
          ceilingDb,
          limiterLookaheadMs: lookaheadMs,
          limiterReleaseMs: releaseMs,
        });
        const tel = mb.processBlock(bufs);
        const ceilLin = mb.ceilingLinear();
        if (tel.outputPeak > ceilLin + 1.0e-9) return false;
        if (measureTruePeak(bufs) > ceilLin + 1.0e-9) return false;
        for (const chBuf of bufs) {
          for (let i = 0; i < chBuf.length; i++) {
            if (!isHygienic(chBuf[i]) || Math.abs(chBuf[i]) > ceilLin + 1.0e-9) {
              return false;
            }
          }
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: GraphicEq & MatchEq pole stability, bounds, and hygiene", () => {
    const verdict = checkProperty(
      0xa0d5_2222_3333_4444n,
      { numTests: 30 },
      (rng) => {
        const sr = uniformFloat(rng, 8_000.0, 192_000.0);
        const ch = 1 + rng.bounded(4);
        const gains = new Float64Array(NUM_GRAPHIC_BANDS);
        const srcArr = new Array<number>(NUM_GRAPHIC_BANDS);
        const refArr = new Array<number>(NUM_GRAPHIC_BANDS);
        for (let i = 0; i < NUM_GRAPHIC_BANDS; i++) {
          gains[i] = uniformFloat(rng, MIN_GRAPHIC_GAIN_DB, MAX_GRAPHIC_GAIN_DB);
          srcArr[i] = uniformFloat(rng, -60.0, 0.0);
          refArr[i] = uniformFloat(rng, -60.0, 0.0);
        }
        const q = uniformFloat(rng, 0.5, 10.5);
        const sb = rng.bounded(8);
        const amt = uniformFloat(rng, 0.0, 1.0);
        const bufs: Float64Array[] = [];
        for (let c = 0; c < ch; c++) {
          const b = new Float64Array(64);
          for (let i = 0; i < 64; i++) b[i] = bipolar(rng);
          bufs.push(b);
        }
        return { sr, ch, gains, q, srcArr, refArr, sb, amt, bufs };
      },
      ({ sr, ch, gains, q, srcArr, refArr, sb, amt, bufs }) => {
        const geq = GraphicEq.withGainsAndQ(sr, ch, gains, q);
        for (let idx = 0; idx < NUM_GRAPHIC_BANDS; idx++) {
          if (geq.isBandInNyquist(idx)) {
            const r = geq.bandMaxPoleRadius(idx);
            if (r === null || r >= 1.0) return false;
          } else if (geq.bandMaxPoleRadius(idx) !== null) {
            return false;
          }
        }
        geq.processBlock(bufs);
        for (const chBuf of bufs) {
          for (let i = 0; i < chBuf.length; i++) {
            if (!isHygienic(chBuf[i])) return false;
          }
        }
        const curve = MatchEq.computeMatchCurve(
          new SpectralProfile(srcArr),
          new SpectralProfile(refArr),
          sb,
          amt,
        );
        for (const g of curve) {
          if (
            !isHygienic(g) ||
            g < MIN_GRAPHIC_GAIN_DB ||
            g > MAX_GRAPHIC_GAIN_DB
          ) {
            return false;
          }
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: MidSide, AutoDuck, and Dither invariants", () => {
    const verdict = checkProperty(
      0xa0d5_3333_4444_5555n,
      { numTests: 40 },
      (rng) => {
        const lIn = bipolar(rng) * 100.0;
        const rIn = bipolar(rng) * 100.0;
        const sr = uniformFloat(rng, 16_000.0, 96_000.0);
        const lBuf = new Float64Array(64);
        const rBuf = new Float64Array(64);
        const t0 = new Float64Array(64);
        const t1 = new Float64Array(64);
        const sc = new Float64Array(64);
        const dBuf = new Float64Array(64);
        for (let i = 0; i < 64; i++) {
          lBuf[i] = bipolar(rng);
          rBuf[i] = bipolar(rng);
          t0[i] = bipolar(rng);
          t1[i] = bipolar(rng);
          sc[i] = bipolar(rng);
          dBuf[i] = bipolar(rng) * 0.5;
        }
        const duckDb = uniformFloat(rng, 0.0, 48.0);
        const threshDb = uniformFloat(rng, -40.0, -10.0);
        const atkMs = uniformFloat(rng, 0.5, 20.5);
        const relMs = uniformFloat(rng, 5.0, 105.0);
        const holdMs = uniformFloat(rng, 0.0, 20.0);
        return {
          lIn,
          rIn,
          sr,
          lBuf,
          rBuf,
          t0,
          t1,
          sc,
          dBuf,
          duckDb,
          threshDb,
          atkMs,
          relMs,
          holdMs,
        };
      },
      ({
        lIn,
        rIn,
        sr,
        lBuf,
        rBuf,
        t0,
        t1,
        sc,
        dBuf,
        duckDb,
        threshDb,
        atkMs,
        relMs,
        holdMs,
      }) => {
        const [m, s] = encodeMidSide(lIn, rIn);
        if (Math.abs(m - (lIn + rIn) * 0.5) >= 1.0e-12) return false;
        if (Math.abs(s - (lIn - rIn) * 0.5) >= 1.0e-12) return false;
        const [lRec, rRec] = decodeMidSide(m, s);
        if (Math.abs(lRec - lIn) >= 1.0e-11) return false;
        if (Math.abs(rRec - rIn) >= 1.0e-11) return false;

        const zeroWidth = new MidSideImager(sr, {
          width: 0.0,
          monoBelowHz: null,
        });
        zeroWidth.processBlock([lBuf, rBuf]);
        for (let i = 0; i < 64; i++) {
          if (!isHygienic(lBuf[i]) || lBuf[i] !== rBuf[i]) return false;
        }

        const duck = new AutoDuck(sr, 2, {
          thresholdDb: threshDb,
          duckDb,
          attackMs: atkMs,
          releaseMs: relMs,
          holdMs,
        });
        const tel = duck.processBlock([t0, t1], [sc]);
        if (tel.maxAttenuationDb < -duckDb - 1.0e-12 || tel.maxAttenuationDb > 0.0) {
          return false;
        }
        for (let i = 0; i < 64; i++) {
          if (!isHygienic(t0[i]) || !isHygienic(t1[i])) return false;
        }

        const dp = new DitherProcessor(1, {
          bitDepth: 16,
          mode: DitherMode.NOISE_SHAPED,
        });
        dp.processBlock([dBuf]);
        for (let i = 0; i < 64; i++) {
          if (!isHygienic(dBuf[i])) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: ConvolutionReverb matches direct convolution across random chunks", () => {
    const blockSizes = [64, 128, 256, 512];
    const verdict = checkProperty(
      0xa0d5_4444_5555_6666n,
      { numTests: 25 },
      (rng) => {
        const blockSize = blockSizes[rng.bounded(blockSizes.length)];
        const irLen = 1 + rng.bounded(140);
        const sigLen = 1 + rng.bounded(400);
        const ir = new Float64Array(irLen);
        const sig = new Float64Array(sigLen);
        for (let i = 0; i < irLen; i++) ir[i] = bipolar(rng) * 0.25;
        for (let i = 0; i < sigLen; i++) sig[i] = bipolar(rng);
        const steps: number[] = [];
        let pos = 0;
        while (pos < sigLen) {
          const step = Math.min(1 + rng.bounded(120), sigLen - pos);
          steps.push(step);
          pos += step;
        }
        return { blockSize, ir, sig, steps };
      },
      ({ blockSize, ir, sig, steps }) => {
        const sigLen = sig.length;
        const irLen = ir.length;
        const direct = new Float64Array(sigLen);
        for (let n = 0; n < sigLen; n++) {
          let acc = 0.0;
          for (let k = 0; k < irLen; k++) {
            if (n >= k) acc += ir[k] * sig[n - k];
          }
          direct[n] = acc;
        }
        const conv = new ConvolutionReverb(48_000.0, 1, [ir], {
          blockSize,
          wetDry: 1.0,
          irGainNorm: false,
        });
        const actual = new Float64Array(sig);
        let pos = 0;
        for (const step of steps) {
          const chunk = actual.subarray(pos, pos + step);
          conv.processBlock([chunk]);
          pos += step;
        }
        for (let i = 0; i < sigLen; i++) {
          if (!isHygienic(actual[i])) return false;
          if (Math.abs(actual[i] - direct[i]) >= 1.0e-9) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("handles 960k max IR samples and MatchEq Parseval consistency", () => {
    const ir = new Float64Array(MAX_IR_SAMPLES);
    for (let i = 0; i < MAX_IR_SAMPLES; i += 64) {
      ir[i] = Math.exp(-i / 120_000.0) * 0.25;
    }
    const conv = new ConvolutionReverb(48_000.0, 1, [ir], {
      blockSize: 2_048,
      wetDry: 0.5,
      irGainNorm: true,
    });
    assert.equal(conv.irLen(), MAX_IR_SAMPLES);
    assert.equal(conv.numPartitions(), 469);
    const buf = new Float64Array(4_096);
    for (let i = 0; i < 4_096; i++) {
      buf[i] = 0.5 * Math.sin((2.0 * Math.PI * 440.0 * i) / 48_000.0);
    }
    conv.processBlock([buf]);
    for (let i = 0; i < 4_096; i++) {
      assert.ok(isHygienic(buf[i]));
    }

    const sr = 48_000.0;
    const make = (n: number): Float64Array => {
      const a = new Float64Array(n);
      for (let i = 0; i < n; i++) {
        a[i] = 0.5 * Math.sin((2.0 * Math.PI * 1_000.0 * i) / sr);
      }
      return a;
    };
    const p8192 = MatchEq.measureProfile(sr, [make(8_192)]);
    const p1024 = MatchEq.measureProfile(sr, [make(1_024)]);
    const p256 = MatchEq.measureProfile(sr, [make(256)]);
    assert.ok(Math.abs(p8192.bandDb[17] - p1024.bandDb[17]) < 0.5);
    assert.ok(Math.abs(p8192.bandDb[17] - p256.bandDb[17]) < 2.5);
  });

  it("PBT: Warrant exact-domain oracles", () => {
    const bSizes = [64, 100, 128, 256, 512, 1_024, 2_048, 4_096];
    const verdict = checkProperty(
      0xa0d5_7777_8888_9999n,
      { numTests: 200 },
      (rng) => ({
        c: rng.bounded(25),
        f: rng.bounded(2_000_000),
        wc: rng.bounded(17),
        wf: rng.bounded(1_048_577),
        wo: rng.bounded(33),
        irLen: rng.bounded(1_000_000),
        bSize: bSizes[rng.bounded(bSizes.length)],
        f0: rng.bounded(1_000),
        f1: rng.bounded(5_000),
        f2: rng.bounded(25_000),
        g: rng.bounded(4_000) - 2_000,
        r: rng.bounded(3_000),
        d: rng.bounded(6_000),
        w: rng.bounded(3_000),
        wd: rng.bounded(2_000),
      }),
      ({ c, f, wc, wf, wo, irLen, bSize, f0, f1, f2, g, r, d, w, wd }) => {
        try {
          const v = validateChannels(c);
          if (v < 1 || v > 16) return false;
        } catch (err) {
          if (!(err instanceof MasteringError) || (c !== 0 && c <= 16)) {
            return false;
          }
        }
        try {
          const vf = validateInputFrames(f);
          if (vf > 1_048_576) return false;
        } catch (err) {
          if (!(err instanceof MasteringError) || f <= 1_048_576) return false;
        }
        try {
          const wt = validateWorkBudget(wc, wf, wo);
          if (wt > 268_435_456) return false;
        } catch (err) {
          if (
            !(err instanceof MasteringError) ||
            (wc !== 0 && wc * wf * wo <= 268_435_456)
          ) {
            return false;
          }
        }
        try {
          if (validateConvolverBounds(irLen, bSize) !== true) return false;
        } catch (err) {
          if (
            !(err instanceof MasteringError) ||
            (irLen !== 0 &&
              irLen <= 960_000 &&
              bSize !== 100 &&
              irLen <= 512 * bSize)
          ) {
            return false;
          }
        }
        try {
          if (validateCrossoversHz(f0, f1, f2, 21_600) !== true) return false;
        } catch (err) {
          if (
            !(err instanceof MasteringError) ||
            !(f0 < 20 || f2 > 21_600 || f0 >= f1 || f1 >= f2)
          ) {
            return false;
          }
        }
        try {
          const vg = validateGraphicGainCdb(g);
          if (vg < -1_800 || vg > 1_800) return false;
        } catch (err) {
          if (!(err instanceof MasteringError) || (g >= -1_800 && g <= 1_800)) {
            return false;
          }
        }
        try {
          const vr = validateMultibandRatioCenti(r);
          if (vr < 100 || vr > 2_000) return false;
        } catch (err) {
          if (!(err instanceof MasteringError) || (r >= 100 && r <= 2_000)) {
            return false;
          }
        }
        try {
          const vd = validateDuckDbCenti(d);
          if (vd > 4_800) return false;
        } catch (err) {
          if (!(err instanceof MasteringError) || d <= 4_800) return false;
        }
        try {
          const vw = validateMsWidthMilli(w);
          if (vw > 2_000) return false;
        } catch (err) {
          if (!(err instanceof MasteringError) || w <= 2_000) return false;
        }
        try {
          const vwd = validateWetDryMilli(wd);
          if (vwd > 1_000) return false;
        } catch (err) {
          if (!(err instanceof MasteringError) || wd <= 1_000) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });
});
