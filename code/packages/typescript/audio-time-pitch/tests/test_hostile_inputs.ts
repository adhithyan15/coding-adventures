import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  BeatAnchor,
  MAX_BEAT_ANCHORS,
  MAX_BUFFERED_INPUT_FRAMES,
  MAX_CHANNELS,
  MAX_FRAME_SIZE,
  MAX_INPUT_FRAMES,
  MAX_OUTPUT_FRAMES,
  MAX_SAMPLE_AMPLITUDE,
  MAX_SEARCH_WINDOW,
  MAX_WORK_BUDGET,
  PhaseVocoder,
  PhaseVocoderConfig,
  PitchShifter,
  PitchShifterConfig,
  RingFloat64,
  TimePitchConfig,
  TimePitchError,
  TimePitchMode,
  TimePitchProcessor,
  VarispeedResampler,
  WindowType,
  WorkBudget,
  WsolaConfig,
  WsolaTimeStretcher,
  beatSyncWarp,
  buildPeriodicWindow,
  canonicalizeInputSample,
  canonicalizeOutputSample,
  chargeWorkBudget,
  checkedInterleavedLen,
  checkedOutputFrames,
  checkedOutputFramesU64,
  checkedProjectedOutputFrames,
  checkedScaledFrames,
  clampSampleMicro,
  deinterleaveAndValidate,
  flushDenormal,
  flushSubnormalAbs,
  interleaveCanonicalOutput,
  irfftScalar,
  measurePeakFrequencyHz,
  rfftScalar,
  safeFormatValue,
  tempoRampWarp,
  validateBoolean,
  validateChannels,
  validateFiniteNonSubnormal,
  validateFloat64Array,
  validateFrameSize,
  validateInputFrames,
  validateIntNoBool,
  validatePitchMilli,
  validatePitchSemitones,
  validateSampleRate,
  validateSampleRateInt,
  validateSearchWindow,
  validateTimeRatio,
  validateTimeRatioMilli,
  validateTransientThreshold,
  varispeedRamp,
  varispeedResample,
} from "../src/index.js";

function expectErrorKind(fn: () => unknown, kind: string): TimePitchError {
  let caught: unknown;
  try {
    fn();
  } catch (err) {
    caught = err;
  }
  assert.ok(caught instanceof TimePitchError, `expected TimePitchError, got ${String(caught)}`);
  assert.equal(caught.kind, kind);
  return caught;
}

describe("AUD02 Hostile Inputs & Zero-CVE Security Hardening", () => {
  it("rejects NaN, +/-Inf, IEEE subnormals, booleans, and hostile objects (CWE-20)", () => {
    for (const bad of [
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
      true as unknown as number,
      false as unknown as number,
      "48000" as unknown as number,
      null as unknown as number,
      undefined as unknown as number,
      {} as unknown as number,
      Symbol("bad") as unknown as number,
    ]) {
      expectErrorKind(() => validateSampleRate(bad), "NonFiniteInput");
      expectErrorKind(() => validateTimeRatio(bad), "NonFiniteInput");
      expectErrorKind(() => validatePitchSemitones(bad), "NonFiniteInput");
      expectErrorKind(() => validateTransientThreshold(bad), "NonFiniteInput");
      expectErrorKind(() => canonicalizeInputSample(bad), "NonFiniteInput");
    }

    for (const sub of [5.0e-324, -5.0e-324, 1.0e-309, -1.0e-309]) {
      expectErrorKind(() => validateSampleRate(sub), "SubnormalInput");
      expectErrorKind(() => validateTimeRatio(sub), "SubnormalInput");
      expectErrorKind(() => validatePitchSemitones(sub), "SubnormalInput");
      expectErrorKind(() => validateTransientThreshold(sub), "SubnormalInput");
    }

    // -0.0 canonicalizes to +0.0 on valid zero-allowing scalar domains.
    assert.equal(Object.is(validateFiniteNonSubnormal("x", -0.0), 0.0), true);
    assert.equal(Object.is(validatePitchSemitones(-0.0), 0.0), true);
    assert.equal(Object.is(canonicalizeInputSample(-0.0), 0.0), true);
    assert.equal(Object.is(canonicalizeInputSample(-5.0e-324), 0.0), true);

    // Non-finite outputs fail closed.
    expectErrorKind(() => canonicalizeOutputSample(Number.NaN), "NonFiniteOutput");
    expectErrorKind(() => canonicalizeOutputSample(Number.POSITIVE_INFINITY), "NonFiniteOutput");
  });

  it("checks raw numeric bounds BEFORE FTZ canonicalization (CWE-20)", () => {
    expectErrorKind(() => canonicalizeInputSample(MAX_SAMPLE_AMPLITUDE + 1.0), "OutOfRange");
    expectErrorKind(() => canonicalizeInputSample(-MAX_SAMPLE_AMPLITUDE - 1.0), "OutOfRange");
    expectErrorKind(() => validateSampleRate(7_999.9), "OutOfRange");
    expectErrorKind(() => validateSampleRate(384_000.1), "OutOfRange");
    expectErrorKind(() => validateSampleRateInt(7_999), "OutOfRange");
    expectErrorKind(() => validateSampleRateInt(384_001), "OutOfRange");
    expectErrorKind(() => validateTimeRatio(0.249), "OutOfRange");
    expectErrorKind(() => validateTimeRatio(4.001), "OutOfRange");
    expectErrorKind(() => validateTimeRatioMilli(249), "OutOfRange");
    expectErrorKind(() => validateTimeRatioMilli(4_001), "OutOfRange");
    expectErrorKind(() => validatePitchSemitones(-24.1), "OutOfRange");
    expectErrorKind(() => validatePitchSemitones(24.1), "OutOfRange");
    expectErrorKind(() => validatePitchMilli(-24_001), "OutOfRange");
    expectErrorKind(() => validatePitchMilli(24_001), "OutOfRange");
    expectErrorKind(() => validateTransientThreshold(0.99), "OutOfRange");
    expectErrorKind(() => validateTransientThreshold(20.01), "OutOfRange");
    expectErrorKind(() => validateChannels(-1), "OutOfRange");
    expectErrorKind(() => validateFrameSize(-1), "OutOfRange");
    expectErrorKind(() => validateFrameSize(32), "OutOfRange");
    expectErrorKind(() => validateSearchWindow(-1), "OutOfRange");
    expectErrorKind(() => validateInputFrames(-1), "OutOfRange");
  });

  it("enforces zero-division, zero-dimension, and invalid integer/boolean checks (CWE-369)", () => {
    expectErrorKind(() => validateSampleRate(0.0), "ZeroDivision");
    expectErrorKind(() => validateSampleRate(-0.0), "ZeroDivision");
    expectErrorKind(() => validateSampleRateInt(0), "ZeroDivision");
    expectErrorKind(() => validateTimeRatio(0.0), "ZeroDivision");
    expectErrorKind(() => validateTimeRatio(-0.0), "ZeroDivision");
    expectErrorKind(() => validateTimeRatioMilli(0), "ZeroDivision");
    expectErrorKind(() => checkedOutputFramesU64(48_000, 0), "ZeroDivision");

    expectErrorKind(() => validateChannels(0), "ZeroDimension");
    expectErrorKind(() => validateFrameSize(0), "ZeroDimension");

    expectErrorKind(() => validateFrameSize(1_000), "InvalidParameter");
    expectErrorKind(() => validateIntNoBool("x", 1.5), "InvalidParameter");
    expectErrorKind(() => validateIntNoBool("x", true), "InvalidParameter");
    expectErrorKind(() => validateIntNoBool("x", Number.MAX_SAFE_INTEGER + 1), "InvalidParameter");
    expectErrorKind(() => validateBoolean("flag", 1), "InvalidParameter");
  });

  it("enforces resource caps and checked arithmetic bounds (CWE-190 / CWE-400 / CWE-789)", () => {
    expectErrorKind(() => validateChannels(MAX_CHANNELS + 1), "LimitExceeded");
    expectErrorKind(() => validateFrameSize(MAX_FRAME_SIZE + 1), "LimitExceeded");
    expectErrorKind(() => validateSearchWindow(MAX_SEARCH_WINDOW + 1), "LimitExceeded");
    expectErrorKind(() => validateInputFrames(MAX_INPUT_FRAMES + 1), "LimitExceeded");
    expectErrorKind(() => checkedOutputFramesU64(MAX_INPUT_FRAMES + 1, 1_000), "LimitExceeded");
    expectErrorKind(() => checkedOutputFramesU64(MAX_INPUT_FRAMES, 4_001), "OutOfRange");
    expectErrorKind(() => checkedScaledFrames(MAX_INPUT_FRAMES, 4.0, 4.0), "LimitExceeded");
    expectErrorKind(() => checkedProjectedOutputFrames(MAX_BUFFERED_INPUT_FRAMES + 1, 1.0, 4.0), "LimitExceeded");
    expectErrorKind(() => checkedInterleavedLen(Number.MAX_SAFE_INTEGER, 2), "CheckedOverflow");
    expectErrorKind(() => checkedInterleavedLen(-1, 2), "OutOfRange");
  });

  it("hardens WorkBudget against NaN/Inf/float/negative/unsafe-int and zeroes remaining on exhaustion", () => {
    for (const bad of [
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
      1.5,
      -1,
      Number.MAX_SAFE_INTEGER + 1,
      "10" as unknown as number,
    ]) {
      expectErrorKind(() => new WorkBudget(bad), "InvalidParameter");
    }

    const wb = new WorkBudget(100);
    for (const badCost of [
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
      0.5,
      Number.MAX_SAFE_INTEGER + 1,
    ]) {
      expectErrorKind(() => wb.charge(badCost), "InvalidParameter");
    }
    expectErrorKind(() => wb.charge(-1), "OutOfRange");
    assert.equal(wb.remaining(), 100);

    wb.charge(40);
    assert.equal(wb.remaining(), 60);
    expectErrorKind(() => wb.charge(61), "LimitExceeded");
    assert.equal(wb.remaining(), 0);
    expectErrorKind(() => wb.charge(1), "LimitExceeded");
    assert.equal(chargeWorkBudget(100, 100), 0);
    expectErrorKind(() => chargeWorkBudget(100, 101), "LimitExceeded");
    expectErrorKind(() => chargeWorkBudget(-1, 0), "OutOfRange");
  });

  it("safely formats hostile values without throwing (CWE-20)", () => {
    assert.equal(safeFormatValue(null), "null");
    assert.equal(safeFormatValue(undefined), "undefined");
    assert.equal(safeFormatValue(Symbol("x")), "Symbol(x)");
    assert.equal(safeFormatValue(Object.create(null)), "[object Object]");
    const throwingToString = {
      toString(): string {
        throw new Error("boom");
      },
    };
    assert.equal(safeFormatValue(throwingToString), "[object Object]");
    const throwingTag = {};
    Object.defineProperty(throwingTag, Symbol.toStringTag, {
      get(): string {
        throw new Error("tag boom");
      },
    });
    assert.equal(safeFormatValue(throwingTag), "[object unknown]");
    const longStr = "a".repeat(200);
    assert.equal(safeFormatValue(longStr).length, 131);
  });

  it("rejects prototype-spoofed Float64Arrays, wrong TypedArrays, sparse arrays, and bad shapes", () => {
    const spoofed: number[] = [];
    Object.setPrototypeOf(spoofed, Float64Array.prototype);
    expectErrorKind(() => validateFloat64Array(spoofed), "InvalidParameter");
    expectErrorKind(() => validateFloat64Array(new Float64Array(10), "samples", 5), "LimitExceeded");

    for (const badAudio of [
      spoofed,
      new Uint8Array(8),
      new Int32Array(8),
      new DataView(new ArrayBuffer(8)),
      "not-audio",
      null,
      { length: 4, 0: 0, 1: 0, 2: 0, 3: 0 },
    ]) {
      expectErrorKind(
        () => WsolaTimeStretcher.renderOffline({ channels: 1 }, badAudio as unknown as Float64Array),
        "ShapeMismatch",
      );
    }

    // Sparse array hole fails closed as NonFiniteInput.
    const sparse: number[] = [0.1, 0.2, 0.3];
    delete sparse[1];
    expectErrorKind(() => WsolaTimeStretcher.renderOffline({ channels: 1 }, sparse), "NonFiniteInput");

    // Odd length for stereo fails with ShapeMismatch.
    expectErrorKind(
      () => WsolaTimeStretcher.renderOffline({ channels: 2 }, new Float64Array(3)),
      "ShapeMismatch",
    );
  });

  it("rejects invalid FFT inputs and RingFloat64 out-of-bounds accesses", () => {
    expectErrorKind(() => rfftScalar(new Float64Array(100)), "DspBackendError");
    expectErrorKind(() => rfftScalar(new Float64Array([Number.NaN, 0])), "DspBackendError");
    expectErrorKind(() => irfftScalar(new Float64Array(6), 6), "DspBackendError");
    expectErrorKind(() => irfftScalar(new Float64Array(4), 8), "DspBackendError");
    expectErrorKind(() => irfftScalar(new Float64Array([0, 0, Number.POSITIVE_INFINITY, 0]), 2), "DspBackendError");

    const ring = new RingFloat64(16);
    expectErrorKind(() => ring.popLeft(), "OutOfRange");
    expectErrorKind(() => ring.at(0), "OutOfRange");
    expectErrorKind(() => ring.copySlice(0, 1, new Float64Array(1)), "OutOfRange");
  });

  it("guarantees atomic rollback on error for WsolaTimeStretcher and PhaseVocoder", () => {
    const cleanChunk = new Float64Array(1_024);
    for (let i = 0; i < cleanChunk.length; i++) {
      cleanChunk[i] = 0.4 * Math.sin((2.0 * Math.PI * 440.0 * i) / 48_000.0);
    }
    const poisoned = new Float64Array(cleanChunk);
    poisoned[700] = Number.NaN;

    const w1 = new WsolaTimeStretcher({ channels: 1, timeRatio: 1.5, frameSize: 512, searchWindow: 128 });
    const w2 = new WsolaTimeStretcher({ channels: 1, timeRatio: 1.5, frameSize: 512, searchWindow: 128 });
    const a1 = w1.process(cleanChunk);
    const a2 = w2.process(cleanChunk);
    assert.deepEqual(a1, a2);

    expectErrorKind(() => w1.process(poisoned), "NonFiniteInput");
    assert.equal(w1.totalInFrames(), w2.totalInFrames());
    assert.equal(w1.totalOutFrames(), w2.totalOutFrames());
    assert.deepEqual(w1.process(cleanChunk), w2.process(cleanChunk));
    assert.deepEqual(w1.flush(), w2.flush());

    const pv1 = new PhaseVocoder({ channels: 1, timeRatio: 1.5, pitchSemitones: 5.0, frameSize: 512 });
    const pv2 = new PhaseVocoder({ channels: 1, timeRatio: 1.5, pitchSemitones: 5.0, frameSize: 512 });
    pv1.process(cleanChunk);
    pv2.process(cleanChunk);
    expectErrorKind(() => pv1.process(poisoned), "NonFiniteInput");
    assert.equal(pv1.totalInFrames(), pv2.totalInFrames());
    assert.deepEqual(pv1.process(cleanChunk), pv2.process(cleanChunk));
    assert.deepEqual(pv1.flush(), pv2.flush());
  });

  it("rejects hostile configurations, beatSyncWarp anchors, peak calls, and WAV limits", () => {
    expectErrorKind(() => new WsolaConfig(null as unknown as WsolaConfig), "InvalidParameter");
    expectErrorKind(() => new WsolaTimeStretcher("bad" as unknown as WsolaConfig), "InvalidParameter");
    expectErrorKind(() => new PhaseVocoderConfig([] as unknown as PhaseVocoderConfig), "InvalidParameter");
    expectErrorKind(() => new PhaseVocoder("bad" as unknown as PhaseVocoderConfig), "InvalidParameter");
    expectErrorKind(
      () => new PhaseVocoderConfig({ window: "BadWindow" as WindowType }).validate(),
      "InvalidParameter",
    );
    expectErrorKind(() => new PhaseVocoderConfig({ cepstralOrder: 3 }).validate(), "OutOfRange");
    expectErrorKind(() => new PhaseVocoderConfig({ cepstralOrder: 129 }).validate(), "OutOfRange");
    expectErrorKind(() => new PitchShifterConfig(null as unknown as PitchShifterConfig), "InvalidParameter");
    expectErrorKind(() => new TimePitchConfig(null as unknown as TimePitchConfig), "InvalidParameter");
    expectErrorKind(() => new TimePitchProcessor("bad" as unknown as TimePitchConfig), "InvalidParameter");
    expectErrorKind(
      () => new TimePitchConfig({ mode: "Invalid" as TimePitchMode }).validate(),
      "InvalidParameter",
    );
    expectErrorKind(
      () => new TimePitchConfig({ window: "BadWindow" as WindowType }).validate(),
      "InvalidParameter",
    );
    expectErrorKind(
      () => new TimePitchConfig({ cepstralOrder: 2 }).validate(),
      "OutOfRange",
    );
    expectErrorKind(
      () => new TimePitchConfig({ mode: TimePitchMode.Wsola, pitchSemitones: 2.0 }).validate(),
      "InvalidParameter",
    );
    expectErrorKind(() => new PitchShifter("bad" as unknown as PitchShifterConfig), "InvalidParameter");
    expectErrorKind(() => new VarispeedResampler(0, 1, 1.0), "ZeroDivision");

    expectErrorKind(() => new BeatAnchor(-1, 0), "OutOfRange");
    expectErrorKind(() => new BeatAnchor(0, MAX_OUTPUT_FRAMES + 1), "OutOfRange");
    expectErrorKind(() => beatSyncWarp(new Float64Array(512), 1, "bad" as unknown as BeatAnchor[]), "InvalidParameter");
    expectErrorKind(() => beatSyncWarp(new Float64Array(512), 1, [new BeatAnchor(0, 0)]), "InvalidParameter");

    const tooManyAnchors = Array.from({ length: MAX_BEAT_ANCHORS + 1 }, (_, i) => new BeatAnchor(i, i));
    expectErrorKind(() => beatSyncWarp(new Float64Array(5_000), 1, tooManyAnchors), "LimitExceeded");

    expectErrorKind(
      () => beatSyncWarp(new Float64Array(512), 1, [new BeatAnchor(10, 0), new BeatAnchor(512, 512)]),
      "InvalidParameter",
    );
    expectErrorKind(
      () => beatSyncWarp(new Float64Array(512), 1, [new BeatAnchor(0, 0), new BeatAnchor(400, 400)]),
      "InvalidParameter",
    );
    expectErrorKind(
      () => beatSyncWarp(new Float64Array(512), 1, [new BeatAnchor(0, 0), new BeatAnchor(256, 256), new BeatAnchor(256, 512)]),
      "InvalidParameter",
    );
    expectErrorKind(
      () => beatSyncWarp(new Float64Array(512), 1, [new BeatAnchor(0, 0), new BeatAnchor(512, 3_000)]),
      "OutOfRange",
    );
    expectErrorKind(
      () => tempoRampWarp(new Float64Array(512), 1, 1.0, 1.5, "bad" as unknown as Record<string, number>),
      "InvalidParameter",
    );
    expectErrorKind(() => varispeedResample(new Float64Array(512), 1, 0.0), "ZeroDivision");
    expectErrorKind(() => varispeedRamp(new Float64Array(512), 1, 0.1, 1.0), "OutOfRange");

    expectErrorKind(() => measurePeakFrequencyHz(new Float64Array(100), 48_000, 512), "InvalidParameter");
    expectErrorKind(
      () => measurePeakFrequencyHz(new Float64Array(MAX_INPUT_FRAMES + 1), 48_000, 512),
      "LimitExceeded",
    );

    expectErrorKind(
      () => TimePitchProcessor.renderOfflineWav({ sampleRateHz: 48_000, channels: 1 }, new Float64Array(0)),
      "PcmExportError",
    );
    expectErrorKind(
      () => TimePitchProcessor.renderOfflineWav({ sampleRateHz: 48_000, channels: 9 }, new Float64Array(90)),
      "PcmExportError",
    );
    expectErrorKind(
      () => TimePitchProcessor.renderOfflineWav({ sampleRateHz: 384_000, channels: 1 }, new Float64Array(128)),
      "PcmExportError",
    );
    expectErrorKind(
      () => TimePitchProcessor.renderOfflineWav({ sampleRateHz: 44_100.5, channels: 1 }, new Float64Array(128)),
      "PcmExportError",
    );
    expectErrorKind(
      () =>
        TimePitchProcessor.renderOfflineWav(
          { sampleRateHz: 192_000, channels: 8, timeRatio: 4.0 },
          new Float64Array(100_000 * 8),
        ),
      "PcmExportError",
    );
    expectErrorKind(
      () =>
        TimePitchProcessor.renderOfflineWav(
          { sampleRateHz: 8_000, channels: 1, timeRatio: 4.0 },
          new Float64Array(150_000),
        ),
      "PcmExportError",
    );

    assert.equal(clampSampleMicro(0), 0);
    assert.equal(flushSubnormalAbs(0, 10), 0);
    expectErrorKind(() => flushSubnormalAbs(-1, 10), "OutOfRange");
  });

  it("blocks prototype-chain leakage, forbidden keys, and array holes (Finding #5 / CWE-1321)", () => {
    const protoInherited = Object.create({ timeRatio: 999, frameSize: 999 }) as Record<string, unknown>;
    expectErrorKind(() => new WsolaConfig(protoInherited), "InvalidParameter");
    expectErrorKind(() => new PhaseVocoderConfig(protoInherited), "InvalidParameter");
    expectErrorKind(() => new PitchShifterConfig(protoInherited), "InvalidParameter");
    expectErrorKind(() => new TimePitchConfig(protoInherited), "InvalidParameter");
    expectErrorKind(() => tempoRampWarp(new Float64Array(512), 1, 1.0, 1.5, protoInherited), "InvalidParameter");
    expectErrorKind(
      () => beatSyncWarp(new Float64Array(512), 1, [new BeatAnchor(0, 0), new BeatAnchor(512, 512)], protoInherited),
      "InvalidParameter",
    );

    const fakeWsolaCfg = Object.create(WsolaConfig.prototype);
    const fakePvCfg = Object.create(PhaseVocoderConfig.prototype);
    const fakePsCfg = Object.create(PitchShifterConfig.prototype);
    const fakeTpCfg = Object.create(TimePitchConfig.prototype);
    const fakeAnchor = Object.create(BeatAnchor.prototype);
    expectErrorKind(() => new WsolaTimeStretcher(fakeWsolaCfg), "InvalidParameter");
    expectErrorKind(() => new PhaseVocoder(fakePvCfg), "InvalidParameter");
    expectErrorKind(() => new PitchShifter(fakePsCfg), "InvalidParameter");
    expectErrorKind(() => new TimePitchProcessor(fakeTpCfg), "InvalidParameter");
    expectErrorKind(
      () => beatSyncWarp(new Float64Array(512), 1, [new BeatAnchor(0, 0), fakeAnchor]),
      "InvalidParameter",
    );

    const jsonProto = JSON.parse('{"__proto__":{"timeRatio":999}}') as Record<string, unknown>;
    expectErrorKind(() => new WsolaConfig(jsonProto), "InvalidParameter");
    expectErrorKind(() => new WsolaConfig({ constructor: 1 } as unknown as WsolaConfig), "InvalidParameter");
    expectErrorKind(() => new WsolaConfig({ prototype: 1 } as unknown as WsolaConfig), "InvalidParameter");

    const objProto = Object.prototype as Record<string, unknown>;
    const arrProto = Array.prototype as unknown as Record<number, unknown>;
    try {
      objProto.timeRatio = 999;
      objProto.frameSize = 999;
      arrProto[1] = 0.5;

      const wCfg = new WsolaConfig({});
      assert.equal(wCfg.timeRatio, 1.0);
      assert.equal(wCfg.frameSize, 1_024);

      const pvCfg = new PhaseVocoderConfig({});
      assert.equal(pvCfg.timeRatio, 1.0);
      assert.equal(pvCfg.frameSize, 1_024);

      const psCfg = new PitchShifterConfig({});
      assert.equal(psCfg.frameSize, 1_024);

      const tpCfg = new TimePitchConfig({});
      assert.equal(tpCfg.timeRatio, 1.0);
      assert.equal(tpCfg.frameSize, 1_024);

      const trOut = tempoRampWarp(new Float64Array(512), 1, 1.0, 1.2, {});
      assert.ok(trOut.length > 0);

      const sparseAudio: number[] = [0.1, 0.2, 0.3, 0.4];
      delete sparseAudio[1];
      expectErrorKind(() => WsolaTimeStretcher.renderOffline({ channels: 1 }, sparseAudio), "NonFiniteInput");
      expectErrorKind(() => rfftScalar(sparseAudio), "DspBackendError");

      const sparseSpec: number[] = [0, 0, 0, 0];
      delete sparseSpec[1];
      expectErrorKind(() => irfftScalar(sparseSpec, 2), "DspBackendError");

      const sparseLong = new Array<number>(64).fill(0.1);
      delete sparseLong[1];
      expectErrorKind(() => measurePeakFrequencyHz(sparseLong, 48_000, 64), "NonFiniteInput");

      const sparseAnchors: BeatAnchor[] = [new BeatAnchor(0, 0), new BeatAnchor(256, 256), new BeatAnchor(512, 512)];
      delete sparseAnchors[1];
      expectErrorKind(() => beatSyncWarp(new Float64Array(512), 1, sparseAnchors), "InvalidParameter");
    } finally {
      delete objProto.timeRatio;
      delete objProto.frameSize;
      delete arrProto[1];
    }
  });

  it("validates in constructors and Object.freezes all Configs, .config(), and BeatAnchor (Finding #6 / CWE-20, CWE-374)", () => {
    expectErrorKind(() => new WsolaConfig({ timeRatio: 999 }), "OutOfRange");
    expectErrorKind(() => new PhaseVocoderConfig({ frameSize: 1_000 }), "InvalidParameter");
    expectErrorKind(() => new PitchShifterConfig({ pitchSemitones: 50 }), "OutOfRange");
    expectErrorKind(() => new TimePitchConfig({ channels: 99 }), "LimitExceeded");

    const wCfg = new WsolaConfig();
    const pvCfg = new PhaseVocoderConfig();
    const psCfg = new PitchShifterConfig();
    const tpCfg = new TimePitchConfig();
    const anchor = new BeatAnchor(0, 0);

    assert.equal(Object.isFrozen(wCfg), true);
    assert.equal(Object.isFrozen(pvCfg), true);
    assert.equal(Object.isFrozen(psCfg), true);
    assert.equal(Object.isFrozen(tpCfg), true);
    assert.equal(Object.isFrozen(anchor), true);

    assert.equal(Object.isFrozen(wCfg.validate()), true);
    assert.equal(Object.isFrozen(pvCfg.validate()), true);
    assert.equal(Object.isFrozen(psCfg.validate()), true);
    assert.equal(Object.isFrozen(tpCfg.validate()), true);

    const w = new WsolaTimeStretcher({ channels: 1 });
    assert.equal(Object.isFrozen(w.config()), true);
    assert.throws(() => {
      (w.config() as { channels: number }).channels = 4;
    }, TypeError);
    assert.equal(w.config().channels, 1);

    const pv = new PhaseVocoder({ channels: 1 });
    assert.equal(Object.isFrozen(pv.config()), true);
    assert.throws(() => {
      (pv.config() as { channels: number }).channels = 4;
    }, TypeError);
    assert.equal(pv.config().channels, 1);
  });

  it("snapshots caller audio once to defeat getter TOCTOU double-reads (Finding #7 / CWE-367)", () => {
    function makeSingleReadArray(len: number): { arr: number[]; getReads: () => number } {
      let reads = 0;
      const arr = new Array<number>(len).fill(0.05);
      Object.defineProperty(arr, 0, {
        configurable: true,
        enumerable: true,
        get(): number {
          reads += 1;
          if (reads > 1) {
            throw new Error("TOCTOU double read detected");
          }
          return 0.1;
        },
      });
      return { arr, getReads: () => reads };
    }

    const r1 = makeSingleReadArray(512);
    const outRamp = tempoRampWarp(r1.arr, 1, 1.0, 1.25, {
      sampleRateHz: 48_000,
      frameSize: 256,
      searchWindow: 64,
    });
    assert.equal(r1.getReads(), 1);
    assert.ok(outRamp.length > 0);

    const r2 = makeSingleReadArray(512);
    const outBeat = beatSyncWarp(
      r2.arr,
      1,
      [new BeatAnchor(0, 0), new BeatAnchor(512, 640)],
      { sampleRateHz: 48_000, frameSize: 256, searchWindow: 64 },
    );
    assert.equal(r2.getReads(), 1);
    assert.equal(outBeat.length, 640);

    const r3 = makeSingleReadArray(512);
    const wav = TimePitchProcessor.renderOfflineWav(
      {
        mode: TimePitchMode.Wsola,
        sampleRateHz: 48_000,
        channels: 1,
        timeRatio: 1.25,
        frameSize: 256,
        searchWindow: 64,
      },
      r3.arr,
    );
    assert.equal(r3.getReads(), 1);
    assert.ok(wav.length > 44);
  });

  it("enforces MAX_WORK_BUDGET cap, validates budget type, and shares WorkBudget in renderOffline (Finding #8)", () => {
    expectErrorKind(() => new WorkBudget(MAX_WORK_BUDGET + 1), "LimitExceeded");

    const w = new WsolaTimeStretcher({ channels: 1, frameSize: 256, searchWindow: 64 });
    const pv = new PhaseVocoder({ channels: 1, frameSize: 256 });
    const ps = new PitchShifter({ channels: 1, frameSize: 256 });
    const sig = new Float64Array(256);
    const spec = rfftScalar(sig);
    const fakeBudget = Object.create(WorkBudget.prototype) as WorkBudget;

    for (const badBudget of [
      null,
      undefined,
      123,
      { charge(): void {} },
      fakeBudget,
    ] as unknown as WorkBudget[]) {
      expectErrorKind(() => w.processWithBudget(sig, badBudget), "InvalidParameter");
      expectErrorKind(() => w.flushWithBudget(badBudget), "InvalidParameter");
      expectErrorKind(() => pv.processWithBudget(sig, badBudget), "InvalidParameter");
      expectErrorKind(() => pv.flushWithBudget(badBudget), "InvalidParameter");
      expectErrorKind(() => ps.processWithBudget(sig, badBudget), "InvalidParameter");
      expectErrorKind(() => ps.flushWithBudget(badBudget), "InvalidParameter");
      expectErrorKind(() => deinterleaveAndValidate(sig, 1, badBudget), "InvalidParameter");
      expectErrorKind(() => interleaveCanonicalOutput([sig], 256, 1, badBudget), "InvalidParameter");
      if (badBudget !== undefined) {
        expectErrorKind(() => rfftScalar(sig, badBudget), "InvalidParameter");
        expectErrorKind(() => irfftScalar(spec, 256, badBudget), "InvalidParameter");
      }
    }

    const tinyBudget = new WorkBudget(2_000);
    w.processWithBudget(sig, tinyBudget);
    assert.ok(tinyBudget.remaining() > 0 && tinyBudget.remaining() < 2_000);
    expectErrorKind(() => w.flushWithBudget(tinyBudget), "LimitExceeded");
    assert.equal(tinyBudget.remaining(), 0);

    const psOut = PitchShifter.renderOffline({ channels: 1, pitchSemitones: 2, frameSize: 256 }, new Float64Array(1_024));
    assert.equal(psOut.length, 1_024);
  });

  it("hardens buildPeriodicWindow, RingFloat64, flushDenormal, checked*Frames, and interleaveCanonicalOutput (Finding #9)", () => {
    expectErrorKind(() => buildPeriodicWindow("Bad" as WindowType, 64), "InvalidParameter");
    expectErrorKind(() => buildPeriodicWindow(WindowType.Hann, 0), "ZeroDimension");
    expectErrorKind(() => buildPeriodicWindow(WindowType.Hann, 32), "OutOfRange");
    expectErrorKind(() => buildPeriodicWindow(WindowType.Hann, 1_000), "InvalidParameter");
    expectErrorKind(() => buildPeriodicWindow(WindowType.Hann, MAX_FRAME_SIZE * 2), "LimitExceeded");
    expectErrorKind(() => buildPeriodicWindow(WindowType.Hann, Number.NaN), "InvalidParameter");
    assert.equal(buildPeriodicWindow(WindowType.Hann, 64).length, 64);

    expectErrorKind(() => new RingFloat64(0), "OutOfRange");
    expectErrorKind(() => new RingFloat64(-1), "OutOfRange");
    expectErrorKind(() => new RingFloat64(MAX_OUTPUT_FRAMES + 1), "LimitExceeded");
    expectErrorKind(() => new RingFloat64(Number.NaN), "InvalidParameter");
    expectErrorKind(() => new RingFloat64(true as unknown as number), "InvalidParameter");

    const ring = new RingFloat64(16);
    expectErrorKind(() => ring.at(Number.NaN), "InvalidParameter");
    expectErrorKind(() => ring.at(true as unknown as number), "InvalidParameter");
    expectErrorKind(() => ring.at(-1), "OutOfRange");
    expectErrorKind(() => ring.push(Number.NaN), "NonFiniteInput");
    expectErrorKind(() => ring.push(true as unknown as number), "NonFiniteInput");
    expectErrorKind(() => ring.push(MAX_SAMPLE_AMPLITUDE + 1), "OutOfRange");
    expectErrorKind(() => ring.extendFrom("bad" as unknown as Float64Array), "ShapeMismatch");
    expectErrorKind(() => ring.extendFrom([0.1, Number.NaN]), "NonFiniteInput");
    const sparseRingArr: number[] = [0.1, 0.2];
    delete sparseRingArr[1];
    expectErrorKind(() => ring.extendFrom(sparseRingArr), "NonFiniteInput");
    expectErrorKind(() => ring.extendFrom(new Float64Array(MAX_OUTPUT_FRAMES + 1)), "LimitExceeded");

    ring.extendZeros(0);
    expectErrorKind(() => ring.extendZeros(-1), "OutOfRange");
    expectErrorKind(() => ring.extendZeros(Number.NaN), "InvalidParameter");
    expectErrorKind(() => ring.extendZeros(MAX_OUTPUT_FRAMES + 1), "LimitExceeded");
    expectErrorKind(() => ring.dropLeft(-1), "OutOfRange");
    expectErrorKind(() => ring.dropLeft(Number.NaN), "InvalidParameter");
    expectErrorKind(() => ring.dropLeft(MAX_OUTPUT_FRAMES * 2 + 1), "LimitExceeded");

    ring.extendFrom([1, 2, 3]);
    const dst = new Float64Array(2);
    ring.copySlice(0, 0, dst, 0);
    expectErrorKind(() => ring.copySlice(Number.NaN, 1, dst, 0), "InvalidParameter");
    expectErrorKind(() => ring.copySlice(0, 1, [] as unknown as Float64Array, 0), "InvalidParameter");
    expectErrorKind(() => ring.copySlice(-1, 1, dst, 0), "OutOfRange");
    expectErrorKind(() => ring.copySlice(0, 3, dst, 0), "OutOfRange");

    expectErrorKind(() => flushDenormal("evil" as unknown as number), "NonFiniteInput");
    expectErrorKind(() => flushDenormal(true as unknown as number), "NonFiniteInput");
    assert.equal(flushDenormal(Number.NaN), 0.0);

    expectErrorKind(() => checkedScaledFrames(100, 1.0, Number.NaN), "NonFiniteInput");
    expectErrorKind(() => checkedScaledFrames(100, 1.0, 0), "OutOfRange");
    expectErrorKind(() => checkedScaledFrames(100, Number.NaN, 4.0), "NonFiniteInput");
    expectErrorKind(() => checkedScaledFrames(100, 0, 4.0), "OutOfRange");
    expectErrorKind(() => checkedProjectedOutputFrames(Number.NaN, 1.0, 4.0), "InvalidParameter");
    expectErrorKind(() => checkedProjectedOutputFrames(-1, 1.0, 4.0), "OutOfRange");
    expectErrorKind(() => checkedProjectedOutputFrames(100, 1.0, Number.NaN), "NonFiniteInput");
    expectErrorKind(() => checkedProjectedOutputFrames(100, 1.0, 0), "OutOfRange");
    expectErrorKind(() => checkedProjectedOutputFrames(100, Number.NaN, 4.0), "NonFiniteInput");
    expectErrorKind(() => checkedProjectedOutputFrames(100, 0, 4.0), "OutOfRange");

    const wb = new WorkBudget();
    expectErrorKind(() => interleaveCanonicalOutput([], -1, 1, wb), "OutOfRange");
    expectErrorKind(
      () => interleaveCanonicalOutput("bad" as unknown as Float64Array[], 0, 1, wb),
      "ShapeMismatch",
    );
    expectErrorKind(() => interleaveCanonicalOutput([], 0, 1, wb), "ShapeMismatch");
    const sparsePlanar: Float64Array[] = [new Float64Array(4)];
    delete sparsePlanar[0];
    expectErrorKind(() => interleaveCanonicalOutput(sparsePlanar, 4, 1, wb), "ShapeMismatch");
    expectErrorKind(
      () => interleaveCanonicalOutput([[0, 1, 2, 3]] as unknown as Float64Array[], 4, 1, wb),
      "ShapeMismatch",
    );
    expectErrorKind(
      () => interleaveCanonicalOutput([new Float64Array(2)], 4, 1, wb),
      "ShapeMismatch",
    );
    expectErrorKind(
      () => interleaveCanonicalOutput([new Float64Array(4)], MAX_OUTPUT_FRAMES + 1, 1, wb),
      "LimitExceeded",
    );
  });
});
