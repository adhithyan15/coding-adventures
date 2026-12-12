import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { parseWarrant } from "@coding-adventures/test-bootstrap";
import {
  BidirectionalWaveguide,
  CheckedOverflowError,
  FractionalDelayMode,
  GrainInterpolation,
  GrainWindow,
  GranularSynth,
  InvalidInputError,
  KarplusStrongString,
  LimitExceededError,
  MAX_BLOCK_FRAMES,
  MAX_BRIDGE_GAIN,
  MAX_DECAY_SECONDS,
  MAX_GLIDE_MS,
  MAX_GRAINS,
  MAX_GRAIN_DENSITY_HZ,
  MAX_GRAIN_DURATION_MS,
  MAX_MODES,
  MAX_PITCH_RATIO,
  MAX_SAMPLE_RATE_HZ,
  MAX_SOURCE_SAMPLES,
  MAX_STRING_DELAY_SAMPLES,
  MIN_SAMPLE_RATE_HZ,
  ModalResonator,
  NYQUIST_GUARD_RATIO,
  NonFiniteInputError,
  NonFiniteOutputError,
  OutOfRangeError,
  SUBNORMAL_THRESHOLD,
  ShapeMismatchError,
  SynthError,
  ZeroDimensionError,
  ZeroDivisionError,
  defaultBidirectionalWaveguideConfig,
  defaultGranularConfig,
  defaultKarplusStrongConfig,
  defaultModalMode,
  evalGrainWindow,
  flushDenormal,
  msToSamplesChecked,
  safeFormatValue,
  safeText,
  validateFinite,
  validateGrainWindow,
  validateNyquistFreq,
  validatePositiveBounded,
  validateRange,
  type BidirectionalWaveguideConfig,
  type GranularConfig,
  type KarplusStrongConfig,
  type ModalMode,
} from "../src/index.js";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const NON_FINITES = [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY];

function assertHygienic(v: number): void {
  assert.ok(Number.isFinite(v), `non-finite output ${v}`);
  assert.ok(v === 0.0 || Math.abs(v) >= SUBNORMAL_THRESHOLD, `subnormal output ${v}`);
  assert.ok(!Object.is(v, -0.0), "negative zero emitted");
}

function dftMag(sig: Float64Array, freq: number, sr: number): number {
  let re = 0.0;
  let im = 0.0;
  for (let n = 0; n < sig.length; n++) {
    const ang = (2.0 * Math.PI * freq * n) / sr;
    re += sig[n] * Math.cos(ang);
    im -= sig[n] * Math.sin(ang);
  }
  return Math.hypot(re, im);
}

describe("Hostile Inputs & Zero-CVE Security Hardening (SYN03)", () => {
  it("CWE-20: rejects non-finite scalars across all processors and helpers", () => {
    const validSrc = new Float64Array([0.1, -0.2, 0.3, -0.4]);
    for (const bad of NON_FINITES) {
      assert.throws(() => flushDenormal(bad), NonFiniteOutputError);
      assert.throws(
        () => msToSamplesChecked("dur", bad, 48_000.0, 1024),
        (err) => err instanceof NonFiniteInputError && err.field === "dur",
      );
      assert.throws(
        () => new KarplusStrongString(bad, defaultKarplusStrongConfig()),
        (err) => err instanceof NonFiniteInputError && err.field === "sample_rate_hz",
      );
      assert.throws(
        () => new KarplusStrongString(48_000.0, { ...defaultKarplusStrongConfig(), frequencyHz: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "frequency_hz",
      );
      assert.throws(
        () => new KarplusStrongString(48_000.0, { ...defaultKarplusStrongConfig(), dampingGain: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "damping_gain",
      );
      assert.throws(
        () =>
          new BidirectionalWaveguide(48_000.0, {
            ...defaultBidirectionalWaveguideConfig(),
            bridgeDampingGain: bad,
          }),
        (err) => err instanceof NonFiniteInputError && err.field === "bridge_damping_gain",
      );
      assert.throws(
        () => new ModalResonator(48_000.0, [{ ...defaultModalMode(), freqHz: bad }]),
        (err) => err instanceof NonFiniteInputError && err.field === "freq_hz",
      );
      assert.throws(
        () => new ModalResonator(48_000.0, [{ ...defaultModalMode(), decaySeconds: bad }]),
        (err) => err instanceof NonFiniteInputError && err.field === "decay_seconds",
      );
      assert.throws(
        () => new GranularSynth(48_000.0, new Float64Array([bad, 0.0]), defaultGranularConfig()),
        (err) => err instanceof NonFiniteInputError && err.field === "source",
      );
      assert.throws(
        () =>
          new GranularSynth(48_000.0, validSrc, {
            ...defaultGranularConfig(),
            window: { kind: "Tukey", alpha: bad },
          }),
        (err) => err instanceof NonFiniteInputError && err.field === "tukey_alpha",
      );
      assert.throws(
        () =>
          new GranularSynth(48_000.0, validSrc, {
            ...defaultGranularConfig(),
            window: { kind: "Gaussian", sigma: bad },
          }),
        (err) => err instanceof NonFiniteInputError && err.field === "gaussian_sigma",
      );
    }
  });

  it("CWE-369: rejects zero divisors and zero dimensions", () => {
    assert.throws(
      () => new KarplusStrongString(0.0, defaultKarplusStrongConfig()),
      (err) => err instanceof ZeroDivisionError && err.field === "sample_rate_hz",
    );
    assert.throws(
      () => new KarplusStrongString(-0.0, defaultKarplusStrongConfig()),
      (err) => err instanceof ZeroDivisionError && err.field === "sample_rate_hz",
    );
    assert.throws(
      () => new KarplusStrongString(48_000.0, { ...defaultKarplusStrongConfig(), frequencyHz: 0.0 }),
      (err) => err instanceof ZeroDivisionError && err.field === "frequency_hz",
    );
    assert.throws(
      () =>
        new BidirectionalWaveguide(48_000.0, {
          ...defaultBidirectionalWaveguideConfig(),
          bridgeCutoffHz: 0.0,
        }),
      (err) => err instanceof ZeroDivisionError && err.field === "bridge_cutoff_hz",
    );
    assert.throws(
      () => new ModalResonator(48_000.0, []),
      (err) => err instanceof ZeroDimensionError && err.field === "modes",
    );
    assert.throws(
      () => new ModalResonator(48_000.0, [{ ...defaultModalMode(), freqHz: 0.0 }]),
      (err) => err instanceof ZeroDivisionError && err.field === "freq_hz",
    );
    assert.throws(
      () => new ModalResonator(48_000.0, [{ ...defaultModalMode(), decaySeconds: 0.0 }]),
      (err) => err instanceof ZeroDivisionError && err.field === "decay_seconds",
    );
    assert.throws(
      () => new GranularSynth(48_000.0, new Float64Array(0), defaultGranularConfig()),
      (err) => err instanceof ZeroDimensionError && err.field === "source",
    );
    assert.throws(
      () =>
        new GranularSynth(48_000.0, new Float64Array([0.5]), {
          ...defaultGranularConfig(),
          maxGrains: 0,
        }),
      (err) => err instanceof ZeroDimensionError && err.field === "max_grains",
    );
    assert.throws(
      () =>
        new GranularSynth(48_000.0, new Float64Array([0.5]), {
          ...defaultGranularConfig(),
          grainDurationMs: 0.0,
        }),
      (err) => err instanceof ZeroDivisionError && err.field === "grain_duration_ms",
    );
    assert.throws(
      () =>
        new GranularSynth(48_000.0, new Float64Array([0.5]), {
          ...defaultGranularConfig(),
          pitchRatio: 0.0,
        }),
      (err) => err instanceof ZeroDivisionError && err.field === "pitch_ratio",
    );
    assert.throws(
      () =>
        new GranularSynth(48_000.0, new Float64Array([0.5]), {
          ...defaultGranularConfig(),
          window: { kind: "Gaussian", sigma: 0.0 },
        }),
      (err) => err instanceof ZeroDivisionError && err.field === "gaussian_sigma",
    );
  });

  it("CWE-400: enforces resource caps, Nyquist guard, and bridge stability", () => {
    assert.throws(
      () => new KarplusStrongString(MAX_SAMPLE_RATE_HZ + 1.0, defaultKarplusStrongConfig()),
      (err) => err instanceof OutOfRangeError && err.field === "sample_rate_hz",
    );
    assert.throws(
      () =>
        new KarplusStrongString(48_000.0, {
          ...defaultKarplusStrongConfig(),
          frequencyHz: 48_000.0 * NYQUIST_GUARD_RATIO,
        }),
      (err) => err instanceof OutOfRangeError && err.field === "frequency_hz",
    );
    assert.throws(
      () =>
        new KarplusStrongString(48_000.0, {
          ...defaultKarplusStrongConfig(),
          frequencyHz: 220.0,
          minFrequencyHz: 330.0,
        }),
      (err) => err instanceof OutOfRangeError && err.field === "min_frequency_hz",
    );
    assert.throws(
      () =>
        new KarplusStrongString(48_000.0, {
          ...defaultKarplusStrongConfig(),
          frequencyHz: 100.0,
          minFrequencyHz: 48_000.0 / (MAX_STRING_DELAY_SAMPLES + 10_000),
        }),
      OutOfRangeError,
    );

    for (const unity of [1.0, -1.0, MAX_BRIDGE_GAIN + 1.0e-5, -MAX_BRIDGE_GAIN - 1.0e-5]) {
      assert.throws(
        () => new KarplusStrongString(48_000.0, { ...defaultKarplusStrongConfig(), dampingGain: unity }),
        (err) => err instanceof OutOfRangeError && err.field === "damping_gain",
      );
      assert.throws(
        () =>
          new BidirectionalWaveguide(48_000.0, {
            ...defaultBidirectionalWaveguideConfig(),
            bridgeDampingGain: unity,
          }),
        (err) => err instanceof OutOfRangeError && err.field === "bridge_damping_gain",
      );
    }

    assert.throws(
      () => new KarplusStrongString(48_000.0, { ...defaultKarplusStrongConfig(), glideMs: MAX_GLIDE_MS + 1.0 }),
      (err) => err instanceof OutOfRangeError && err.field === "glide_ms",
    );

    const tooManyModes = Array.from({ length: MAX_MODES + 1 }, () => defaultModalMode());
    assert.throws(
      () => new ModalResonator(48_000.0, tooManyModes),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_MODES" && err.actual === 65,
    );
    assert.throws(
      () => new ModalResonator(48_000.0, [{ ...defaultModalMode(), freqHz: 48_000.0 * NYQUIST_GUARD_RATIO }]),
      (err) => err instanceof OutOfRangeError && err.field === "freq_hz",
    );
    assert.throws(
      () => new ModalResonator(48_000.0, [{ ...defaultModalMode(), decaySeconds: MAX_DECAY_SECONDS + 1.0 }]),
      (err) => err instanceof OutOfRangeError && err.field === "decay_seconds",
    );

    assert.throws(
      () =>
        new GranularSynth(48_000.0, new Float64Array([0.1]), {
          ...defaultGranularConfig(),
          maxGrains: MAX_GRAINS + 1,
        }),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_GRAINS" && err.actual === 129,
    );
    assert.throws(
      () =>
        new GranularSynth(48_000.0, new Float64Array([0.1]), {
          ...defaultGranularConfig(),
          grainDurationMs: MAX_GRAIN_DURATION_MS + 1.0,
        }),
      (err) => err instanceof OutOfRangeError && err.field === "grain_duration_ms",
    );
    assert.throws(
      () =>
        new GranularSynth(48_000.0, new Float64Array([0.1]), {
          ...defaultGranularConfig(),
          densityHz: MAX_GRAIN_DENSITY_HZ + 1.0,
        }),
      (err) => err instanceof OutOfRangeError && err.field === "density_hz",
    );
    assert.throws(
      () =>
        new GranularSynth(48_000.0, new Float64Array([0.1]), {
          ...defaultGranularConfig(),
          pitchRatio: MAX_PITCH_RATIO + 1.0,
        }),
      (err) => err instanceof OutOfRangeError && err.field === "pitch_ratio",
    );

    const oversizedSource = new Float64Array(MAX_SOURCE_SAMPLES + 1);
    assert.throws(
      () => new GranularSynth(48_000.0, oversizedSource, defaultGranularConfig()),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_SOURCE_SAMPLES",
    );

    const gs = new GranularSynth(48_000.0, new Float64Array([0.2, -0.2]), {
      ...defaultGranularConfig(),
      densityHz: 0.0,
      maxGrains: 2,
    });
    gs.triggerGrain(0.5, 1.0, 0.0, 1.0);
    gs.triggerGrain(0.5, 1.0, 0.0, 1.0);
    assert.throws(
      () => gs.triggerGrain(0.5, 1.0, 0.0, 1.0),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_GRAINS",
    );

    const bigOut = new Float64Array(MAX_BLOCK_FRAMES + 1);
    const ks = new KarplusStrongString(48_000.0, defaultKarplusStrongConfig());
    assert.throws(
      () => ks.processBlock(null, bigOut),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_BLOCK_FRAMES",
    );
  });

  it("CWE-190 / CWE-681: extreme finite samples, subnormal coeff FTZ, and checked overflow", () => {
    const modalMinSr = new ModalResonator(MIN_SAMPLE_RATE_HZ, [
      { freqHz: 0.2, decaySeconds: 0.001, amplitude: 1.0 },
      { freqHz: 0.25, decaySeconds: 0.0097, amplitude: 1.0e-31 },
    ]);
    for (const r of modalMinSr.poleRadii()) {
      assert.ok(r < 1.0);
      assert.ok(r === 0.0 || r >= SUBNORMAL_THRESHOLD);
    }

    const extremeSrc = new Float64Array([Number.MAX_VALUE, -Number.MAX_VALUE, Number.MAX_VALUE, -Number.MAX_VALUE]);
    for (const interp of [GrainInterpolation.CubicHermite, GrainInterpolation.Linear]) {
      const gs = new GranularSynth(48_000.0, extremeSrc, {
        ...defaultGranularConfig(),
        interpolation: interp,
        gain: 0.5,
        densityHz: 500.0,
        grainDurationMs: 10.0,
      });
      const l = new Float64Array(128);
      const r = new Float64Array(128);
      gs.renderBlock(l, r);
      for (let i = 0; i < 128; i++) {
        assertHygienic(l[i]);
        assertHygienic(r[i]);
      }
    }

    const ks = new KarplusStrongString(48_000.0, defaultKarplusStrongConfig());
    const out = new Float64Array(4);
    ks.processBlock(new Float64Array([1.0e200, 0.0, 0.0, 0.0]), out);
    const eKs = ks.totalEnergySq();
    assert.ok(Number.isFinite(eKs) && eKs >= SUBNORMAL_THRESHOLD);

    const modal = new ModalResonator(48_000.0, [defaultModalMode()]);
    modal.processBlock(new Float64Array([1.0e200, 0.0, 0.0, 0.0]), out);
    assert.ok(Number.isFinite(modal.totalEnergySq()));

    // Scaled state rotation (> 1e300) and ScaledSqAccum saturation to MAX_VALUE
    const modalHuge = new ModalResonator(48_000.0, [{ freqHz: 440.0, decaySeconds: 1.0, amplitude: 1.0 }]);
    const hugeOut = new Float64Array(4);
    modalHuge.processBlock(new Float64Array([1.0e305, 0.0, 0.0, 0.0]), hugeOut);
    assert.ok(hugeOut.every((s) => Number.isFinite(s)));
    assert.equal(modalHuge.totalEnergySq(), Number.MAX_VALUE);

    const ksTiny = new KarplusStrongString(48_000.0, defaultKarplusStrongConfig());
    ksTiny.processBlock(new Float64Array([1.0e-20, -1.0e-310, -0.0, 1.0e-25]), out);
    for (let i = 0; i < out.length; i++) assertHygienic(out[i]);
    assertHygienic(ksTiny.totalEnergySq());

    assert.throws(
      () => msToSamplesChecked("dur", 1.0e305, 48_000.0, Number.MAX_SAFE_INTEGER),
      (err) => err instanceof CheckedOverflowError && err.field === "dur",
    );
    assert.throws(
      () => msToSamplesChecked("dur", 100.0, 48_000.0, 100),
      (err) => err instanceof LimitExceededError && err.limit === "dur",
    );
  });

  it("Transactional error atomicity across all 4 processors", () => {
    const sentinel = new Float64Array([42.25, -17.5, 99.125, -3.5]);

    // 1. KarplusStrongString
    const ks = new KarplusStrongString(48_000.0, {
      ...defaultKarplusStrongConfig(),
      fractionalMode: FractionalDelayMode.LagrangeCubic,
    });
    ks.pluck(0.5, 77);
    const ksSnap = ks.clone();
    const out = new Float64Array(sentinel);
    assert.throws(
      () => ks.processBlock(new Float64Array([0.1, 0.2, Number.NaN, 0.4]), out),
      (err) => err instanceof NonFiniteInputError && err.field === "excitation",
    );
    assert.deepEqual(out, sentinel);
    assert.equal(ks.totalEnergySq(), ksSnap.totalEnergySq());

    assert.throws(
      () => ks.processBlockWithFreq(new Float64Array([440.0, 440.0, 24_000.0, 440.0]), null, out),
      (err) => err instanceof OutOfRangeError && err.field === "freq_hz_curve",
    );
    assert.deepEqual(out, sentinel);

    const cleanA = new Float64Array(16);
    const cleanB = new Float64Array(16);
    ks.processBlock(null, cleanA);
    ksSnap.processBlock(null, cleanB);
    assert.deepEqual(cleanA, cleanB);

    // 2. BidirectionalWaveguide
    const wg = new BidirectionalWaveguide(48_000.0, defaultBidirectionalWaveguideConfig());
    wg.pluck(0.5, 99);
    const wgSnap = wg.clone();
    out.set(sentinel);
    assert.throws(
      () => wg.processBlock(new Float64Array([0.1, Number.POSITIVE_INFINITY, 0.0, 0.0]), out),
      (err) => err instanceof NonFiniteInputError && err.field === "excitation",
    );
    assert.deepEqual(out, sentinel);
    wg.processBlock(null, cleanA);
    wgSnap.processBlock(null, cleanB);
    assert.deepEqual(cleanA, cleanB);

    // 3. ModalResonator
    const modal = new ModalResonator(48_000.0, [{ freqHz: 440.0, decaySeconds: 1.0, amplitude: 2.0 }]);
    modal.strike(0.5);
    const modalSnap = modal.clone();
    out.set(sentinel);
    assert.throws(
      () => modal.processBlock(new Float64Array([0.25, Number.MAX_VALUE, 0.0, 0.0]), out),
      NonFiniteOutputError,
    );
    assert.deepEqual(out, sentinel);
    assert.equal(modal.totalEnergySq(), modalSnap.totalEnergySq());
    const in16 = new Float64Array(16).fill(0.1);
    modal.processBlock(in16, cleanA);
    modalSnap.processBlock(in16, cleanB);
    assert.deepEqual(cleanA, cleanB);

    // 4. GranularSynth
    const gs = new GranularSynth(48_000.0, new Float64Array([Number.MAX_VALUE, Number.MAX_VALUE, Number.MAX_VALUE, Number.MAX_VALUE]), {
      ...defaultGranularConfig(),
      grainDurationMs: 0.2,
      gain: 2.0,
      pan: 0.0,
      panSpray: 0.0,
      densityHz: 1_000.0,
    });
    const gsSnap = gs.clone();
    const sentinel8 = new Float64Array([42.25, -17.5, 99.125, -3.5, 11.0, -22.0, 33.0, -44.0]);
    const lBuf = new Float64Array(sentinel8);
    const rBuf = new Float64Array(sentinel8);
    assert.throws(() => gs.renderBlock(lBuf, rBuf), NonFiniteOutputError);
    assert.deepEqual(lBuf, sentinel8);
    assert.deepEqual(rBuf, sentinel8);
    assert.equal(gs.activeGrainCount, gsSnap.activeGrainCount);
    assert.throws(() => gs.renderBlock(lBuf, new Float64Array(3)), ShapeMismatchError);
    assert.deepEqual(lBuf, sentinel8);
  });

  it("Regression: Lagrange high-freq 20kHz, pick comb harmonics, and 11-grain MAX_VALUE overlap", () => {
    const sr = 48_000.0;
    const wg20k = new BidirectionalWaveguide(sr, {
      ...defaultBidirectionalWaveguideConfig(),
      frequencyHz: 20_000.0,
      bridgeDampingGain: 0.995,
      brightness: 1.0,
      fractionalMode: FractionalDelayMode.LagrangeCubic,
    });
    const exc20k = new Float64Array(512);
    exc20k[0] = 1.0;
    exc20k[1] = -0.5;
    const out20k = new Float64Array(512);
    wg20k.processBlock(exc20k, out20k);
    const e20k = dftMag(out20k.subarray(0, 24), 20_000.0, sr);
    const dc = dftMag(out20k.subarray(0, 24), 0.0, sr);
    assert.ok(e20k > dc * 2.0 && e20k > 0.5);
    assert.ok(out20k.subarray(0, 16).some((x) => x < -0.05));

    // 11-grain unity overlap on Number.MAX_VALUE source
    const gs = new GranularSynth(sr, new Float64Array(4).fill(Number.MAX_VALUE), {
      ...defaultGranularConfig(),
      window: GrainWindow.tukey(0.0),
      densityHz: 0.0,
      gain: 1.0,
      pan: -1.0,
      maxGrains: 16,
    });
    for (let i = 0; i < 11; i++) {
      gs.triggerGrain(0.5, 1.0, -1.0, 1.0);
    }
    const l = new Float64Array(16);
    const r = new Float64Array(16);
    gs.renderBlock(l, r);
    for (let i = 0; i < 16; i++) {
      assertHygienic(l[i]);
      assertHygienic(r[i]);
      assert.equal(l[i], Number.MAX_VALUE);
    }
  });

  it("Float64Array genuine checks, aliasing/overlap rejection, raw bounds before FTZ, and safeText", () => {
    const ks = new KarplusStrongString(48_000.0, defaultKarplusStrongConfig());
    const wg = new BidirectionalWaveguide(48_000.0, defaultBidirectionalWaveguideConfig());
    const modal = new ModalResonator(48_000.0, [defaultModalMode()]);
    const gs = new GranularSynth(48_000.0, new Float64Array([0.1, -0.1]), defaultGranularConfig());

    const dv = new DataView(new ArrayBuffer(32));
    const f32 = new Float32Array(4);
    const bi64 = new BigInt64Array(4);
    const plain = [0, 0, 0, 0];
    const spoofedArray = Object.setPrototypeOf([0, 0, 0, 0], Float64Array.prototype) as unknown as Float64Array;
    const spoofedU8 = Object.setPrototypeOf(new Uint8Array(32), Float64Array.prototype) as unknown as Float64Array;

    for (const badBuf of [null, undefined, dv, f32, bi64, plain, spoofedArray, spoofedU8]) {
      const b = badBuf as unknown as Float64Array;
      assert.throws(() => ks.processBlock(null, b), InvalidInputError);
      assert.throws(() => ks.pluckWithExcitation(b), InvalidInputError);
      assert.throws(() => wg.processBlock(null, b), InvalidInputError);
      assert.throws(() => modal.processBlock(b, new Float64Array(4)), InvalidInputError);
      assert.throws(() => modal.processBlock(new Float64Array(4), b), InvalidInputError);
      assert.throws(() => gs.renderBlock(b, new Float64Array(4)), InvalidInputError);
      assert.throws(() => gs.renderBlock(new Float64Array(4), b), InvalidInputError);
      assert.throws(() => new GranularSynth(48_000.0, b, defaultGranularConfig()), InvalidInputError);
    }

    // A1 regression: reject genuine Float64Array with shadowed own length/byteLength/byteOffset/buffer (value or throwing getter)
    const shadowedViews: Float64Array[] = [];
    for (const prop of ["length", "byteLength", "byteOffset", "buffer"] as const) {
      const valueVal = prop === "buffer" ? new ArrayBuffer(32) : 4096;
      const withValue = new Float64Array(2);
      Object.defineProperty(withValue, prop, { value: valueVal, configurable: true });
      shadowedViews.push(withValue);

      const withGetter = new Float64Array(2);
      Object.defineProperty(withGetter, prop, {
        get() {
          throw new TypeError(`shadowed getter on ${prop}`);
        },
        configurable: true,
      });
      shadowedViews.push(withGetter);
    }
    for (const shadowed of shadowedViews) {
      assert.throws(() => ks.processBlock(null, shadowed), InvalidInputError);
      assert.throws(() => ks.processBlock(shadowed, new Float64Array(2)), InvalidInputError);
      assert.throws(() => ks.processBlockWithFreq(shadowed, null, new Float64Array(2)), InvalidInputError);
      assert.throws(() => ks.pluckWithExcitation(shadowed), InvalidInputError);
      assert.throws(() => wg.processBlock(null, shadowed), InvalidInputError);
      assert.throws(() => wg.processBlock(shadowed, new Float64Array(2)), InvalidInputError);
      assert.throws(() => wg.processBlockWithFreq(shadowed, null, new Float64Array(2)), InvalidInputError);
      assert.throws(() => modal.processBlock(shadowed, new Float64Array(2)), InvalidInputError);
      assert.throws(() => modal.processBlock(new Float64Array(2), shadowed), InvalidInputError);
      assert.throws(() => gs.renderBlock(shadowed, new Float64Array(2)), InvalidInputError);
      assert.throws(() => gs.renderBlock(new Float64Array(2), shadowed), InvalidInputError);
      assert.throws(() => gs.renderStereo([shadowed, new Float64Array(2)]), InvalidInputError);
      assert.throws(() => gs.setSource(shadowed), InvalidInputError);
      assert.throws(() => new GranularSynth(48_000.0, shadowed, defaultGranularConfig()), InvalidInputError);
    }

    // Canonicalize -0.0 in exported scalar/integer validators
    assert.ok(!Object.is(validateFinite("x", -0.0), -0.0));
    assert.ok(!Object.is(msToSamplesChecked("d", -0.0, 48_000.0, 100), -0.0));

    // Reject aliased / overlapping ArrayBuffer views when frames > 0
    const shared = new Float64Array(16);
    assert.throws(() => ks.processBlock(shared, shared), ShapeMismatchError);
    assert.throws(() => ks.processBlock(shared.subarray(0, 8), shared.subarray(4, 12)), ShapeMismatchError);
    assert.throws(() => wg.processBlock(shared, shared), ShapeMismatchError);
    assert.throws(() => modal.processBlock(shared, shared), ShapeMismatchError);
    assert.throws(() => gs.renderBlock(shared.subarray(0, 8), shared.subarray(4, 12)), ShapeMismatchError);
    assert.throws(() => gs.renderStereo([shared, shared]), ShapeMismatchError);
    assert.throws(() => gs.renderStereo("bad" as unknown as Float64Array[]), InvalidInputError);
    assert.throws(() => gs.renderStereo([new Float64Array(4)]), ShapeMismatchError);

    // Non-overlapping views on same ArrayBuffer succeed
    ks.processBlock(shared.subarray(0, 8), shared.subarray(8, 16));
    gs.renderBlock(shared.subarray(0, 8), shared.subarray(8, 16));

    // Raw bounds checked BEFORE FTZ flushing (-5e-324 rejected on [0, ...] and positive domains)
    const negSub = -5e-324;
    assert.throws(
      () => new KarplusStrongString(48_000.0, { ...defaultKarplusStrongConfig(), pickPosition: negSub }),
      OutOfRangeError,
    );
    assert.throws(
      () => new KarplusStrongString(48_000.0, { ...defaultKarplusStrongConfig(), glideMs: negSub }),
      OutOfRangeError,
    );
    assert.throws(
      () => new GranularSynth(48_000.0, new Float64Array([0.5]), { ...defaultGranularConfig(), densityHz: negSub }),
      OutOfRangeError,
    );
    assert.throws(() => validateRange("x", 0.5, Number.NaN, 1.0), NonFiniteInputError);
    assert.throws(() => validateRange("x", 0.5, 2.0, 1.0), OutOfRangeError);
    assert.throws(() => validatePositiveBounded("x", 0.5, 2.0, 1.0), OutOfRangeError);
    assert.throws(() => validateNyquistFreq("x", 100.0, 48_000.0, 30_000.0), OutOfRangeError);
    assert.throws(() => msToSamplesChecked("d", 10.0, 48_000.0, "bad" as unknown as number), InvalidInputError);
    assert.throws(() => msToSamplesChecked("d", 10.0, 48_000.0, Number.NaN), NonFiniteInputError);
    assert.throws(() => msToSamplesChecked("d", 10.0, 48_000.0, -1), OutOfRangeError);
    assert.throws(() => msToSamplesChecked("d", -1.0, 48_000.0, 100), OutOfRangeError);

    // Invalid enum / config / array / class-instance / length mismatch checks
    assert.throws(
      () =>
        new KarplusStrongString(48_000.0, {
          ...defaultKarplusStrongConfig(),
          fractionalMode: "BadMode" as FractionalDelayMode,
        }),
      InvalidInputError,
    );
    assert.throws(() => new KarplusStrongString(48_000.0, new Date() as unknown as KarplusStrongConfig), InvalidInputError);
    assert.throws(() => ks.processBlock(new Float64Array(3), new Float64Array(4)), ShapeMismatchError);
    assert.throws(() => ks.processBlockWithFreq(new Float64Array(3), null, new Float64Array(4)), ShapeMismatchError);
    assert.throws(() => ks.processBlockWithFreq(shared.subarray(0, 4), null, shared.subarray(2, 6)), ShapeMismatchError);
    assert.throws(() => wg.processBlock(new Float64Array(3), new Float64Array(4)), ShapeMismatchError);
    assert.throws(() => wg.processBlockWithFreq(new Float64Array(3), null, new Float64Array(4)), ShapeMismatchError);
    assert.throws(() => wg.processBlockWithFreq(shared.subarray(0, 4), null, shared.subarray(2, 6)), ShapeMismatchError);
    assert.throws(() => new ModalResonator(48_000.0, "bad" as unknown as ModalMode[]), InvalidInputError);
    assert.throws(() => modal.processBlock(new Float64Array(3), new Float64Array(4)), ShapeMismatchError);
    assert.throws(
      () =>
        new GranularSynth(48_000.0, new Float64Array([0.1]), {
          ...defaultGranularConfig(),
          interpolation: "BadInterp" as GrainInterpolation,
        }),
      InvalidInputError,
    );
    for (const badMax of ["bad", Number.NaN, 1.5, -1]) {
      assert.throws(
        () =>
          new GranularSynth(48_000.0, new Float64Array([0.1]), {
            ...defaultGranularConfig(),
            maxGrains: badMax as number,
          }),
        SynthError,
      );
    }

    // safeText / safeFormatValue & error constructors with hostile values
    const sym = Symbol("hostile_sym");
    const nullProto = Object.create(null);
    const throwingObj = {
      toString() {
        throw new Error("boom");
      },
    };
    assert.equal(safeText("ok"), "ok");
    assert.equal(safeText(sym), "Symbol(hostile_sym)");
    assert.equal(safeFormatValue(null), "null");
    assert.equal(safeFormatValue(undefined), "undefined");
    assert.equal(safeFormatValue(123n), "123");
    assert.ok(safeFormatValue("x".repeat(200)).endsWith("..."));
    assert.ok(safeFormatValue({ toString: () => "y".repeat(200) }).endsWith("..."));
    for (const bad of [sym, null, nullProto, throwingObj] as unknown[]) {
      assert.equal(typeof safeFormatValue(bad), "string");
      const e0 = new SynthError(bad as string, bad as string);
      assert.equal(typeof e0.variant, "string");
      const e1 = new NonFiniteInputError(bad as string);
      assert.equal(typeof e1.field, "string");
      const e2 = new OutOfRangeError(bad as string, bad as string);
      assert.equal(typeof e2.field, "string");
      const e3 = new ZeroDivisionError(bad as string);
      assert.equal(typeof e3.field, "string");
      const e4 = new ZeroDimensionError(bad as string);
      assert.equal(typeof e4.field, "string");
      const e5 = new LimitExceededError(bad as string, bad as number, bad as number);
      assert.equal(typeof e5.limit, "string");
      const e6 = new CheckedOverflowError(bad as string);
      assert.equal(typeof e6.field, "string");
      const e7 = new ShapeMismatchError(bad as string);
      assert.equal(typeof e7.detail, "string");
      const e8 = new InvalidInputError(bad as string);
      assert.equal(typeof e8.message, "string");
      assert.throws(() => validateFinite(bad as string, "bad"), InvalidInputError);
      assert.throws(() => ks.pluck(1.0, bad as number), InvalidInputError);
    }

    // Seed validation edge cases
    assert.throws(() => ks.pluck(1.0, -1), OutOfRangeError);
    assert.throws(() => ks.pluck(1.0, -1n), OutOfRangeError);
    assert.throws(() => ks.pluck(1.0, 1.5), OutOfRangeError);
    assert.throws(() => ks.pluck(1.0, Number.NaN), NonFiniteInputError);
  });

  it("ES2022 #private encapsulation, frozen enums/instances, and CWE-1321 Object.prototype pollution resistance", () => {
    const ks = new KarplusStrongString(48_000.0, defaultKarplusStrongConfig());
    const wg = new BidirectionalWaveguide(48_000.0, defaultBidirectionalWaveguideConfig());
    const modal = new ModalResonator(48_000.0, [defaultModalMode()]);
    const gs = new GranularSynth(48_000.0, new Float64Array([0.1, -0.1]), defaultGranularConfig());

    for (const inst of [ks, wg, modal, gs]) {
      assert.deepEqual(Object.keys(inst), []);
      assert.deepEqual(Object.getOwnPropertyNames(inst), []);
      assert.ok(Object.isFrozen(inst));
    }

    assert.ok(Object.isFrozen(FractionalDelayMode));
    assert.ok(Object.isFrozen(GrainInterpolation));
    assert.ok(Object.isFrozen(GrainWindow));
    assert.ok(Object.isFrozen(GrainWindow.Hann));
    assert.ok(Object.isFrozen(gs.config));
    assert.ok(Object.isFrozen(gs.config.window));

    // CWE-1321: JSON __proto__ payload and Object.prototype pollution fail closed
    const pollutedCfg = JSON.parse(
      '{"frequencyHz":220,"dampingGain":0.996,"brightness":0.5,"pickPosition":0.25,"fractionalMode":"ThiranAllpass","glideMs":0,"__proto__":{"pollutedSyn03":true}}',
    );
    const ksPolluted = new KarplusStrongString(48_000.0, pollutedCfg);
    assert.equal(ksPolluted.frequencyHz, 220.0);
    assert.equal(({} as { pollutedSyn03?: boolean }).pollutedSyn03, undefined);

    const pollutedKeys = [
      "frequencyHz",
      "dampingGain",
      "brightness",
      "pickPosition",
      "fractionalMode",
      "glideMs",
      "bridgeDampingGain",
      "nutReflectionGain",
      "pickupPosition",
      "freqHz",
      "decaySeconds",
      "amplitude",
      "window",
      "kind",
      "interpolation",
      "position",
      "grainDurationMs",
      "densityHz",
      "pitchRatio",
      "positionSpray",
      "pitchSpraySemitones",
      "pan",
      "panSpray",
      "gain",
      "maxGrains",
      "seed",
      "0",
    ];
    const proto = Object.prototype as Record<string, unknown>;
    try {
      proto.frequencyHz = 220.0;
      proto.dampingGain = 0.995;
      proto.brightness = 0.5;
      proto.pickPosition = 0.25;
      proto.fractionalMode = FractionalDelayMode.ThiranAllpass;
      proto.glideMs = 0.0;
      proto.bridgeDampingGain = 0.995;
      proto.nutReflectionGain = -1.0;
      proto.pickupPosition = 0.15;
      proto.freqHz = 440.0;
      proto.decaySeconds = 1.0;
      proto.amplitude = 1.0;
      proto.window = GrainWindow.Hann;
      proto.kind = "Hann";
      proto.interpolation = GrainInterpolation.CubicHermite;
      proto.position = 0.5;
      proto.grainDurationMs = 40.0;
      proto.densityHz = 40.0;
      proto.pitchRatio = 1.0;
      proto.positionSpray = 0.05;
      proto.pitchSpraySemitones = 0.0;
      proto.pan = 0.0;
      proto.panSpray = 0.1;
      proto.gain = 1.0;
      proto.maxGrains = 16;
      proto.seed = 1;
      proto["0"] = defaultModalMode();

      assert.throws(() => new KarplusStrongString(48_000.0, {} as KarplusStrongConfig), InvalidInputError);
      assert.throws(
        () => new BidirectionalWaveguide(48_000.0, {} as BidirectionalWaveguideConfig),
        InvalidInputError,
      );
      assert.throws(() => new ModalResonator(48_000.0, [{} as ModalMode]), InvalidInputError);
      assert.throws(() => new ModalResonator(48_000.0, new Array(1) as ModalMode[]), InvalidInputError);
      assert.throws(
        () => new GranularSynth(48_000.0, new Float64Array([0.1]), {} as GranularConfig),
        InvalidInputError,
      );
      assert.throws(() => validateGrainWindow({}), InvalidInputError);
    } finally {
      for (const k of pollutedKeys) {
        delete proto[k];
      }
    }
  });

  it("Package invariants: pure capabilities, zero Node/regex/recursion in src, LF endings, valid warrant", () => {
    const pkgRoot = path.resolve(__dirname, "../..");
    const capJson = JSON.parse(fs.readFileSync(path.join(pkgRoot, "required_capabilities.json"), "utf-8"));
    assert.equal(capJson.package, "typescript/synth-physical-granular");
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
      assert.ok(!code.includes("\n  private "));
      assert.ok(!code.includes("\n  protected "));
      assert.ok(!code.includes("\r\n"), `${f} must use LF line endings`);
    }

    const distDir = path.join(pkgRoot, "dist");
    const dtsFiles = fs.readdirSync(distDir).filter((f) => f.endsWith(".d.ts"));
    for (const f of dtsFiles) {
      const dts = fs.readFileSync(path.join(distDir, f), "utf-8");
      assert.ok(!dts.includes("\n    private "));
      assert.ok(!dts.includes("\n    protected "));
    }

    const warrantSource = fs.readFileSync(path.join(pkgRoot, "synth-physical-granular.warrant"), "utf-8");
    const parsed = parseWarrant(warrantSource);
    assert.equal(parsed.name, "synth_physical_granular");
    assert.ok(parsed.operations.size > 0);
  });
});
