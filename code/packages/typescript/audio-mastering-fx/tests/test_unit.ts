import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  AutoDuck,
  AutoDuckConfig,
  BandCompressorConfig,
  BiquadState,
  ConvolutionConfig,
  ConvolutionReverb,
  DEFAULT_DITHER_SEED,
  DitherConfig,
  DitherMode,
  DitherProcessor,
  EqBand,
  EqBandType,
  EqTopology,
  GraphicEq,
  LinearPhaseEq,
  LookaheadLimiter,
  LookaheadLimiterConfig,
  MatchEq,
  MidSideImager,
  MidSideImagerConfig,
  MultibandCompressor,
  MultibandConfig,
  NUM_GRAPHIC_BANDS,
  ParametricEq,
  SUPPORTED_DITHER_BIT_DEPTHS,
  SpectralProfile,
  WorkBudget,
  canonicalizeScalar,
  dbToLinear,
  decodeMidSide,
  encodeMidSide,
  finalizeBiquad,
  irfftScalar,
  linearToDbFloored,
  measureTruePeak,
  msToSamples,
  rfftScalar,
} from "../src/index.js";

function makeSine(
  freqHz: number,
  sr: number,
  length: number,
  amp: number,
): Float64Array {
  const out = new Float64Array(length);
  for (let i = 0; i < length; i++) {
    out[i] = amp * Math.sin((2.0 * Math.PI * freqHz * i) / sr);
  }
  return out;
}

describe("AUD05 Unit Tests", () => {
  it("rfftScalar and irfftScalar round-trip signals accurately and charge WorkBudget", () => {
    const n = 1_024;
    const sig = makeSine(1_000.0, 48_000.0, n, 0.5);
    const budget = new WorkBudget(100_000);
    const spec = rfftScalar(sig, budget);
    assert.equal(spec.length, 2 * (n / 2 + 1));
    assert.ok(budget.used() > 0);
    const rec = irfftScalar(spec, n, budget);
    assert.equal(rec.length, n);
    let maxErr = 0.0;
    for (let i = 0; i < n; i++) {
      maxErr = Math.max(maxErr, Math.abs(sig[i] - rec[i]));
    }
    assert.ok(maxErr < 1.0e-12);

    const plain = [1.0, 0.0, -1.0, 0.0];
    const recPlain = irfftScalar(rfftScalar(plain), 4);
    for (let i = 0; i < 4; i++) {
      assert.ok(Math.abs(plain[i] - recPlain[i]) < 1.0e-12);
    }
  });

  it("LR4 bypassed 4-band crossover sums to flat all-pass magnitude", () => {
    const sr = 48_000.0;
    const bypassBand = new BandCompressorConfig({ bypass: true });
    const cfg = new MultibandConfig({
      bands: [bypassBand, bypassBand, bypassBand, bypassBand],
    });
    const mb = new MultibandCompressor(sr, 1, cfg);
    assert.ok(mb.maxCrossoverPoleRadius() < 1.0);
    assert.equal(mb.sampleRateHz(), sr);
    assert.equal(mb.channels(), 1);

    const n = 4_096;
    const impulse = new Float64Array(n);
    impulse[0] = 0.5;
    mb.processBlock([impulse]);

    const spec = rfftScalar(impulse);
    const binHz = sr / n;
    for (let k = 2; k <= n / 2; k++) {
      const freq = k * binHz;
      if (freq >= 20.0 && freq <= 0.44 * sr) {
        const mag = Math.hypot(spec[2 * k], spec[2 * k + 1]);
        assert.ok(Math.abs(mag - 0.5) < 5.0e-4, `drift at ${freq} Hz: ${mag}`);
      }
    }
  });

  it("MultibandCompressor enforces limiter ceiling, solo, setConfig, clone, and reset", () => {
    const sr = 48_000.0;
    const hotBand = new BandCompressorConfig({ makeupDb: 24.0 });
    const cfg = new MultibandConfig({
      bands: [hotBand, hotBand, hotBand, hotBand],
      ceilingDb: 0.0,
      limiterLookaheadMs: 2.0,
      limiterReleaseMs: 50.0,
    });
    const mb = new MultibandCompressor(sr, 2, cfg);
    const hl = makeSine(440.0, sr, 2_048, 0.9);
    const hr = makeSine(440.0, sr, 2_048, 0.9);
    const tel = mb.processBlock([hl, hr]);
    assert.ok(tel.outputPeak <= 1.0 + 1.0e-12);
    assert.ok(tel.limiterMinGain < 1.0);
    for (let i = 0; i < 2_048; i++) {
      assert.ok(Math.abs(hl[i]) <= 1.0 + 1.0e-12);
      assert.ok(Math.abs(hr[i]) <= 1.0 + 1.0e-12);
    }
    assert.ok(measureTruePeak([hl, hr]) <= mb.ceilingLinear() + 1.0e-9);

    const soloBand = new BandCompressorConfig({ solo: true });
    mb.setConfig({
      bands: [soloBand, {}, {}, {}],
    });
    assert.equal(mb.config().bands[0].solo, true);
    mb.reset();
    const mb2 = mb.clone();
    assert.ok(mb2.equals(mb));
  });

  it("LookaheadLimiter enforces 4x true-peak ceiling in linked and unlinked modes", () => {
    const sr = 48_000.0;
    for (const linked of [true, false]) {
      const lim = new LookaheadLimiter(sr, 2, {
        ceilingDb: -3.0,
        lookaheadMs: 3.0,
        releaseMs: 30.0,
        linkChannels: linked,
      });
      assert.equal(lim.sampleRateHz(), sr);
      assert.equal(lim.channels(), 2);
      assert.ok(lim.lookaheadFrames() > 0);
      const lBuf = makeSine(1_000.0, sr, 1_024, 1.5);
      const rBuf = makeSine(2_500.0, sr, 1_024, 0.4);
      const tel = lim.processBlock([lBuf, rBuf]);
      const ceil = lim.ceilingLinear();
      assert.ok(tel.outputPeak <= ceil + 1.0e-12);
      assert.ok(tel.limitedSamples > 0);
      assert.ok(measureTruePeak([lBuf, rBuf]) <= ceil + 1.0e-9);
      lim.reset();
      assert.ok(lim.clone().equals(lim));
    }

    const lim0 = new LookaheadLimiter(sr, 1, {
      ceilingDb: -1.0,
      lookaheadMs: 0.0,
      releaseMs: 10.0,
    });
    const b0 = makeSine(1_000.0, sr, 128, 1.4);
    lim0.processBlock([b0]);
    assert.ok(measureTruePeak([b0]) <= lim0.ceilingLinear() + 1.0e-9);
    assert.equal(measureTruePeak([[0.5]]), 0.5);
  });

  it("GraphicEq skips bands above Nyquist guard and MatchEq fits source to reference", () => {
    const geq = new GraphicEq(44_100.0, 2);
    assert.equal(geq.sampleRateHz(), 44_100.0);
    assert.equal(geq.channels(), 2);
    assert.ok(geq.q() > 4.0);
    assert.equal(geq.isBandInNyquist(30), false);
    assert.equal(geq.bandMaxPoleRadius(30), null);
    assert.equal(geq.isBandInNyquist(17), true);
    const rad = geq.bandMaxPoleRadius(17);
    assert.ok(rad !== null && rad < 1.0);
    assert.equal(geq.isBandInNyquist(99), null);
    assert.equal(geq.bandMaxPoleRadius(-1), null);

    const orig = makeSine(1_000.0, 44_100.0, 512, 0.3);
    const lBuf = new Float64Array(orig);
    const rBuf = new Float64Array(orig);
    geq.processBlock([lBuf, rBuf]);
    assert.deepEqual(Array.from(lBuf), Array.from(orig));

    geq.setBandGainDb(17, 6.0);
    assert.equal(geq.gainsDb()[17], 6.0);
    geq.reset();
    assert.ok(geq.clone().equals(geq));

    const geqSet = new GraphicEq(48_000.0, 1);
    geqSet.setGainsDb(new Float64Array(NUM_GRAPHIC_BANDS).fill(1.0));
    assert.equal(geqSet.gainsDb()[0], 1.0);

    const meq = new MatchEq(48_000.0, 1);
    const src = makeSine(1_000.0, 48_000.0, 8_192, 0.1);
    const refSig = makeSine(1_000.0, 48_000.0, 8_192, 0.8);
    const curve = meq.fitAudio([src], [refSig], 2, 1.0);
    assert.equal(curve.length, NUM_GRAPHIC_BANDS);
    assert.ok(curve.every((g) => g >= -18.0 && g <= 18.0));
    assert.ok(curve[17] > 10.0);
    assert.deepEqual(meq.matchedCurveDb(), curve);
    assert.deepEqual(meq.graphicEq().gainsDb(), curve);
    const outSrc = src.slice(0, 512);
    meq.processBlock([outSrc]);
    meq.reset();
    assert.ok(meq.clone().equals(meq));

    const profEmpty = MatchEq.measureProfile(48_000.0, [[]]);
    assert.equal(profEmpty.bandDb.length, NUM_GRAPHIC_BANDS);
  });

  it("ParametricEq (ZDF SVF & DFII-T Biquad) and LinearPhaseEq process accurately", () => {
    const sr = 48_000.0;
    for (const topo of [EqTopology.ZDF_SVF, EqTopology.BIQUAD_DF2T]) {
      const bands = [
        new EqBand({ enabled: true, bandType: EqBandType.HPF, topology: topo, freqHz: 40.0, q: 0.707, gainDb: 0.0 }),
        new EqBand({ enabled: true, bandType: EqBandType.LPF, topology: topo, freqHz: 16_000.0, q: 0.707, gainDb: 0.0 }),
        new EqBand({ enabled: true, bandType: EqBandType.BANDPASS, topology: topo, freqHz: 1_000.0, q: 1.5, gainDb: 0.0 }),
        new EqBand({ enabled: true, bandType: EqBandType.NOTCH, topology: topo, freqHz: 2_000.0, q: 4.0, gainDb: 0.0 }),
        new EqBand({ enabled: true, bandType: EqBandType.PEAKING, topology: topo, freqHz: 1_000.0, q: 2.0, gainDb: 6.0 }),
        new EqBand({ enabled: true, bandType: EqBandType.LOW_SHELF, topology: topo, freqHz: 120.0, q: 0.707, gainDb: 3.0 }),
        new EqBand({ enabled: true, bandType: EqBandType.HIGH_SHELF, topology: topo, freqHz: 8_000.0, q: 0.707, gainDb: -3.0 }),
        new EqBand({ enabled: false, bandType: EqBandType.PEAKING, topology: topo, freqHz: 500.0, q: 1.0, gainDb: 12.0 }),
      ];
      const peq = new ParametricEq(sr, 2, bands);
      assert.ok(peq.maxPoleRadius() < 1.0);
      assert.equal(peq.sampleRateHz(), sr);
      assert.equal(peq.channels(), 2);
      assert.equal(peq.bands().length, 8);
      const lBuf = makeSine(1_000.0, sr, 256, 0.4);
      const rBuf = makeSine(1_000.0, sr, 256, 0.4);
      peq.processBlock([lBuf, rBuf]);
      peq.reset();
      assert.equal(peq.clone().bands().length, 8);
    }

    const peqEmpty = new ParametricEq(sr, 1);
    assert.equal(peqEmpty.maxPoleRadius(), 0.0);
    const bufPeq = new Float64Array([0.25, -0.25]);
    peqEmpty.processBlock([bufPeq]);
    assert.deepEqual(Array.from(bufPeq), [0.25, -0.25]);

    const lpeq = new LinearPhaseEq(sr, 1, 128);
    assert.equal(lpeq.sampleRateHz(), sr);
    assert.equal(lpeq.channels(), 1);
    assert.equal(lpeq.blockSize(), 128);
    assert.equal(lpeq.latencySamples(), 64);
    const sig = makeSine(1_000.0, sr, 300, 0.5);
    const out = new Float64Array(sig);
    lpeq.processBlock([out]);
    for (let i = 64; i < 300; i++) {
      assert.ok(Math.abs(out[i] - sig[i - 64]) < 1.0e-12);
    }

    const boost = new Float64Array(NUM_GRAPHIC_BANDS);
    boost[17] = 6.0;
    lpeq.setGainsDb(boost);
    assert.equal(lpeq.gainsDb()[17], 6.0);
    lpeq.reset();
    const out2 = makeSine(1_000.0, sr, 512, 0.3);
    lpeq.clone().processBlock([out2]);
    lpeq.processBlock([new Float64Array(0)]);
  });

  it("MidSideImager and AutoDuck behave accurately", () => {
    const [m, s] = encodeMidSide(0.6, 0.2);
    assert.ok(Math.abs(m - 0.4) < 1.0e-12);
    assert.ok(Math.abs(s - 0.2) < 1.0e-12);
    const [lDec, rDec] = decodeMidSide(m, s);
    assert.ok(Math.abs(lDec - 0.6) < 1.0e-12);
    assert.ok(Math.abs(rDec - 0.2) < 1.0e-12);

    const imager = new MidSideImager(48_000.0);
    assert.equal(imager.sampleRateHz(), 48_000.0);
    const origL = [0.123_456_789, -0.987_654_321, 0.5, -0.25];
    const origR = [-0.444_444_444, 0.777_777_777, 0.1, 0.8];
    const lBuf = new Float64Array(origL);
    const rBuf = new Float64Array(origR);
    imager.processBlock([lBuf, rBuf]);
    assert.deepEqual(Array.from(lBuf), origL);
    assert.deepEqual(Array.from(rBuf), origR);

    const monoImager = new MidSideImager(48_000.0, {
      width: 1.0,
      monoBelowHz: 200.0,
    });
    const bl = makeSine(50.0, 48_000.0, 4_096, 0.5);
    const br = bl.map((v) => -v);
    monoImager.processBlock([bl, br]);
    let diffPeak = 0.0;
    for (let i = 2_048; i < 4_096; i++) {
      diffPeak = Math.max(diffPeak, Math.abs(bl[i] - br[i]));
    }
    assert.ok(diffPeak < 0.02);
    monoImager.setConfig(new MidSideImagerConfig({ width: 1.5, monoBelowHz: null }));
    monoImager.reset();
    assert.ok(monoImager.clone().equals(monoImager));

    const duck = new AutoDuck(48_000.0, 2, {
      thresholdDb: -20.0,
      duckDb: 12.0,
      attackMs: 0.5,
      releaseMs: 20.0,
      holdMs: 5.0,
    });
    assert.equal(duck.sampleRateHz(), 48_000.0);
    assert.equal(duck.channels(), 2);
    assert.equal(duck.holdFrames(), 240);
    const bedL = new Float64Array(1_024).fill(0.5);
    const bedR = new Float64Array(1_024).fill(0.5);
    const sc = new Float64Array(1_024).fill(0.8);
    const tel = duck.processBlock([bedL, bedR], [sc]);
    assert.ok(tel.maxAttenuationDb < -11.0);
    assert.ok(Math.abs(bedL[1_000]) < 0.14);
    duck.setConfig(new AutoDuckConfig());
    duck.reset();
    assert.ok(duck.clone().equals(duck));
  });

  it("ConvolutionReverb matches direct convolution and DitherProcessor dithers 16/24-bit", () => {
    const ir = [0.6, -0.35, 0.2, 0.1, -0.05];
    const conv = new ConvolutionReverb(48_000.0, 1, [ir], {
      blockSize: 64,
      wetDry: 1.0,
      irGainNorm: false,
    });
    assert.equal(conv.sampleRateHz(), 48_000.0);
    assert.equal(conv.channels(), 1);
    assert.equal(conv.irLen(), ir.length);
    assert.equal(conv.numPartitions(), 1);
    assert.equal(conv.irScale(0), 1.0);
    assert.equal(conv.irScale(5), null);

    const x = new Float64Array(173);
    for (let i = 0; i < x.length; i++) {
      x[i] = Math.sin(i * 0.17) * 0.7;
    }
    const direct = new Float64Array(x.length);
    for (let n = 0; n < x.length; n++) {
      let acc = 0.0;
      for (let k = 0; k < ir.length; k++) {
        if (n >= k) acc += ir[k] * x[n - k];
      }
      direct[n] = acc;
    }

    const y = new Float64Array(x);
    conv.processBlock([y]);
    let maxErr = 0.0;
    for (let i = 0; i < x.length; i++) {
      maxErr = Math.max(maxErr, Math.abs(y[i] - direct[i]));
    }
    assert.ok(maxErr < 1.0e-10);
    conv.setWetDry(0.5);
    assert.equal(conv.config().wetDry, 0.5);
    conv.reset();
    assert.ok(conv.clone().equals(conv));

    const convZero = new ConvolutionReverb(48_000.0, 2, [[0.0, 0.0]], {
      blockSize: 64,
      wetDry: 0.5,
      irGainNorm: true,
    });
    assert.equal(convZero.irScale(0), 0.0);
    convZero.processBlock([new Float64Array(0), new Float64Array(0)]);

    assert.deepEqual(SUPPORTED_DITHER_BIT_DEPTHS, [16, 24]);
    for (const bits of SUPPORTED_DITHER_BIT_DEPTHS) {
      for (const mode of [
        DitherMode.NONE,
        DitherMode.TPDF,
        DitherMode.NOISE_SHAPED,
      ]) {
        const dp = new DitherProcessor(2, {
          bitDepth: bits,
          mode,
          noiseShapingGain: 0.5,
          seed: DEFAULT_DITHER_SEED,
        });
        assert.equal(dp.channels(), 2);
        assert.ok(
          Math.abs(dp.lsbStep() - 1.0 / Number(1 << (bits - 1))) < 1.0e-15,
        );
        const lD = makeSine(1_000.0, 48_000.0, 256, 0.5);
        const rD = makeSine(1_000.0, 48_000.0, 256, -0.5);
        dp.processBlock([lD, rD]);
        for (let i = 0; i < 256; i++) {
          assert.ok(Math.abs(lD[i]) <= 1.0);
        }
        dp.reset();
        assert.deepEqual(dp.clone().config(), dp.config());
      }
    }

    // Misc math & biquad helpers
    assert.ok(Math.abs(dbToLinear(0.0) - 1.0) < 1.0e-12);
    assert.equal(linearToDbFloored(0.0), -144.0);
    assert.equal(msToSamples("hold_ms", 0.0, 100.0, 48_000.0), 0);
    assert.equal(msToSamples("hold_ms", 10.0, 100.0, 48_000.0), 480);
    assert.equal(canonicalizeScalar("x", -0.0), 0.0);
    const wbCopy = new WorkBudget(500).clone();
    assert.equal(wbCopy.remaining(), 500);
    assert.equal(wbCopy.limit(), 500);
    const unitBiquad = finalizeBiquad(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    const st = new BiquadState();
    assert.equal(st.process(unitBiquad, 0.5), 0.5);
    assert.equal(new DitherConfig({ seed: 42 }).seed, 42n);
  });
});
