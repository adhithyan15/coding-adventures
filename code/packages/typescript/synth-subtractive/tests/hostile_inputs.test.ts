import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { parseWarrant } from "@coding-adventures/test-bootstrap";
import {
  AdsrEnvelope,
  AdsrStage,
  CheckedOverflowError,
  FilterKind,
  FilterMode,
  InvalidInputError,
  LadderFilter,
  Lfo,
  LfoWaveform,
  LimitExceededError,
  MAX_ADSR_SECONDS,
  MAX_BLOCK_FRAMES,
  MAX_DETUNE_CENTS,
  MAX_DUTY_CYCLE,
  MAX_FILTER_DRIVE,
  MAX_LADDER_RESONANCE,
  MAX_LFO_RATE_HZ,
  MAX_MIDI_CHANNEL,
  MAX_MIDI_NOTE,
  MAX_PITCH_BEND_SEMITONES,
  MAX_SAMPLE_RATE_HZ,
  MAX_SVF_RESONANCE,
  MAX_UNISON,
  MAX_VOICES,
  MIN_CUTOFF_HZ,
  MIN_DUTY_CYCLE,
  MIN_FILTER_DRIVE,
  MIN_OSC_FREQ_HZ,
  MIN_SAMPLE_RATE_HZ,
  NonFiniteInputError,
  NonFiniteOutputError,
  OscWaveform,
  OutOfRangeError,
  PolyBlepOscillator,
  SUBNORMAL_THRESHOLD,
  ShapeMismatchError,
  SplitMix64,
  StealPolicy,
  SubtractiveSynth,
  SynthError,
  VoiceAllocator,
  ZdfSvfFilter,
  ZeroDimensionError,
  ZeroDivisionError,
  defaultAdsrConfig,
  defaultLadderFilterConfig,
  defaultLfoConfig,
  defaultPolyBlepOscConfig,
  defaultSubtractiveSynthConfig,
  defaultZdfSvfConfig,
  flushDenormal,
  safeFormatValue,
  safeText,
  validateBlockFrames,
  validateFilterCutoff,
  validateFinite,
  validateMidiChannel,
  validateMidiNote,
  validateOscFrequency,
  validatePositiveNonzero,
  validateRange,
  validateSampleRate,
  validateUnison,
  validateUnit,
  validateVoices,
  type PolyBlepOscConfig,
  type SubtractiveSynthConfig,
} from "../src/index.js";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const NON_FINITES = [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY];

describe("Hostile Inputs & Zero-CVE Security Hardening (SYN01)", () => {
  it("CWE-20/369/400: rejects invalid sample rates, block frames, and non-finite inputs", () => {
    for (const badSr of [0.0, -0.0, -48_000.0, 0.5, MAX_SAMPLE_RATE_HZ + 0.01, ...NON_FINITES]) {
      assert.throws(() => new PolyBlepOscillator(badSr, defaultPolyBlepOscConfig()), SynthError);
      assert.throws(() => new ZdfSvfFilter(badSr, defaultZdfSvfConfig()), SynthError);
      assert.throws(() => new LadderFilter(badSr, defaultLadderFilterConfig()), SynthError);
      assert.throws(() => new AdsrEnvelope(badSr, defaultAdsrConfig()), SynthError);
      assert.throws(() => new Lfo(badSr, defaultLfoConfig()), SynthError);
      assert.throws(() => new SubtractiveSynth(badSr, defaultSubtractiveSynthConfig()), SynthError);
    }

    assert.throws(
      () => new PolyBlepOscillator(0.0, defaultPolyBlepOscConfig()),
      (err) => err instanceof ZeroDivisionError && err.field === "sample_rate_hz",
    );
    assert.throws(
      () => new PolyBlepOscillator(-0.0, defaultPolyBlepOscConfig()),
      (err) => err instanceof ZeroDivisionError && err.field === "sample_rate_hz",
    );

    // CWE-400: block frames > MAX_BLOCK_FRAMES rejected fail-closed without mutating buffer
    const osc = new PolyBlepOscillator(48_000.0, defaultPolyBlepOscConfig());
    const tooLong = new Float64Array(MAX_BLOCK_FRAMES + 1).fill(99.0);
    assert.throws(
      () => osc.processBlock(tooLong),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_BLOCK_FRAMES",
    );
    assert.ok(tooLong.every((v) => v === 99.0));

    // Zero frames is safe and non-mutating
    osc.processBlock(new Float64Array(0));
    osc.renderStereoBlock(new Float64Array(0), new Float64Array(0));

    // Stereo shape mismatch
    assert.throws(
      () => osc.renderStereoBlock(new Float64Array(16), new Float64Array(15)),
      ShapeMismatchError,
    );
  });

  it("CWE-20: validates oscillator PWM, unison, frequency, detune, and spread", () => {
    const sr = 48_000.0;
    for (const badDuty of [MIN_DUTY_CYCLE - 0.001, MAX_DUTY_CYCLE + 0.001, -0.5, 1.5, ...NON_FINITES]) {
      assert.throws(
        () => new PolyBlepOscillator(sr, { ...defaultPolyBlepOscConfig(), dutyCycle: badDuty }),
        SynthError,
      );
    }

    assert.throws(
      () => new PolyBlepOscillator(sr, { ...defaultPolyBlepOscConfig(), unisonVoices: 0 }),
      (err) => err instanceof ZeroDimensionError && err.field === "unison",
    );
    assert.throws(
      () => new PolyBlepOscillator(sr, { ...defaultPolyBlepOscConfig(), unisonVoices: MAX_UNISON + 1 }),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_UNISON",
    );

    for (const badFreq of [0.0, -100.0, MIN_OSC_FREQ_HZ - 0.005, 0.496 * sr, ...NON_FINITES]) {
      assert.throws(
        () => new PolyBlepOscillator(sr, { ...defaultPolyBlepOscConfig(), freqHz: badFreq }),
        SynthError,
      );
    }
    for (const badDetune of [-1.0, MAX_DETUNE_CENTS + 0.1, ...NON_FINITES]) {
      assert.throws(
        () => new PolyBlepOscillator(sr, { ...defaultPolyBlepOscConfig(), detuneCents: badDetune }),
        SynthError,
      );
    }
    for (const badSpread of [-0.01, 1.01, ...NON_FINITES]) {
      assert.throws(
        () => new PolyBlepOscillator(sr, { ...defaultPolyBlepOscConfig(), stereoSpread: badSpread }),
        SynthError,
      );
    }
  });

  it("CWE-20: validates filter cutoff, resonance, drive, and non-subnormal stored coefficients", () => {
    const sr = 48_000.0;
    for (const badFc of [0.0, -20.0, MIN_CUTOFF_HZ - 0.001, 0.4501 * sr, ...NON_FINITES]) {
      assert.throws(
        () => new ZdfSvfFilter(sr, { ...defaultZdfSvfConfig(), cutoffHz: badFc }),
        SynthError,
      );
      assert.throws(
        () => new LadderFilter(sr, { ...defaultLadderFilterConfig(), cutoffHz: badFc }),
        SynthError,
      );
    }

    // Sample rate too low to support >= 20 Hz <= 0.45 * sr
    assert.throws(
      () => new ZdfSvfFilter(40.0, { ...defaultZdfSvfConfig(), cutoffHz: 20.0 }),
      OutOfRangeError,
    );

    for (const badRes of [-0.01, MAX_SVF_RESONANCE + 0.001, 1.0, ...NON_FINITES]) {
      assert.throws(
        () => new ZdfSvfFilter(sr, { ...defaultZdfSvfConfig(), resonance: badRes }),
        SynthError,
      );
    }
    for (const badRes of [-0.01, MAX_LADDER_RESONANCE + 0.001, 1.0, ...NON_FINITES]) {
      assert.throws(
        () => new LadderFilter(sr, { ...defaultLadderFilterConfig(), resonance: badRes }),
        SynthError,
      );
    }
    for (const badDrv of [0.0, MIN_FILTER_DRIVE - 0.01, -1.0, MAX_FILTER_DRIVE + 0.01, ...NON_FINITES]) {
      assert.throws(
        () => new ZdfSvfFilter(sr, { ...defaultZdfSvfConfig(), drive: badDrv }),
        SynthError,
      );
      assert.throws(
        () => new LadderFilter(sr, { ...defaultLadderFilterConfig(), drive: badDrv }),
        SynthError,
      );
    }

    for (const testSr of [45.0, 1000.0, 48_000.0, 384_000.0]) {
      for (const fc of [20.0, 0.45 * testSr]) {
        const svf = new ZdfSvfFilter(testSr, {
          mode: FilterMode.Lowpass,
          cutoffHz: fc,
          resonance: MAX_SVF_RESONANCE,
          drive: MAX_FILTER_DRIVE,
        });
        assert.ok(svf.gCoeff === 0.0 || svf.gCoeff >= SUBNORMAL_THRESHOLD);

        const lad = new LadderFilter(testSr, {
          mode: FilterMode.Lowpass,
          cutoffHz: fc,
          resonance: MAX_LADDER_RESONANCE,
          drive: MAX_FILTER_DRIVE,
        });
        assert.ok(lad.gCoeff === 0.0 || lad.gCoeff >= SUBNORMAL_THRESHOLD);
      }
    }
  });

  it("CWE-190/681: extreme finite samples (±MAX_VALUE, subnormals) stay finite and FTZ-clean", () => {
    const extremeInputs = new Float64Array([
      Number.MAX_VALUE,
      -Number.MAX_VALUE,
      1.0e250,
      -1.0e250,
      1.0e-310,
      -1.0e-310,
      5.0e-324,
      -0.0,
      0.0,
      1.0,
      -1.0,
    ]);

    for (const mode of [
      FilterMode.Lowpass,
      FilterMode.Highpass,
      FilterMode.Bandpass,
      FilterMode.Notch,
    ]) {
      const svf = new ZdfSvfFilter(48_000.0, {
        mode,
        cutoffHz: 0.45 * 48_000.0,
        resonance: MAX_SVF_RESONANCE,
        drive: MAX_FILTER_DRIVE,
      });
      const ladder = new LadderFilter(48_000.0, {
        mode,
        cutoffHz: 0.45 * 48_000.0,
        resonance: MAX_LADDER_RESONANCE,
        drive: MAX_FILTER_DRIVE,
      });

      const outSvf = new Float64Array(extremeInputs.length);
      const outLad = new Float64Array(extremeInputs.length);
      svf.processBlock(extremeInputs, outSvf);
      ladder.processBlock(extremeInputs, outLad);

      for (const y of [...outSvf, ...outLad]) {
        assert.ok(Number.isFinite(y));
        assert.ok(y === 0.0 || Math.abs(y) >= SUBNORMAL_THRESHOLD);
        assert.ok(!Object.is(y, -0.0), "negative zero leaked");
      }
      const eSvf = svf.totalEnergySq();
      const eLad = ladder.totalEnergySq();
      assert.ok(Number.isFinite(eSvf) && (eSvf === 0.0 || eSvf >= SUBNORMAL_THRESHOLD));
      assert.ok(Number.isFinite(eLad) && (eLad === 0.0 || eLad >= SUBNORMAL_THRESHOLD));
    }

    assert.ok(Object.is(flushDenormal(5.0e-324), 0.0));
    assert.ok(Object.is(flushDenormal(-0.0), 0.0));
    assert.ok(Object.is(flushDenormal(1.0e-31), 0.0));
    assert.equal(flushDenormal(SUBNORMAL_THRESHOLD), SUBNORMAL_THRESHOLD);
    assert.throws(() => flushDenormal(Number.NaN), NonFiniteOutputError);
  });

  it("Transactional atomicity: mid-block errors leave buffers and processor state untouched", () => {
    const svf = new ZdfSvfFilter(48_000.0, defaultZdfSvfConfig());
    svf.processSample(0.75);
    const svfBeforeE = svf.totalEnergySq();

    const badInput = new Float64Array([0.5, -0.5, Number.NaN, 0.25]);
    const sentinelOut = new Float64Array(4).fill(42.5);
    assert.throws(
      () => svf.processBlock(badInput, sentinelOut),
      (err) => err instanceof NonFiniteInputError && err.field === "sample",
    );
    assert.deepEqual(sentinelOut, new Float64Array([42.5, 42.5, 42.5, 42.5]));
    assert.equal(svf.totalEnergySq(), svfBeforeE);

    const lad = new LadderFilter(48_000.0, defaultLadderFilterConfig());
    lad.processSample(0.75);
    const ladBeforeE = lad.totalEnergySq();
    const inPlaceSentinel = new Float64Array([0.5, -0.5, Number.POSITIVE_INFINITY, 0.25]);
    assert.throws(
      () => lad.processBlockInPlace(inPlaceSentinel),
      (err) => err instanceof NonFiniteInputError && err.field === "sample",
    );
    assert.equal(inPlaceSentinel[0], 0.5);
    assert.equal(inPlaceSentinel[1], -0.5);
    assert.equal(inPlaceSentinel[2], Number.POSITIVE_INFINITY);
    assert.equal(inPlaceSentinel[3], 0.25);
    assert.equal(lad.totalEnergySq(), ladBeforeE);

    const synth = new SubtractiveSynth(48_000.0, defaultSubtractiveSynthConfig());
    synth.noteOn(0, 60, 0.8);
    const l = new Float64Array(64).fill(-7.25);
    const r = new Float64Array(63).fill(-7.25);
    assert.throws(() => synth.renderBlock(l, r), ShapeMismatchError);
    assert.ok(l.every((x) => x === -7.25));
    assert.ok(r.every((x) => x === -7.25));
    assert.equal(synth.activeVoices, 1);
  });

  it("CWE-20/400: voice allocator & MPE bounds and velocity 0 noteOff", () => {
    assert.throws(
      () => new VoiceAllocator(0, StealPolicy.Oldest),
      (err) => err instanceof ZeroDimensionError && err.field === "max_voices",
    );
    assert.throws(
      () => new VoiceAllocator(MAX_VOICES + 1, StealPolicy.Oldest),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_VOICES",
    );

    const synth = new SubtractiveSynth(48_000.0, {
      ...defaultSubtractiveSynthConfig(),
      maxVoices: MAX_VOICES,
    });

    assert.throws(() => synth.noteOn(MAX_MIDI_CHANNEL + 1, 60, 0.8), OutOfRangeError);
    assert.throws(() => synth.noteOn(0, MAX_MIDI_NOTE + 1, 0.8), OutOfRangeError);
    assert.throws(() => synth.noteOn(0, 60, -0.1), OutOfRangeError);
    assert.throws(() => synth.noteOn(0, 60, 1.1), OutOfRangeError);
    assert.throws(() => synth.noteOn(0, 60, Number.NaN), NonFiniteInputError);
    assert.throws(() => synth.setPitchBend(0, MAX_PITCH_BEND_SEMITONES + 0.01), OutOfRangeError);
    assert.throws(() => synth.setPitchBend(0, -MAX_PITCH_BEND_SEMITONES - 0.01), OutOfRangeError);
    assert.throws(() => synth.setPitchBend(0, Number.NaN), NonFiniteInputError);
    assert.throws(() => synth.setAftertouch(0, 1.01), OutOfRangeError);
    assert.throws(() => synth.setCc74(0, -0.01), OutOfRangeError);

    synth.noteOn(0, 0, 1.0);
    synth.setPitchBend(0, -MAX_PITCH_BEND_SEMITONES);
    synth.noteOn(1, MAX_MIDI_NOTE, 1.0);
    synth.setPitchBend(1, MAX_PITCH_BEND_SEMITONES);
    const l = new Float64Array(256);
    const r = new Float64Array(256);
    synth.renderBlock(l, r);
    assert.ok(l.every((x) => Number.isFinite(x)) && r.every((x) => Number.isFinite(x)));

    // Velocity 0.0 acts as noteOff
    synth.noteOn(0, 0, 0.0);
    assert.equal(synth.voiceSlots()[0].held, false);
  });

  it("CWE-20/674: ADSR & LFO bounds and zero-duration guards", () => {
    const sr = 48_000.0;
    for (const badT of [-0.01, MAX_ADSR_SECONDS + 0.01, ...NON_FINITES]) {
      assert.throws(() => new AdsrEnvelope(sr, { ...defaultAdsrConfig(), attackSeconds: badT }), SynthError);
      assert.throws(() => new AdsrEnvelope(sr, { ...defaultAdsrConfig(), decaySeconds: badT }), SynthError);
      assert.throws(() => new AdsrEnvelope(sr, { ...defaultAdsrConfig(), releaseSeconds: badT }), SynthError);
    }
    for (const badSus of [-0.01, 1.01, Number.NaN]) {
      assert.throws(() => new AdsrEnvelope(sr, { ...defaultAdsrConfig(), sustainLevel: badSus }), SynthError);
    }
    for (const badRate of [-0.01, MAX_LFO_RATE_HZ + 0.01, ...NON_FINITES]) {
      assert.throws(() => new Lfo(sr, { ...defaultLfoConfig(), rateHz: badRate }), SynthError);
    }

    const env = new AdsrEnvelope(sr, {
      attackSeconds: 0.0,
      decaySeconds: 0.0,
      sustainLevel: 0.6,
      releaseSeconds: 0.0,
    });
    env.trigger(true);
    assert.equal(env.stage, AdsrStage.Sustain);
    assert.equal(env.nextSample(), 0.6);
    env.release();
    assert.equal(env.stage, AdsrStage.Idle);
    assert.equal(env.nextSample(), 0.0);

    // Ultra-short non-zero attack_seconds must not overflow 1/(t*sr)
    const ultraShort = new AdsrEnvelope(1.0, {
      attackSeconds: 1.0e-309,
      decaySeconds: 0.0,
      sustainLevel: 0.75,
      releaseSeconds: 0.0,
    });
    ultraShort.trigger(true);
    assert.equal(ultraShort.stage, AdsrStage.Sustain);
    assert.equal(ultraShort.nextSample(), 0.75);
  });

  it("Float64Array validation, aliasing, prototype-spoofed buffers, and pre-FTZ bounds", () => {
    const osc = new PolyBlepOscillator(48_000.0, defaultPolyBlepOscConfig());
    const svf = new ZdfSvfFilter(48_000.0, defaultZdfSvfConfig());
    const lad = new LadderFilter(48_000.0, defaultLadderFilterConfig());
    const synth = new SubtractiveSynth(48_000.0, defaultSubtractiveSynthConfig());

    // Reject non-Float64Array and prototype-spoofed Float64Array
    const dv = new DataView(new ArrayBuffer(32));
    const f32 = new Float32Array(4);
    const bi64 = new BigInt64Array(4);
    const plain = [0, 0, 0, 0];
    const spoofedArray = Object.setPrototypeOf([0, 0, 0, 0], Float64Array.prototype);
    const spoofedU8 = Object.setPrototypeOf(new Uint8Array(32), Float64Array.prototype);

    for (const bad of [null, undefined, dv, f32, bi64, plain, spoofedArray, spoofedU8]) {
      const badBuf = bad as unknown as Float64Array;
      assert.throws(() => osc.processBlock(badBuf), InvalidInputError);
      assert.throws(() => osc.renderStereoBlock(badBuf, new Float64Array(4)), InvalidInputError);
      assert.throws(() => osc.renderStereoBlock(new Float64Array(4), badBuf), InvalidInputError);
      assert.throws(() => svf.processBlock(badBuf, new Float64Array(4)), InvalidInputError);
      assert.throws(() => svf.processBlock(new Float64Array(4), badBuf), InvalidInputError);
      assert.throws(() => svf.processBlockInPlace(badBuf), InvalidInputError);
      assert.throws(() => lad.processBlock(badBuf, new Float64Array(4)), InvalidInputError);
      assert.throws(() => lad.processBlock(new Float64Array(4), badBuf), InvalidInputError);
      assert.throws(() => lad.processBlockInPlace(badBuf), InvalidInputError);
      assert.throws(() => synth.renderBlock(badBuf, new Float64Array(4)), InvalidInputError);
      assert.throws(() => synth.renderBlock(new Float64Array(4), badBuf), InvalidInputError);
    }

    // Reject aliased & overlapping ArrayBuffer views when frames > 0
    const shared = new Float64Array(16);
    assert.throws(() => osc.renderStereoBlock(shared, shared), ShapeMismatchError);
    assert.throws(
      () => osc.renderStereoBlock(shared.subarray(0, 8), shared.subarray(4, 12)),
      ShapeMismatchError,
    );
    assert.throws(() => svf.processBlock(shared, shared), ShapeMismatchError);
    assert.throws(
      () => lad.processBlock(shared.subarray(0, 8), shared.subarray(4, 12)),
      ShapeMismatchError,
    );
    assert.throws(
      () => synth.renderBlock(shared.subarray(0, 8), shared.subarray(4, 12)),
      ShapeMismatchError,
    );

    // Non-overlapping subarray views are valid
    osc.renderStereoBlock(shared.subarray(0, 8), shared.subarray(8, 16));
    synth.renderBlock(shared.subarray(0, 8), shared.subarray(8, 16));

    // Pre-FTZ bounds: -5e-324 rejected BEFORE FTZ canonicalization on [0.0, max]
    const negSub = -5e-324;
    assert.throws(() => validateRange("x", negSub, 0.0, 1.0), OutOfRangeError);
    assert.throws(
      () => new PolyBlepOscillator(48_000.0, { ...defaultPolyBlepOscConfig(), detuneCents: negSub }),
      OutOfRangeError,
    );
    assert.throws(
      () => new ZdfSvfFilter(48_000.0, { ...defaultZdfSvfConfig(), resonance: negSub }),
      OutOfRangeError,
    );
    assert.throws(
      () => new AdsrEnvelope(48_000.0, { ...defaultAdsrConfig(), attackSeconds: negSub }),
      OutOfRangeError,
    );
    assert.throws(
      () => new Lfo(48_000.0, { ...defaultLfoConfig(), rateHz: negSub }),
      OutOfRangeError,
    );
    assert.ok(Object.is(validateRange("x", 5e-324, 0.0, 1.0), 0.0));

    // Inverted or non-finite bounds rejected before value checks
    assert.throws(() => validateRange("x", 0.5, Number.NaN, 1.0), NonFiniteInputError);
    assert.throws(() => validateRange("x", 0.5, 2.0, 1.0), OutOfRangeError);
    assert.throws(() => validatePositiveNonzero("x", 0.5, Number.NaN, 1.0), NonFiniteInputError);
    assert.throws(() => validatePositiveNonzero("x", 0.5, 2.0, 1.0), OutOfRangeError);
  });

  it("Round-2 Zero-CVE: shadowed TypedArray own properties, -0.0 normalization, subnormal nonzero guard", () => {
    const osc = new PolyBlepOscillator(48_000.0, defaultPolyBlepOscConfig());
    const svf = new ZdfSvfFilter(48_000.0, defaultZdfSvfConfig());
    const lad = new LadderFilter(48_000.0, defaultLadderFilterConfig());
    const synth = new SubtractiveSynth(48_000.0, defaultSubtractiveSynthConfig());
    synth.noteOn(0, 60, 0.8);

    const ok = new Float64Array(4).fill(1.25);
    const shadowedProps = ["length", "byteLength", "byteOffset", "buffer"] as const;
    for (const prop of shadowedProps) {
      const withValue = new Float64Array(2);
      Object.defineProperty(withValue, prop, {
        value: prop === "buffer" ? new ArrayBuffer(32768) : 4096,
        configurable: true,
      });
      const withThrowingGetter = new Float64Array(4);
      Object.defineProperty(withThrowingGetter, prop, {
        get() {
          throw new TypeError(`hostile ${prop} getter`);
        },
        configurable: true,
      });

      for (const badBuf of [withValue, withThrowingGetter]) {
        assert.throws(() => osc.processBlock(badBuf), InvalidInputError);
        assert.throws(() => osc.renderStereoBlock(badBuf, ok), InvalidInputError);
        assert.throws(() => osc.renderStereoBlock(ok, badBuf), InvalidInputError);
        assert.throws(() => svf.processBlock(badBuf, ok), InvalidInputError);
        assert.throws(() => svf.processBlock(ok, badBuf), InvalidInputError);
        assert.throws(() => svf.processBlockInPlace(badBuf), InvalidInputError);
        assert.throws(() => lad.processBlock(badBuf, ok), InvalidInputError);
        assert.throws(() => lad.processBlock(ok, badBuf), InvalidInputError);
        assert.throws(() => lad.processBlockInPlace(badBuf), InvalidInputError);
        assert.throws(() => synth.renderBlock(badBuf, ok), InvalidInputError);
        assert.throws(() => synth.renderBlock(ok, badBuf), InvalidInputError);
      }
    }
    assert.ok(ok.every((v) => v === 1.25));

    // -0.0 canonicalization across integer/finite validators
    assert.ok(Object.is(validateBlockFrames(-0.0), 0));
    assert.ok(Object.is(validateMidiChannel(-0.0), 0));
    assert.ok(Object.is(validateMidiNote(-0.0), 0));
    assert.ok(Object.is(validateFinite("x", -0.0), 0));

    // Subnormal and negative values rejected fail-closed in validatePositiveNonzero
    assert.throws(() => validatePositiveNonzero("x", 5e-324, 0.0, 1.0), ZeroDivisionError);
    assert.throws(() => validatePositiveNonzero("x", 1e-35, 0.0, 1.0), ZeroDivisionError);
    assert.throws(() => validatePositiveNonzero("x", -5e-324, 0.0, 1.0), OutOfRangeError);
    assert.throws(() => validatePositiveNonzero("x", -0.5, -1.0, 1.0), OutOfRangeError);
    assert.equal(validatePositiveNonzero("x", SUBNORMAL_THRESHOLD, 0.0, 1.0), SUBNORMAL_THRESHOLD);
  });

  it("Round-1 Zero-CVE: ES2022 #private encapsulation, frozen enums/snapshots, CWE-1321, safeText", () => {
    const osc = new PolyBlepOscillator(48_000.0, defaultPolyBlepOscConfig());
    const svf = new ZdfSvfFilter(48_000.0, defaultZdfSvfConfig());
    const lad = new LadderFilter(48_000.0, defaultLadderFilterConfig());
    const env = new AdsrEnvelope(48_000.0, defaultAdsrConfig());
    const lfo = new Lfo(48_000.0, defaultLfoConfig());
    const alloc = new VoiceAllocator(4, StealPolicy.Oldest);
    const synth = new SubtractiveSynth(48_000.0, defaultSubtractiveSynthConfig());
    const rng = new SplitMix64(1n);

    // No internal helper methods exposed on prototypes
    assert.equal((PolyBlepOscillator.prototype as unknown as Record<string, unknown>).renderFrameModulated, undefined);
    assert.equal((ZdfSvfFilter.prototype as unknown as Record<string, unknown>).setCutoffClamped, undefined);
    assert.equal((LadderFilter.prototype as unknown as Record<string, unknown>).setCutoffClamped, undefined);

    // No enumerable/own instance properties leaked
    for (const inst of [osc, svf, lad, env, lfo, alloc, synth, rng]) {
      assert.deepEqual(Object.keys(inst), []);
      assert.deepEqual(Object.getOwnPropertyNames(inst), []);
    }

    // Exported enum namespaces & returned configs/slots are frozen
    for (const e of [OscWaveform, FilterMode, AdsrStage, LfoWaveform, StealPolicy, FilterKind]) {
      assert.ok(Object.isFrozen(e));
    }
    assert.ok(Object.isFrozen(osc.config));
    assert.ok(Object.isFrozen(svf.config));
    assert.ok(Object.isFrozen(lad.config));
    assert.ok(Object.isFrozen(env.config));
    assert.ok(Object.isFrozen(lfo.config));
    assert.ok(Object.isFrozen(synth.config));
    assert.ok(Object.isFrozen(synth.config.ampAdsr));
    const slots = synth.voiceSlots();
    assert.ok(Object.isFrozen(slots));
    assert.ok(Object.isFrozen(slots[0]));

    // CWE-1321: Object.prototype pollution cannot supply missing config fields
    const proto = Object.prototype as Record<string, unknown>;
    const pollutedKeys = [
      "waveform",
      "freqHz",
      "dutyCycle",
      "unisonVoices",
      "detuneCents",
      "stereoSpread",
      "seed",
      "mode",
      "cutoffHz",
      "resonance",
      "drive",
      "attackSeconds",
      "decaySeconds",
      "sustainLevel",
      "releaseSeconds",
      "rateHz",
      "bipolar",
    ];
    try {
      proto.waveform = OscWaveform.Saw;
      proto.freqHz = 440.0;
      proto.dutyCycle = 0.5;
      proto.unisonVoices = 1;
      proto.detuneCents = 0.0;
      proto.stereoSpread = 0.5;
      proto.seed = 1n;
      proto.mode = FilterMode.Lowpass;
      proto.cutoffHz = 1000.0;
      proto.resonance = 0.25;
      proto.drive = 1.0;
      proto.attackSeconds = 0.01;
      proto.decaySeconds = 0.1;
      proto.sustainLevel = 0.7;
      proto.releaseSeconds = 0.1;
      proto.rateHz = 2.0;
      proto.bipolar = true;

      assert.throws(() => new PolyBlepOscillator(48_000.0, {} as PolyBlepOscConfig), InvalidInputError);
      assert.throws(() => new ZdfSvfFilter(48_000.0, {} as ReturnType<typeof defaultZdfSvfConfig>), InvalidInputError);
      assert.throws(() => new LadderFilter(48_000.0, {} as ReturnType<typeof defaultLadderFilterConfig>), InvalidInputError);
      assert.throws(() => new AdsrEnvelope(48_000.0, {} as ReturnType<typeof defaultAdsrConfig>), InvalidInputError);
      assert.throws(() => new Lfo(48_000.0, {} as ReturnType<typeof defaultLfoConfig>), InvalidInputError);
      assert.throws(() => new SubtractiveSynth(48_000.0, {} as SubtractiveSynthConfig), InvalidInputError);
    } finally {
      for (const k of pollutedKeys) {
        delete proto[k];
      }
    }

    // safeText & error constructors handle hostile values without throwing TypeError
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
      assert.equal(typeof new SynthError(bad as string, bad as string).message, "string");
      assert.equal(typeof new NonFiniteInputError(bad as string).field, "string");
      assert.equal(typeof new OutOfRangeError(bad as string, bad as string).detail, "string");
      assert.equal(typeof new ZeroDivisionError(bad as string).field, "string");
      assert.equal(typeof new ZeroDimensionError(bad as string).field, "string");
      assert.equal(typeof new LimitExceededError(bad as string, 2, 1).limit, "string");
      assert.equal(typeof new CheckedOverflowError(bad as string).field, "string");
      assert.equal(typeof new ShapeMismatchError(bad as string).detail, "string");
      assert.equal(typeof new InvalidInputError(bad as string).message, "string");
      assert.throws(() => validateFinite(bad as string, bad), InvalidInputError);
    }

    // Direct validator checks for non-numbers / negative safe integers / invalid seeds
    assert.throws(() => validateBlockFrames(-1), OutOfRangeError);
    assert.throws(() => validateBlockFrames(1.5), OutOfRangeError);
    assert.throws(() => validateBlockFrames("bad"), InvalidInputError);
    assert.throws(() => validateUnison(-1), OutOfRangeError);
    assert.throws(() => validateVoices(-1), OutOfRangeError);
    assert.throws(() => validateMidiChannel(-1), OutOfRangeError);
    assert.throws(() => validateMidiNote(-1), OutOfRangeError);
    assert.throws(() => validateOscFrequency(0.0, 48_000.0), ZeroDivisionError);
    assert.throws(() => validateFilterCutoff(0.0, 48_000.0), ZeroDivisionError);
  });

  it("Direct validator coverage and package/warrant invariants", () => {
    assert.equal(validateSampleRate(48_000.0), 48_000.0);
    assert.equal(validateOscFrequency(440.0, 48_000.0), 440.0);
    assert.equal(validateFilterCutoff(1000.0, 48_000.0), 1000.0);
    assert.equal(validateUnit("vel", 0.5), 0.5);
    assert.equal(validateMidiChannel(15), 15);
    assert.equal(validateMidiNote(127), 127);
    assert.throws(() => new SplitMix64(-1n), OutOfRangeError);
    assert.throws(() => new SplitMix64(-1), OutOfRangeError);
    assert.throws(() => new SplitMix64(Number.NaN), NonFiniteInputError);
    assert.throws(() => new SplitMix64("bad" as unknown as number), InvalidInputError);

    const pkgRoot = path.resolve(__dirname, "../..");
    const capJson = JSON.parse(fs.readFileSync(path.join(pkgRoot, "required_capabilities.json"), "utf-8"));
    assert.equal(capJson.package, "typescript/synth-subtractive");
    assert.deepEqual(capJson.capabilities, []);

    const pkgJson = JSON.parse(fs.readFileSync(path.join(pkgRoot, "package.json"), "utf-8"));
    assert.deepEqual(pkgJson.dependencies, {});

    const srcDir = path.join(pkgRoot, "src");
    const files = fs.readdirSync(srcDir).filter((f) => f.endsWith(".ts"));
    for (const f of files) {
      const code = fs.readFileSync(path.join(srcDir, f), "utf-8");
      assert.ok(!code.includes("node:"), `${f} must not use node: imports`);
      assert.ok(!code.includes("eval("), `${f} must not use eval(`);
      assert.ok(!code.includes("Function("), `${f} must not use Function(`);
      assert.ok(!code.includes("RegExp"), `${f} must not use RegExp`);
      assert.ok(!code.includes("\r\n"), `${f} must use LF line endings`);
    }

    const warrantPath = path.join(pkgRoot, "synth-subtractive.warrant");
    const warrantSource = fs.readFileSync(warrantPath, "utf-8");
    const parsed = parseWarrant(warrantSource);
    assert.equal(parsed.name, "synth_subtractive");
    assert.ok(parsed.operations.size > 0);
  });
});
