import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { parseWarrant } from "@coding-adventures/test-bootstrap";
import {
  CheckedOverflowError,
  Compressor,
  DetectionMode,
  EqBandType,
  EqDynamicsError,
  EqTopology,
  GateState,
  InvalidInputError,
  LimitExceededError,
  LookaheadLimiter,
  LoudnessMeter,
  MAX_BLOCK_FRAMES,
  MAX_CHANNELS,
  MAX_EQ_BANDS,
  MAX_EQ_GAIN_DB,
  MAX_KNEE_DB,
  MAX_LOOKAHEAD_MS,
  MAX_RATIO,
  MAX_SAMPLE_RATE_HZ,
  MAX_THRESHOLD_DB,
  MIN_KNEE_DB,
  MIN_LOUDNESS_SAMPLE_RATE_HZ,
  MIN_RATIO,
  MIN_THRESHOLD_DB,
  NoiseGate,
  NonFiniteInputError,
  NonFiniteOutputError,
  OutOfRangeError,
  ParametricEq,
  SUBNORMAL_THRESHOLD,
  ShapeMismatchError,
  UnstableFilterError,
  ZeroDimensionError,
  ZeroDivisionError,
  dbToLinear,
  defaultCompressorConfig,
  defaultEqBand,
  defaultLookaheadLimiterConfig,
  defaultNoiseGateConfig,
  flushDenormal,
  linearToDbFloored,
  measureTruePeak,
  msToSamples,
  safeFormatValue,
  safeText,
  softKneeGainReductionDb,
  validateFinite,
  validatePositiveNonzero,
  validateRange,
  verifyBiquadPoles,
  type EqBand,
} from "../src/index.js";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const NON_FINITES = [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY];

describe("Hostile Inputs & Zero-CVE Security Hardening (DAW05)", () => {
  it("CWE-20: rejects non-finite scalars across all processors and helpers", () => {
    for (const bad of NON_FINITES) {
      assert.throws(() => flushDenormal(bad), NonFiniteOutputError);
      assert.throws(() => dbToLinear(bad), NonFiniteInputError);
      assert.throws(() => new ParametricEq(bad, 2, []), (err) => err instanceof NonFiniteInputError && err.field === "sample_rate_hz");
      assert.throws(
        () => new ParametricEq(48_000, 1, [{ ...defaultEqBand(), freqHz: bad }]),
        (err) => err instanceof NonFiniteInputError && err.field === "freq_hz",
      );
      assert.throws(
        () => new ParametricEq(48_000, 1, [{ ...defaultEqBand(), q: bad }]),
        (err) => err instanceof NonFiniteInputError && err.field === "q",
      );
      assert.throws(
        () => new ParametricEq(48_000, 1, [{ ...defaultEqBand(), gainDb: bad }]),
        (err) => err instanceof NonFiniteInputError && err.field === "gain_db",
      );
      assert.throws(
        () => new Compressor(48_000, 2, { ...defaultCompressorConfig(), thresholdDb: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "threshold_db",
      );
      assert.throws(
        () => new Compressor(48_000, 2, { ...defaultCompressorConfig(), ratio: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "ratio",
      );
      assert.throws(
        () => new Compressor(48_000, 2, { ...defaultCompressorConfig(), lookaheadMs: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "lookahead_ms",
      );
      assert.throws(
        () => new LookaheadLimiter(48_000, 2, { ...defaultLookaheadLimiterConfig(), ceilingDb: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "ceiling_db",
      );
      assert.throws(
        () => new LookaheadLimiter(48_000, 2, { ...defaultLookaheadLimiterConfig(), lookaheadMs: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "lookahead_ms",
      );
      assert.throws(
        () => new NoiseGate(48_000, 2, { ...defaultNoiseGateConfig(), hysteresisDb: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "hysteresis_db",
      );
      assert.throws(
        () => new NoiseGate(48_000, 2, { ...defaultNoiseGateConfig(), floorDb: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "floor_db",
      );
      assert.throws(
        () => new LoudnessMeter(bad, 2),
        (err) => err instanceof NonFiniteInputError && err.field === "sample_rate_hz",
      );
      assert.throws(
        () => LoudnessMeter.withChannelWeights(48_000, [1.0, bad]),
        (err) => err instanceof NonFiniteInputError && err.field === "channel_weight",
      );
    }
  });

  it("CWE-369: rejects zero divisors and zero dimensions", () => {
    assert.throws(() => new ParametricEq(0.0, 2, []), (err) => err instanceof ZeroDivisionError && err.field === "sample_rate_hz");
    assert.throws(() => new ParametricEq(-0.0, 2, []), (err) => err instanceof ZeroDivisionError && err.field === "sample_rate_hz");
    assert.throws(() => new ParametricEq(48_000, 0, []), (err) => err instanceof ZeroDimensionError && err.field === "channels");
    assert.throws(
      () => new ParametricEq(48_000, 1, [{ ...defaultEqBand(), q: 0.0 }]),
      (err) => err instanceof ZeroDivisionError && err.field === "q",
    );
    assert.throws(
      () => new Compressor(48_000, 2, { ...defaultCompressorConfig(), ratio: 0.0 }),
      (err) => err instanceof ZeroDivisionError && err.field === "ratio",
    );
    assert.throws(
      () => new NoiseGate(48_000, 2, { ...defaultNoiseGateConfig(), ratio: 0.0 }),
      (err) => err instanceof ZeroDivisionError && err.field === "ratio",
    );
    assert.throws(() => new LoudnessMeter(0.0, 2), (err) => err instanceof ZeroDivisionError && err.field === "sample_rate_hz");
    assert.throws(() => new LoudnessMeter(48_000, 0), (err) => err instanceof ZeroDimensionError && err.field === "channels");
    assert.throws(() => measureTruePeak([]), (err) => err instanceof ZeroDimensionError && err.field === "channels");
  });

  it("CWE-20: rejects Nyquist violations, parameter bounds, and -5e-324 BEFORE FTZ flushing", () => {
    for (const badFreq of [0.0, -100.0, -5e-324, 0.495 * 48_000, 24_000, 48_000]) {
      assert.throws(
        () => new ParametricEq(48_000, 1, [{ ...defaultEqBand(), freqHz: badFreq }]),
        (err) => err instanceof OutOfRangeError && err.field === "freq_hz",
      );
    }
    for (const badGain of [MAX_EQ_GAIN_DB + 0.01, -MAX_EQ_GAIN_DB - 0.01]) {
      assert.throws(
        () => new ParametricEq(48_000, 1, [{ ...defaultEqBand(), gainDb: badGain }]),
        (err) => err instanceof OutOfRangeError && err.field === "gain_db",
      );
    }

    // Raw numeric bounds MUST be checked BEFORE FTZ flushing: -5e-324 rejected on [0.0, ...] and positive domains.
    const negSub = -5e-324;
    assert.throws(() => new Compressor(48_000, 1, { ...defaultCompressorConfig(), kneeDb: negSub }), OutOfRangeError);
    assert.throws(() => new Compressor(48_000, 1, { ...defaultCompressorConfig(), attackMs: negSub }), OutOfRangeError);
    assert.throws(() => new Compressor(48_000, 1, { ...defaultCompressorConfig(), releaseMs: negSub }), OutOfRangeError);
    assert.throws(() => new Compressor(48_000, 1, { ...defaultCompressorConfig(), lookaheadMs: negSub }), OutOfRangeError);
    assert.throws(() => new Compressor(48_000, 1, { ...defaultCompressorConfig(), rmsWindowMs: negSub }), OutOfRangeError);
    assert.throws(() => new Compressor(48_000, 1, { ...defaultCompressorConfig(), ratio: negSub }), OutOfRangeError);
    assert.throws(() => new LookaheadLimiter(48_000, 1, { ...defaultLookaheadLimiterConfig(), lookaheadMs: negSub }), OutOfRangeError);
    assert.throws(() => new LookaheadLimiter(48_000, 1, { ...defaultLookaheadLimiterConfig(), releaseMs: negSub }), OutOfRangeError);
    assert.throws(() => new NoiseGate(48_000, 1, { ...defaultNoiseGateConfig(), hysteresisDb: negSub }), OutOfRangeError);
    assert.throws(() => new NoiseGate(48_000, 1, { ...defaultNoiseGateConfig(), holdMs: negSub }), OutOfRangeError);
    assert.throws(() => LoudnessMeter.withChannelWeights(48_000, [1.0, negSub]), OutOfRangeError);

    // Positive +5e-324 on [0.0, ...] passes raw check and canonicalizes to +0.0.
    const compPosSub = new Compressor(48_000, 1, { ...defaultCompressorConfig(), kneeDb: 5e-324 });
    assert.ok(Object.is(compPosSub.config.kneeDb, 0.0));

    // Upper bounds
    assert.throws(() => new Compressor(48_000, 1, { ...defaultCompressorConfig(), ratio: 0.99 }), OutOfRangeError);
    assert.throws(() => new Compressor(48_000, 1, { ...defaultCompressorConfig(), ratio: MAX_RATIO + 0.1 }), OutOfRangeError);
    assert.throws(() => new Compressor(48_000, 1, { ...defaultCompressorConfig(), kneeDb: MAX_KNEE_DB + 0.1 }), OutOfRangeError);
    assert.throws(() => new Compressor(48_000, 1, { ...defaultCompressorConfig(), lookaheadMs: MAX_LOOKAHEAD_MS + 0.01 }), OutOfRangeError);
    assert.throws(() => new LookaheadLimiter(48_000, 1, { ...defaultLookaheadLimiterConfig(), lookaheadMs: MAX_LOOKAHEAD_MS + 0.01 }), OutOfRangeError);
    assert.throws(() => new LookaheadLimiter(48_000, 1, { ...defaultLookaheadLimiterConfig(), ceilingDb: 0.01 }), OutOfRangeError);
    assert.throws(() => new LoudnessMeter(MIN_LOUDNESS_SAMPLE_RATE_HZ - 1.0, 2), OutOfRangeError);
    assert.throws(() => new ParametricEq(MAX_SAMPLE_RATE_HZ + 1.0, 1, []), OutOfRangeError);
    assert.throws(() => dbToLinear(10_000), OutOfRangeError);
    assert.throws(() => verifyBiquadPoles(0.0, 1.0), UnstableFilterError);
    assert.throws(() => verifyBiquadPoles(2.0, 0.5), UnstableFilterError);
  });

  it("CWE-400: enforces resource caps across all processors", () => {
    assert.throws(() => new ParametricEq(48_000, MAX_CHANNELS + 1, []), (err) => err instanceof LimitExceededError && err.limit === "MAX_CHANNELS");
    const nineBands = Array.from({ length: MAX_EQ_BANDS + 1 }, () => defaultEqBand());
    assert.throws(() => new ParametricEq(48_000, 1, nineBands), (err) => err instanceof LimitExceededError && err.limit === "MAX_EQ_BANDS");
    assert.throws(() => new Compressor(48_000, MAX_CHANNELS + 1, defaultCompressorConfig()), LimitExceededError);
    assert.throws(() => new LookaheadLimiter(48_000, MAX_CHANNELS + 1, defaultLookaheadLimiterConfig()), LimitExceededError);
    assert.throws(() => new NoiseGate(48_000, MAX_CHANNELS + 1, defaultNoiseGateConfig()), LimitExceededError);
    assert.throws(() => new LoudnessMeter(48_000, MAX_CHANNELS + 1), LimitExceededError);

    const eq = new ParametricEq(48_000, 1, [defaultEqBand()]);
    const huge = new Float64Array(MAX_BLOCK_FRAMES + 1);
    assert.throws(() => eq.processBlock([huge]), (err) => err instanceof LimitExceededError && err.limit === "MAX_BLOCK_FRAMES");
    assert.throws(() => eq.setBands(nineBands), LimitExceededError);
  });

  it("Float64Array validation, aliasing checks, DataView/Symbol/Object.create(null)/CWE-1321/safeInteger", () => {
    const eq = new ParametricEq(48_000, 2, [defaultEqBand()]);
    const comp = new Compressor(48_000, 2, defaultCompressorConfig());
    const lim = new LookaheadLimiter(48_000, 2, defaultLookaheadLimiterConfig());
    const gate = new NoiseGate(48_000, 2, defaultNoiseGateConfig());
    const meter = new LoudnessMeter(48_000, 2);

    // Reject null, undefined, plain arrays, Float32Array, BigInt64Array, DataView
    const dv = new DataView(new ArrayBuffer(32));
    const f32 = new Float32Array(4);
    const bi64 = new BigInt64Array(4);
    const plain = [0, 0, 0, 0];
    for (const badBuf of [null, undefined, dv, f32, bi64, plain]) {
      assert.throws(() => eq.processBlock([badBuf as unknown as Float64Array, new Float64Array(4)]), InvalidInputError);
      assert.throws(() => comp.processBlock([badBuf as unknown as Float64Array, new Float64Array(4)]), InvalidInputError);
      assert.throws(() => lim.processBlock([badBuf as unknown as Float64Array, new Float64Array(4)]), InvalidInputError);
      assert.throws(() => gate.processBlock([badBuf as unknown as Float64Array, new Float64Array(4)]), InvalidInputError);
      assert.throws(() => meter.processBlock([badBuf as unknown as Float64Array, new Float64Array(4)]), InvalidInputError);
    }
    assert.throws(() => eq.processBlock(null as unknown as Float64Array[]), InvalidInputError);
    assert.throws(() => eq.processBlock(dv as unknown as Float64Array[]), InvalidInputError);

    // Reject aliased channels and overlapping ArrayBuffer views across ALL processors including LoudnessMeter
    const shared = new Float64Array(16);
    assert.throws(() => eq.processBlock([shared, shared]), ShapeMismatchError);
    assert.throws(() => comp.processBlock([shared.subarray(0, 8), shared.subarray(4, 12)]), ShapeMismatchError);
    assert.throws(() => lim.processBlock([shared, shared]), ShapeMismatchError);
    assert.throws(() => gate.processBlock([shared, shared]), ShapeMismatchError);
    assert.throws(() => meter.processBlock([shared, shared]), ShapeMismatchError);
    assert.throws(() => meter.processBlock([shared.subarray(0, 8), shared.subarray(4, 12)]), ShapeMismatchError);

    // Non-overlapping subarray views on the same ArrayBuffer are valid planar channels
    eq.processBlock([shared.subarray(0, 8), shared.subarray(8, 16)]);
    meter.processBlock([shared.subarray(0, 8), shared.subarray(8, 16)]);

    // Reject sidechain aliasing against mutable audio channels
    const l = new Float64Array(8);
    const r = new Float64Array(8);
    assert.throws(() => comp.processBlock([l, r], [l]), ShapeMismatchError);
    assert.throws(() => gate.processBlockWithSidechain([l, r], [r.subarray(0, 8)]), ShapeMismatchError);

    // Zero-frame aliased channels are permitted (frames === 0), and measureTruePeak accepts dual-mono
    meter.processBlock([new Float64Array(0), new Float64Array(0)]);
    measureTruePeak([l, l]);

    // Number.isSafeInteger checks
    assert.throws(() => new ParametricEq(48_000, 1e100, []), EqDynamicsError);
    assert.throws(() => new ParametricEq(48_000, 1.5, []), EqDynamicsError);
    assert.throws(() => new ParametricEq(48_000, Number.MAX_SAFE_INTEGER + 1, []), EqDynamicsError);
    assert.throws(() => eq.processSample(1.5, 0.0), ShapeMismatchError);
    assert.throws(() => eq.setBand(1.5, defaultEqBand()), OutOfRangeError);
    assert.throws(() => eq.setBand(5, defaultEqBand()), OutOfRangeError);

    // Symbol, Object.create(null), throwing toString, long strings must never throw uncaught TypeError
    const sym = Symbol("hostile");
    const nullProto = Object.create(null);
    const throwingObj = {
      toString() {
        throw new Error("boom");
      },
    };
    assert.equal(safeFormatValue(null), "null");
    assert.equal(safeFormatValue(undefined), "undefined");
    assert.equal(safeFormatValue(123n), "123");
    assert.ok(safeFormatValue("x".repeat(200)).endsWith("..."));
    assert.ok(safeFormatValue({ toString: () => "y".repeat(200) }).endsWith("..."));
    for (const hostile of [sym, nullProto, throwingObj]) {
      assert.equal(typeof safeFormatValue(hostile), "string");
      assert.throws(() => new ParametricEq(hostile as number, 1, []), EqDynamicsError);
      assert.throws(() => new ParametricEq(48_000, hostile as number, []), EqDynamicsError);
      assert.throws(() => new ParametricEq(48_000, 1, [hostile as EqBand]), InvalidInputError);
      assert.throws(() => new Compressor(48_000, 1, hostile as ReturnType<typeof defaultCompressorConfig>), InvalidInputError);
    }

    // Invalid band arrays, invalid enum values, invalid boolean flags, shape mismatches
    assert.throws(() => new ParametricEq(48_000, 1, "bad" as unknown as EqBand[]), InvalidInputError);
    assert.throws(() => eq.setBands("bad" as unknown as EqBand[]), InvalidInputError);
    assert.throws(
      () => new ParametricEq(48_000, 1, [{ ...defaultEqBand(), enabled: "yes" as unknown as boolean }]),
      InvalidInputError,
    );
    assert.throws(
      () => new ParametricEq(48_000, 1, [{ ...defaultEqBand(), bandType: "BadType" as EqBandType }]),
      InvalidInputError,
    );
    assert.throws(
      () => new ParametricEq(48_000, 1, [{ ...defaultEqBand(), topology: "BadTopo" as EqTopology }]),
      InvalidInputError,
    );
    assert.throws(
      () => new Compressor(48_000, 1, { ...defaultCompressorConfig(), mode: "BadMode" as DetectionMode }),
      InvalidInputError,
    );
    assert.throws(() => eq.processBlock([new Float64Array(4)]), ShapeMismatchError);
    assert.throws(() => eq.processBlock([new Float64Array(4), new Float64Array(3)]), ShapeMismatchError);
    assert.throws(() => comp.processBlock([l, r], "bad" as unknown as Float64Array[]), InvalidInputError);
    assert.throws(() => comp.processBlock([l, r], []), ShapeMismatchError);
    assert.throws(() => comp.processBlock([l, r], [new Float64Array(4)]), ShapeMismatchError);
    assert.throws(() => comp.processBlock([l, r], [new Float64Array([0, 0, 0, 0, 0, 0, 0, Number.NaN])]), NonFiniteInputError);
    assert.throws(() => LoudnessMeter.withChannelWeights(48_000, "bad" as unknown as Float64Array), InvalidInputError);
    assert.throws(() => new LoudnessMeter(48_000, 2, "bad" as unknown as Float64Array), InvalidInputError);
    assert.throws(() => new LoudnessMeter(48_000, 2, [1.0]), InvalidInputError);
    assert.throws(() => new ParametricEq(48_000, -1, []), OutOfRangeError);

    // CWE-1321: prototype pollution resistance via JSON.parse payload
    const pollutedCfg = JSON.parse(
      '{"mode":"Peak","thresholdDb":-18,"ratio":4,"kneeDb":6,"attackMs":10,"releaseMs":100,"makeupDb":0,"lookaheadMs":0,"rmsWindowMs":10,"linkChannels":true,"__proto__":{"pollutedDaw":true}}',
    );
    const cPolluted = new Compressor(48_000, 1, pollutedCfg);
    assert.equal(cPolluted.config.ratio, 4);
    assert.equal(({} as { pollutedDaw?: boolean }).pollutedDaw, undefined);
  });

  it("CWE-20 / Atomicity: subnormals flush to +0.0 and mid-block errors roll back completely", () => {
    for (const sub of [1.0e-320, -1.0e-310, 5.0e-31, -0.0]) {
      const out = flushDenormal(sub);
      assert.equal(out, 0.0);
      assert.ok(Object.is(out, 0.0), "negative zero leaked");
    }
    assert.equal(flushDenormal(SUBNORMAL_THRESHOLD), SUBNORMAL_THRESHOLD);

    // 1. ParametricEq processBlock & processSample transactional rollback on Number.MAX_VALUE overflow
    const eq = new ParametricEq(48_000, 1, [
      {
        enabled: true,
        bandType: EqBandType.Peaking,
        topology: EqTopology.BiquadDf2t,
        freq_hz: 1_000.0,
        freqHz: 1_000.0,
        q: 1.0,
        gainDb: 6.0,
      } as EqBand,
      {
        enabled: true,
        bandType: EqBandType.Peaking,
        topology: EqTopology.ZdfSvf,
        freqHz: 2_000.0,
        q: 1.0,
        gainDb: 6.0,
      },
    ]);
    const eqOrig = eq.clone();
    const buf = new Float64Array([0.25, Number.MAX_VALUE]);
    assert.throws(() => eq.processBlock([buf]), NonFiniteOutputError);
    assert.equal(buf[0], 0.25);
    assert.equal(buf[1], Number.MAX_VALUE);
    assert.throws(() => eq.processSample(0, Number.MAX_VALUE), NonFiniteOutputError);
    // Subsequent valid block matches untouched clone
    const probeA = new Float64Array([0.1, 0.2, 0.3]);
    const probeB = new Float64Array([0.1, 0.2, 0.3]);
    eq.processBlock([probeA]);
    eqOrig.processBlock([probeB]);
    assert.deepEqual(probeA, probeB);

    // 2. Compressor transactional rollback on sidechain NaN and Number.MAX_VALUE makeup overflow
    const comp = new Compressor(48_000, 1, {
      ...defaultCompressorConfig(),
      thresholdDb: 24.0,
      ratio: 1.0,
      makeupDb: 6.0,
    });
    const compOrig = comp.clone();
    const cbuf = new Float64Array([0.25, Number.MAX_VALUE]);
    assert.throws(() => comp.processBlock([cbuf]), NonFiniteOutputError);
    assert.equal(cbuf[0], 0.25);
    const c1 = new Float64Array([0.25, 0.5]);
    const c2 = new Float64Array([0.25, 0.5]);
    assert.deepEqual(comp.processBlock([c1]), compOrig.processBlock([c2]));

    // 3. LoudnessMeter transactional rollback on K-weighting overflow and NaN
    const meter = new LoudnessMeter(48_000, 1);
    assert.throws(() => meter.processBlock([new Float64Array([0.25, Number.MAX_VALUE])]), NonFiniteOutputError);
    assert.throws(() => meter.processBlock([new Float64Array([0.25, Number.NaN])]), NonFiniteInputError);
    assert.equal(meter.snapshot().samplePeak, 0.0);
  });

  it("CWE-190: extreme finite samples (1e155, 1e250, MAX_VALUE) do not overflow RMS/Limiter/LUFS", () => {
    const comp = new Compressor(48_000, 2, {
      ...defaultCompressorConfig(),
      mode: DetectionMode.Rms,
      attackMs: 0.0,
      rmsWindowMs: 0.1,
    });
    const l = new Float64Array([1.0e155, -1.0e155, 1.0e155, 0.0]);
    const r = new Float64Array([-1.0e155, 1.0e155, 0.0, 1.0e155]);
    comp.processBlock([l, r]);
    assert.ok(l.every((s) => Number.isFinite(s)));
    assert.ok(r.every((s) => Number.isFinite(s)));

    const compHuge = new Compressor(48_000, 1, {
      ...defaultCompressorConfig(),
      mode: DetectionMode.Rms,
      thresholdDb: -20.0,
      ratio: 4.0,
      rmsWindowMs: 0.1,
    });
    const huge = new Float64Array([1.0e250]);
    const telHuge = compHuge.processBlock([huge]);
    assert.ok(telHuge.peakDetectorDb > 4_000.0);
    assert.ok(Number.isFinite(huge[0]));

    const recovery = new Float64Array(51_200).fill(1.0);
    compHuge.processBlock([recovery]);
    const tail = new Float64Array(256).fill(1.0);
    const telTail = compHuge.processBlock([tail]);
    assert.ok(Math.abs(telTail.peakDetectorDb) < 0.1);
    assert.ok(Math.abs(tail[255]) > 0.1);

    const lim = new LookaheadLimiter(48_000, 2, defaultLookaheadLimiterConfig());
    const ll = new Float64Array([0.25, Number.MAX_VALUE, Number.MAX_VALUE, 0.0, 0.0, 0.0]);
    const lr = new Float64Array([-0.25, Number.MAX_VALUE, -Number.MAX_VALUE, 0.0, 0.0, 0.0]);
    const telLim = lim.processBlock([ll, lr]);
    assert.ok(Number.isFinite(telLim.inputTruePeak));
    const postTp = measureTruePeak([ll, lr]);
    assert.ok(postTp <= lim.ceilingLinear + 1.0e-9);

    const meter = new LoudnessMeter(48_000, 1);
    const extreme = new Float64Array([0.5, 1.0e155, 1.0e250, -1.0e250]);
    const snap = meter.processBlock([extreme]);
    assert.ok(Number.isFinite(snap.rmsLinear) && snap.rmsLinear > 1.0e240);
    assert.ok(Number.isFinite(snap.truePeak));
  });

  it("Regression: LoudnessMeter pure sine true-peak matches measureTruePeak and > +30 LUFS gating", () => {
    const sr = 48_000.0;
    const sine = new Float64Array(4_800);
    for (let n = 0; n < 4_800; n++) {
      sine[n] = Math.sin((2.0 * Math.PI * 100.0 * n) / sr);
    }
    const expectedTp = measureTruePeak([sine]);
    assert.ok(Math.abs(expectedTp - 1.0) < 1.0e-6);

    const whole = new LoudnessMeter(sr, 1);
    const snapWhole = whole.processBlock([sine]);
    assert.ok(Math.abs(snapWhole.truePeak - expectedTp) <= 1.0e-12);

    const chunked = new LoudnessMeter(sr, 1);
    for (let i = 0; i < sine.length; i += 137) {
      chunked.processBlock([sine.subarray(i, Math.min(i + 137, sine.length))]);
    }
    const snapChunked = chunked.snapshot();
    assert.ok(Math.abs(snapChunked.truePeak - snapWhole.truePeak) <= 1.0e-12);

    const loudL = new Float64Array(48_000);
    for (let n = 0; n < 48_000; n++) {
      loudL[n] = 40.0 * Math.sin((2.0 * Math.PI * 997.0 * n) / sr);
    }
    const loudR = new Float64Array(loudL);
    const loudMeter = new LoudnessMeter(sr, 2);
    const loudSnap = loudMeter.processBlock([loudL, loudR]);
    assert.ok(Math.abs(loudSnap.integratedLufs - loudSnap.momentaryLufs) < 0.1);
    assert.ok(loudSnap.integratedLufs > 30.0);
  });

  it("Round-1 Zero-CVE A1: ES2022 #private runtime encapsulation & frozen telemetry/enums", () => {
    const eq = new ParametricEq(48_000, 2, [defaultEqBand()]);
    const comp = new Compressor(48_000, 2, defaultCompressorConfig());
    const lim = new LookaheadLimiter(48_000, 2, defaultLookaheadLimiterConfig());
    const gate = new NoiseGate(48_000, 2, defaultNoiseGateConfig());
    const meter = new LoudnessMeter(48_000, 2);

    // No internal helper methods on prototypes
    const compProto = Compressor.prototype as unknown as Record<string, unknown>;
    assert.equal(compProto.pushPopDelay, undefined);
    assert.equal(compProto.processBlockStaged, undefined);
    const limProto = LookaheadLimiter.prototype as unknown as Record<string, unknown>;
    assert.equal(limProto.processBlockStaged, undefined);
    const gateProto = NoiseGate.prototype as unknown as Record<string, unknown>;
    assert.equal(gateProto.processBlockStaged, undefined);
    assert.equal(gateProto.stepDetector, undefined);
    const meterProto = LoudnessMeter.prototype as unknown as Record<string, unknown>;
    assert.equal(meterProto.processBlockStaged, undefined);
    assert.equal(meterProto.commitHop, undefined);
    assert.equal(meterProto.completedWindowMean, undefined);
    assert.equal(meterProto.windowMeanPower, undefined);
    assert.equal(meterProto.computeIntegratedLufs, undefined);

    // No writable/enumerable internal fields exposed on instances
    for (const inst of [eq, comp, lim, gate, meter]) {
      assert.deepEqual(Object.keys(inst), []);
      assert.deepEqual(Object.getOwnPropertyNames(inst), []);
    }

    // Exported enum namespaces & returned telemetry/snapshot structs are frozen
    assert.ok(Object.isFrozen(EqBandType));
    assert.ok(Object.isFrozen(EqTopology));
    assert.ok(Object.isFrozen(DetectionMode));
    assert.ok(Object.isFrozen(GateState));

    const ch0 = new Float64Array([0.25, -0.25, 0.5, -0.5]);
    const ch1 = new Float64Array([-0.25, 0.25, -0.5, 0.5]);
    const compTel = comp.processBlock([new Float64Array(ch0), new Float64Array(ch1)]);
    const limTel = lim.processBlock([new Float64Array(ch0), new Float64Array(ch1)]);
    const gateTel = gate.processBlock([new Float64Array(ch0), new Float64Array(ch1)]);
    const meterSnap = meter.processBlock([ch0, ch1]);
    assert.ok(Object.isFrozen(compTel));
    assert.ok(Object.isFrozen(limTel));
    assert.ok(Object.isFrozen(gateTel));
    assert.ok(Object.isFrozen(meterSnap));
  });

  it("Round-1 Zero-CVE A2: CWE-1321 Object.prototype pollution fails closed on empty/sparse configs", () => {
    const pollutedKeys = [
      "mode",
      "thresholdDb",
      "ratio",
      "kneeDb",
      "attackMs",
      "releaseMs",
      "makeupDb",
      "lookaheadMs",
      "rmsWindowMs",
      "linkChannels",
      "holdMs",
      "floorDb",
      "hysteresisDb",
      "ceilingDb",
      "enabled",
      "bandType",
      "topology",
      "freqHz",
      "q",
      "gainDb",
      "0",
    ];
    const proto = Object.prototype as Record<string, unknown>;
    try {
      proto.mode = DetectionMode.Peak;
      proto.thresholdDb = -18.0;
      proto.ratio = 4.0;
      proto.kneeDb = 6.0;
      proto.attackMs = 10.0;
      proto.releaseMs = 100.0;
      proto.makeupDb = 0.0;
      proto.lookaheadMs = 5.0;
      proto.rmsWindowMs = 10.0;
      proto.linkChannels = true;
      proto.holdMs = 50.0;
      proto.floorDb = -80.0;
      proto.hysteresisDb = 4.0;
      proto.ceilingDb = -1.0;
      proto.enabled = true;
      proto.bandType = EqBandType.Peaking;
      proto.topology = EqTopology.ZdfSvf;
      proto.freqHz = 1000.0;
      proto.q = 1.0;
      proto.gainDb = 0.0;
      proto["0"] = defaultEqBand();

      assert.throws(() => new Compressor(48_000, 2, {} as ReturnType<typeof defaultCompressorConfig>), InvalidInputError);
      assert.throws(() => new NoiseGate(48_000, 2, {} as ReturnType<typeof defaultNoiseGateConfig>), InvalidInputError);
      assert.throws(() => new LookaheadLimiter(48_000, 2, {} as ReturnType<typeof defaultLookaheadLimiterConfig>), InvalidInputError);
      assert.throws(() => new ParametricEq(48_000, 2, [{} as EqBand]), InvalidInputError);
      // Sparse array must not inherit Object.prototype["0"]
      const sparseBands = new Array(1) as EqBand[];
      assert.throws(() => new ParametricEq(48_000, 2, sparseBands), InvalidInputError);
    } finally {
      for (const k of pollutedKeys) {
        delete proto[k];
      }
    }
  });

  it("Round-1 Zero-CVE A3: safeText error constructors & prototype-spoofed Float64Array rejection", () => {
    const sym = Symbol("hostile_sym");
    const nullProto = Object.create(null);
    const throwingObj = {
      toString() {
        throw new Error("boom");
      },
    };
    assert.equal(safeText("ok"), "ok");
    assert.equal(safeText(sym), "Symbol(hostile_sym)");
    assert.equal(safeText(null), "null");

    for (const bad of [sym, null, nullProto, throwingObj] as unknown[]) {
      const e0 = new EqDynamicsError(bad as string, bad as string);
      assert.equal(typeof e0.variant, "string");
      assert.equal(typeof e0.message, "string");
      const e1 = new NonFiniteInputError(bad as string);
      assert.equal(typeof e1.field, "string");
      const e2 = new OutOfRangeError(bad as string, bad as string);
      assert.equal(typeof e2.field, "string");
      assert.equal(typeof e2.detail, "string");
      const e3 = new ZeroDivisionError(bad as string);
      assert.equal(typeof e3.field, "string");
      const e4 = new ZeroDimensionError(bad as string);
      assert.equal(typeof e4.field, "string");
      const e5 = new LimitExceededError(bad as string, bad as number, bad as number);
      assert.equal(typeof e5.limit, "string");
      const e6 = new CheckedOverflowError(bad as string);
      assert.equal(typeof e6.field, "string");
      const e7 = new UnstableFilterError(bad as string);
      assert.equal(typeof e7.detail, "string");
      const e8 = new ShapeMismatchError(bad as string);
      assert.equal(typeof e8.detail, "string");
      const e9 = new InvalidInputError(bad as string);
      assert.equal(typeof e9.message, "string");

      assert.throws(() => validateFinite(bad as string, "bad"), InvalidInputError);
      assert.throws(() => validateRange(bad as string, Number.NaN, 0, 1), NonFiniteInputError);
      assert.throws(() => validatePositiveNonzero(bad as string, 0, 1, 2), ZeroDivisionError);
    }

    // Prototype-spoofed Float64Array (both [] and Uint8Array with Float64Array.prototype)
    const spoofedArray = Object.setPrototypeOf([0, 0, 0, 0], Float64Array.prototype) as unknown as Float64Array;
    const spoofedU8 = Object.setPrototypeOf(new Uint8Array(32), Float64Array.prototype) as unknown as Float64Array;
    const eq = new ParametricEq(48_000, 1, [defaultEqBand()]);
    const comp = new Compressor(48_000, 1, defaultCompressorConfig());
    const lim = new LookaheadLimiter(48_000, 1, defaultLookaheadLimiterConfig());
    const gate = new NoiseGate(48_000, 1, defaultNoiseGateConfig());
    const meter = new LoudnessMeter(48_000, 1);

    for (const spoofed of [spoofedArray, spoofedU8]) {
      assert.throws(() => eq.processBlock([spoofed]), InvalidInputError);
      assert.throws(() => comp.processBlock([spoofed]), InvalidInputError);
      assert.throws(() => comp.processBlock([new Float64Array(4)], [spoofed]), InvalidInputError);
      assert.throws(() => lim.processBlock([spoofed]), InvalidInputError);
      assert.throws(() => gate.processBlock([spoofed]), InvalidInputError);
      assert.throws(() => meter.processBlock([spoofed]), InvalidInputError);
      assert.throws(() => new LoudnessMeter(48_000, 1, spoofed), InvalidInputError);
      assert.throws(() => LoudnessMeter.withChannelWeights(48_000, spoofed), InvalidInputError);
    }
  });

  it("Round-1 Zero-CVE B5: NaN/inverted bounds, linearToDbFloored, softKneeGainReductionDb", () => {
    // validateRange / validatePositiveNonzero / msToSamples with NaN, Infinity, inverted, negative bounds
    for (const badBound of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY]) {
      assert.throws(() => validateRange("x", 0.5, badBound, 1.0), NonFiniteInputError);
      assert.throws(() => validateRange("x", 0.5, 0.0, badBound), NonFiniteInputError);
      assert.throws(() => validateRange("x", 0.5, badBound, badBound), NonFiniteInputError);
      assert.throws(() => validatePositiveNonzero("x", 0.5, badBound, 1.0), NonFiniteInputError);
      assert.throws(() => validatePositiveNonzero("x", 0.5, 0.1, badBound), NonFiniteInputError);
      assert.throws(() => msToSamples("x", 1.0, badBound, 48_000), NonFiniteInputError);
    }
    assert.throws(() => validateRange("x", 0.5, 2.0, 1.0), OutOfRangeError);
    assert.throws(() => validatePositiveNonzero("x", 0.5, 2.0, 1.0), OutOfRangeError);
    assert.throws(() => msToSamples("x", 0.0, -1.0, 48_000), OutOfRangeError);
    assert.throws(() => validateRange("x", 0.5, "bad" as unknown as number, 1.0), InvalidInputError);

    // linearToDbFloored validation
    assert.throws(() => linearToDbFloored(0.0, "bad" as unknown as number), InvalidInputError);
    assert.throws(() => linearToDbFloored("bad" as unknown as number, -144.0), InvalidInputError);
    for (const bad of NON_FINITES) {
      assert.throws(() => linearToDbFloored(bad, -144.0), NonFiniteInputError);
      assert.throws(() => linearToDbFloored(0.5, bad), NonFiniteInputError);
    }
    assert.throws(() => linearToDbFloored(-1.0, -144.0), OutOfRangeError);
    assert.throws(() => linearToDbFloored(-5e-324, -144.0), OutOfRangeError);
    assert.ok(Object.is(linearToDbFloored(0.0, -0.0), 0.0));

    // softKneeGainReductionDb entry validation
    assert.throws(() => softKneeGainReductionDb(0.0, "bad" as unknown as number, 4.0, 6.0), InvalidInputError);
    assert.throws(() => softKneeGainReductionDb("bad" as unknown as number, -18.0, 4.0, 6.0), InvalidInputError);
    assert.throws(() => softKneeGainReductionDb(0.0, -18.0, 0.0, 6.0), ZeroDivisionError);
    assert.throws(() => softKneeGainReductionDb(0.0, -18.0, 4.0, Number.NaN), NonFiniteInputError);
    assert.throws(() => softKneeGainReductionDb(-0.1, -18.0, 4.0, 6.0), OutOfRangeError);
    assert.throws(() => softKneeGainReductionDb(-5e-324, -18.0, 4.0, 6.0), OutOfRangeError);
    assert.throws(() => softKneeGainReductionDb(0.5, MIN_THRESHOLD_DB - 1.0, 4.0, 6.0), OutOfRangeError);
    assert.throws(() => softKneeGainReductionDb(0.5, MAX_THRESHOLD_DB + 1.0, 4.0, 6.0), OutOfRangeError);
    assert.throws(() => softKneeGainReductionDb(0.5, -18.0, MIN_RATIO - 0.1, 6.0), OutOfRangeError);
    assert.throws(() => softKneeGainReductionDb(0.5, -18.0, MAX_RATIO + 1.0, 6.0), OutOfRangeError);
    assert.throws(() => softKneeGainReductionDb(0.5, -18.0, 4.0, MIN_KNEE_DB - 0.1), OutOfRangeError);
    assert.throws(() => softKneeGainReductionDb(0.5, -18.0, 4.0, MAX_KNEE_DB + 0.1), OutOfRangeError);
  });

  it("Package invariants: pure capabilities, zero Node/regex/recursion in src, valid warrant", () => {
    const pkgRoot = path.resolve(__dirname, "../..");
    const capJson = JSON.parse(fs.readFileSync(path.join(pkgRoot, "required_capabilities.json"), "utf-8"));
    assert.equal(capJson.package, "typescript/daw-eq-dynamics");
    assert.deepEqual(capJson.capabilities, []);

    const pkgJson = JSON.parse(fs.readFileSync(path.join(pkgRoot, "package.json"), "utf-8"));
    assert.deepEqual(pkgJson.dependencies, {});

    const srcDir = path.join(pkgRoot, "src");
    const files = fs.readdirSync(srcDir).filter((f) => f.endsWith(".ts"));
    for (const f of files) {
      const code = fs.readFileSync(path.join(srcDir, f), "utf-8");
      assert.ok(!code.includes("node:"));
      assert.ok(!code.includes("eval("));
      assert.ok(!code.includes("Function("));
      assert.ok(!code.includes("RegExp"));
      assert.ok(!code.includes("\r\n"), `${f} must use LF line endings`);
    }

    const warrantSource = fs.readFileSync(path.join(pkgRoot, "daw-eq-dynamics.warrant"), "utf-8");
    const parsed = parseWarrant(warrantSource);
    assert.equal(parsed.name, "daw_eq_dynamics");
    assert.ok(parsed.operations.size > 0);
  });
});
