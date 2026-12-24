import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  AudioRegion,
  BiquadCoeffs,
  BiquadState,
  ChannelWeights,
  ClipRegion,
  KWeightingFilter,
  LoudnessConfig,
  MAX_CHANNELS,
  MAX_FEATHER_BINS,
  MAX_FEATHER_FRAMES,
  MAX_FFT_SIZE,
  MAX_HPSS_KERNEL,
  MAX_INPUT_FRAMES,
  MAX_MASKS,
  MAX_OUTPUT_FRAMES,
  MAX_SAMPLE_AMPLITUDE,
  MAX_SPOT_RADIUS,
  MAX_WORK_BUDGET,
  OnsetConfig,
  SUBNORMAL_THRESHOLD,
  SpectralConfig,
  SpectralEditorError,
  SpectralMask,
  SpectralRegion,
  SpectralSpotHeal,
  TruncateSilenceConfig,
  WorkBudget,
  applySpectralMasks,
  applySpectralMasksBlockInplace,
  applySpotHeal,
  canonicalizeSample,
  canonicalizeScalar,
  chargeWorkBudget,
  finalizeBiquad,
  findClipping,
  findOnsets,
  findSilence,
  findSound,
  finishOutputSample,
  flushDenormalUnchecked,
  hpss,
  irfftScalar,
  measureLoudness,
  measureLoudnessWithBudget,
  measureTruePeak4x,
  neumaierAdd,
  normalizeLufs,
  normalizeLufsInplace,
  phaseCorrelation,
  resolveChannelWeights,
  rfftScalar,
  safeFormatValue,
  safeText,
  spectralFreeze,
  spectralMorph,
  truncateSilence,
  validateChannels,
  validateClipThresholdMilli,
  validateFeatherBins,
  validateFeatherFrames,
  validateFiniteRange,
  validateInputFrames,
  validateMaskCount,
  validateMaskGainCdb,
  validateMinRun,
  validateOutputFrames,
  validatePositiveNonzero,
  validateSampleRate,
  validateSampleRateInt,
  validateSpectralRegionFrames,
  validateSpotRadius,
  verifyBiquadPoles,
  writeBackBlockInplace,
} from "../src/index.js";

function assertErrorKind(fn: () => unknown, kind: string): void {
  let caught: unknown;
  try {
    fn();
  } catch (err) {
    caught = err;
  }
  assert.ok(
    caught instanceof SpectralEditorError,
    `expected SpectralEditorError, got ${String(caught)}`,
  );
  assert.equal(caught.kind, kind);
}

describe("AUD04 Hostile Inputs & Zero-CVE Security Hardening", () => {
  it("enforces raw-bounds-before-FTZ and canonicalizes -0.0 and subnormals (CWE-20)", () => {
    for (const negTiny of [-5.0e-324, -1.0e-35, -1.0e-31]) {
      assertErrorKind(
        () => validateFiniteRange("v", negTiny, 0.0, 1.0),
        "InvalidParameter",
      );
      assertErrorKind(
        () => validatePositiveNonzero("v", negTiny, 0.0, 1.0),
        "InvalidParameter",
      );
      assertErrorKind(
        () => new SpectralRegion(0, 10, negTiny, 100.0),
        "InvalidParameter",
      );
    }

    // Valid -0.0 and subnormals flush to +0.0
    for (const tiny of [-0.0, 0.0, 1.0e-35, 5.0e-324]) {
      assert.ok(Object.is(canonicalizeScalar("s", tiny), 0));
      assert.ok(Object.is(canonicalizeSample("s", tiny), 0));
      assert.ok(Object.is(flushDenormalUnchecked(tiny), 0));
    }

    assert.equal(canonicalizeSample("s", SUBNORMAL_THRESHOLD), SUBNORMAL_THRESHOLD);
    assert.equal(canonicalizeSample("s", -SUBNORMAL_THRESHOLD), -SUBNORMAL_THRESHOLD);

    // Non-finite, booleans, strings, objects fail closed
    for (const bad of [
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
      true,
      false,
      "1.0",
      1n,
      null,
      undefined,
      {},
      [],
      Symbol("bad"),
    ]) {
      assertErrorKind(() => canonicalizeSample("x", bad), "NonFiniteInput");
      assertErrorKind(() => validateSampleRate(bad), "NonFiniteInput");
    }

    assertErrorKind(
      () => canonicalizeSample("x", MAX_SAMPLE_AMPLITUDE + 1),
      "InvalidParameter",
    );
    assertErrorKind(() => validateSampleRate(0.0), "ZeroDivision");
    assertErrorKind(() => validateSampleRate(-0.0), "ZeroDivision");
    assertErrorKind(() => validateSampleRate(7_999.0), "InvalidParameter");
    assertErrorKind(() => validateChannels(0), "ZeroDimension");
    assertErrorKind(() => validateChannels(-1), "InvalidParameter");
    assertErrorKind(() => validateChannels(1.5), "InvalidParameter");
    assertErrorKind(() => validateChannels(Number.NaN), "NonFiniteInput");
    assertErrorKind(() => validateChannels(MAX_CHANNELS + 1), "LimitExceeded");
    assertErrorKind(() => flushDenormalUnchecked("evil" as unknown as number), "NonFiniteInput");
    assertErrorKind(() => finishOutputSample(Number.NaN), "NonFiniteOutput");
  });

  it("rejects sparse-array allocation bombs upfront before allocation (CWE-400 / CWE-770)", () => {
    const hugeSparse: number[] = [];
    hugeSparse.length = 32_000_000;

    assertErrorKind(
      () => applySpectralMasks(hugeSparse, new SpectralConfig()),
      "LimitExceeded",
    );
    assertErrorKind(
      () => findSilence([hugeSparse], 48_000, -40, 100),
      "LimitExceeded",
    );
    assertErrorKind(
      () => measureLoudness([hugeSparse]),
      "LimitExceeded",
    );

    const holey = new Array<number>(16);
    holey[0] = 0.1;
    assertErrorKind(
      () => applySpectralMasks(holey, new SpectralConfig()),
      "ShapeMismatch",
    );
  });

  it("hardens WorkBudget (MAX_WORK_BUDGET cap, exhaustion zeroes _remaining, no rollback, spoof rejection)", () => {
    assertErrorKind(() => new WorkBudget(MAX_WORK_BUDGET + 1), "LimitExceeded");
    assertErrorKind(() => new WorkBudget(Number.MAX_SAFE_INTEGER), "LimitExceeded");
    assertErrorKind(() => new WorkBudget(-1), "InvalidParameter");
    assertErrorKind(() => new WorkBudget(Number.NaN), "NonFiniteInput");
    assertErrorKind(() => new WorkBudget(1.5), "InvalidParameter");

    const b = new WorkBudget(500);
    assert.equal(b.limit(), 500);
    b.charge(100);
    assert.equal(b.remaining(), 400);
    assertErrorKind(() => b.charge(401), "LimitExceeded");
    assert.equal(b.remaining(), 0);
    assertErrorKind(() => b.charge(1), "LimitExceeded");

    // Exhaustion in a shared call must leave _remaining === 0 without rollback
    const shared = new WorkBudget(200);
    const sig = new Float64Array(1_024);
    assertErrorKind(
      () => measureLoudnessWithBudget([sig], new LoudnessConfig(), shared),
      "LimitExceeded",
    );
    assert.equal(shared.remaining(), 0);

    // Spoofed WorkBudget objects are rejected
    const fakeBudget = Object.create(WorkBudget.prototype) as WorkBudget;
    assertErrorKind(
      () => measureLoudnessWithBudget([sig], new LoudnessConfig(), fakeBudget),
      "InvalidParameter",
    );
    assertErrorKind(
      () => chargeWorkBudget(10, 11),
      "LimitExceeded",
    );
  });

  it("blocks prototype pollution, Object.create spoofs, and Array subclasses (CWE-1321)", () => {
    const proto = Object.prototype as Record<string, unknown>;
    proto["fftSize"] = 999_999;
    proto["sampleRateHz"] = 999_999;
    proto["gainDb"] = 999_999;
    try {
      const cfg = new SpectralConfig({});
      assert.equal(cfg.fftSize, 2_048);
      assert.equal(cfg.sampleRateHz, 48_000);
      assert.ok(Object.isFrozen(cfg));
    } finally {
      delete proto["fftSize"];
      delete proto["sampleRateHz"];
      delete proto["gainDb"];
    }

    // Own __proto__ / constructor / prototype keys rejected
    const evilObj = JSON.parse('{"__proto__": {"fftSize": 128}}') as Record<string, unknown>;
    assertErrorKind(() => new SpectralConfig(evilObj as never), "InvalidParameter");
    const ctorObj = Object.create(null) as Record<string, unknown>;
    ctorObj["constructor"] = {};
    assertErrorKind(() => new LoudnessConfig(ctorObj as never), "InvalidParameter");

    // Object.create(Config.prototype) spoofs rejected
    const spoofCfg = Object.create(SpectralConfig.prototype) as SpectralConfig;
    assertErrorKind(() => applySpectralMasks(new Float64Array(64), spoofCfg), "InvalidParameter");

    const spoofFloat64 = Object.create(Float64Array.prototype) as Float64Array;
    Object.defineProperty(spoofFloat64, "length", { value: 64 });
    assertErrorKind(() => measureTruePeak4x([spoofFloat64]), "ShapeMismatch");

    // Array subclasses rejected
    class SubArray extends Array<number> {}
    const sub = new SubArray(0.1, 0.2, 0.3, 0.4);
    assertErrorKind(() => measureTruePeak4x([sub]), "ShapeMismatch");
    assertErrorKind(() => findSilence([sub], 48_000, -40, 10), "ShapeMismatch");

    // Detached ArrayBuffer rejected
    const buf = new Float64Array(64);
    structuredClone(buf, { transfer: [buf.buffer] });
    assertErrorKind(() => measureTruePeak4x([buf]), "ShapeMismatch");
  });

  it("enforces single-snapshot getter TOCTOU protection (CWE-367)", () => {
    let reads = 0;
    const hostileArr = new Array<number>(64).fill(0.1);
    Object.defineProperty(hostileArr, 0, {
      enumerable: true,
      configurable: true,
      get() {
        reads += 1;
        return reads === 1 ? 0.1 : Number.NaN;
      },
    });
    const out = applySpectralMasks(hostileArr, new SpectralConfig({ fftSize: 64, hopSize: 16 }));
    assert.equal(reads, 1);
    assert.equal(out.length, 64);
  });

  it("rejects unstable biquads, invalid regions/configs, and preserves atomic in-place buffers", () => {
    // BiquadState / verifyBiquadPoles / finalizeBiquad hardening
    assertErrorKind(() => verifyBiquadPoles(5.0, 5.0), "UnstableFilter");
    assertErrorKind(() => verifyBiquadPoles(false, false), "UnstableFilter");
    assertErrorKind(() => finalizeBiquad(1, 0, 0, 0, 0, 0), "ZeroDivision");
    assertErrorKind(() => finalizeBiquad(1, 0, 0, Number.POSITIVE_INFINITY, 0, 0), "UnstableFilter");
    assertErrorKind(() => finalizeBiquad(Number.NaN, 0, 0, 1, 0, 0), "UnstableFilter");
    assertErrorKind(() => finalizeBiquad(true, 0, 0, 1, 0, 0), "NonFiniteInput");
    assertErrorKind(() => new BiquadCoeffs(1, 0, 0, 0, 0, 1.0), "UnstableFilter");
    assertErrorKind(() => new BiquadCoeffs(1, 0, 0, 0, 0, Number.NaN), "UnstableFilter");

    const st = new BiquadState();
    assertErrorKind(() => st.processSample(null as never, 1.0), "InvalidParameter");
    assertErrorKind(() => st.processSample({ b0: "bad" } as never, 1.0), "InvalidParameter");
    assertErrorKind(
      () => st.processSample({ b0: 1, b1: 0, b2: 0, a1: 5, a2: 5, maxPoleRadius: 0.5 } as never, 1.0),
      "UnstableFilter",
    );
    assertErrorKind(
      () => st.processSample(finalizeBiquad(1, 0, 0, 1, 0, 0), true as never),
      "NonFiniteInput",
    );

    // Parameter bounds
    assertErrorKind(() => new SpectralConfig({ fftSize: -1 }), "InvalidParameter");
    assertErrorKind(() => new SpectralConfig({ fftSize: 0 }), "ZeroDimension");
    assertErrorKind(() => new SpectralConfig({ fftSize: 63 }), "InvalidParameter");
    assertErrorKind(() => new SpectralConfig({ fftSize: 100 }), "InvalidParameter");
    assertErrorKind(() => new SpectralConfig({ fftSize: MAX_FFT_SIZE * 2 }), "LimitExceeded");
    assertErrorKind(() => new SpectralConfig({ fftSize: 256, hopSize: -1 }), "InvalidParameter");
    assertErrorKind(() => new SpectralConfig({ fftSize: 256, hopSize: 0 }), "ZeroDimension");
    assertErrorKind(() => new SpectralConfig({ fftSize: 256, hopSize: 256 }), "InvalidParameter");
    assertErrorKind(() => new SpectralConfig({ window: "evil" as never }), "InvalidParameter");

    assertErrorKind(() => new SpectralRegion(-1, 10, 100, 200), "InvalidParameter");
    assertErrorKind(() => new SpectralRegion(10, 10, 100, 200), "InvalidParameter");
    assertErrorKind(() => new SpectralRegion(0, 10, 100, 200, -1), "InvalidParameter");
    assertErrorKind(() => new SpectralRegion(0, 10, 100, 200, 0, -1), "InvalidParameter");
    assertErrorKind(() => new SpectralRegion(0, 10, 100, 200, MAX_FEATHER_BINS + 1), "LimitExceeded");
    assertErrorKind(() => new SpectralRegion(0, 10, 100, 200, 0, MAX_FEATHER_FRAMES + 1), "LimitExceeded");

    const reg = new SpectralRegion(0, 10, 100, 200);
    assertErrorKind(() => new SpectralSpotHeal("bad" as never, 1), "InvalidParameter");
    assertErrorKind(() => new SpectralSpotHeal(reg, -1), "InvalidParameter");
    assertErrorKind(() => new SpectralSpotHeal(reg, 0), "ZeroDimension");
    assertErrorKind(() => new SpectralSpotHeal(reg, MAX_SPOT_RADIUS + 1), "LimitExceeded");
    assertErrorKind(() => new SpectralMask("bad" as never, -6), "InvalidParameter");
    assertErrorKind(() => new SpectralMask(reg, -100), "InvalidParameter");
    assertErrorKind(() => applySpectralMasks(new Float64Array(64), null, "bad" as never), "ShapeMismatch");
    assertErrorKind(() => applySpectralMasks(new Float64Array(64), null, ["bad" as never]), "InvalidParameter");
    assertErrorKind(() => applySpotHeal(new Float64Array(64), null, "bad" as never), "ShapeMismatch");
    assertErrorKind(() => applySpotHeal(new Float64Array(64), null, ["bad" as never]), "InvalidParameter");
    assertErrorKind(() => new AudioRegion(10, 5, 0.5, -6), "InvalidParameter");
    assertErrorKind(() => new ClipRegion(0, 5, 5, 1, 0.9), "InvalidParameter");
    assertErrorKind(() => new ClipRegion(0, 0, 5, 0, 0.9), "InvalidParameter");
    assertErrorKind(() => new OnsetConfig({ fftSize: -1 }), "InvalidParameter");
    assertErrorKind(() => new OnsetConfig({ fftSize: 0 }), "ZeroDimension");
    assertErrorKind(() => new OnsetConfig({ fftSize: 32 }), "InvalidParameter");
    assertErrorKind(() => new OnsetConfig({ fftSize: MAX_FFT_SIZE * 2 }), "LimitExceeded");
    assertErrorKind(() => new OnsetConfig({ fftSize: 100 }), "InvalidParameter");
    assertErrorKind(() => new OnsetConfig({ fftSize: 256, hopSize: -1 }), "InvalidParameter");
    assertErrorKind(() => new OnsetConfig({ fftSize: 256, hopSize: 0 }), "ZeroDimension");
    assertErrorKind(() => new OnsetConfig({ fftSize: 256, hopSize: 512 }), "InvalidParameter");
    assertErrorKind(() => new TruncateSilenceConfig({ minSilenceMs: 0 }), "ZeroDivision");
    assertErrorKind(() => ChannelWeights.custom([]), "ZeroDimension");

    // Signal-level errors & atomic in-place rollback
    const ch = new Float64Array([0.1, 0.2, 0.3, 0.4]);
    const orig = new Float64Array(ch);
    assertErrorKind(
      () => applySpectralMasksBlockInplace([ch], new SpectralConfig(), [new SpectralMask(new SpectralRegion(0, 100, 100, 200), -6)]),
      "InvalidParameter",
    );
    assert.deepEqual(ch, orig);

    const silentCh = new Float64Array(4_096);
    assertErrorKind(() => normalizeLufsInplace([silentCh]), "InsufficientSignal");
    assert.deepEqual(silentCh, new Float64Array(4_096));

    // Additional API bounds
    assertErrorKind(() => rfftScalar([1, 2, 3]), "InvalidParameter");
    assertErrorKind(() => irfftScalar([1, 2], 4), "ShapeMismatch");
    assertErrorKind(() => spectralFreeze(ch, null, 99), "InvalidParameter");
    assertErrorKind(() => spectralFreeze(ch, null, 0, 0), "ZeroDimension");
    assertErrorKind(() => spectralFreeze(ch, null, 0, MAX_OUTPUT_FRAMES + 1), "LimitExceeded");
    assertErrorKind(() => spectralMorph(ch, new Float64Array(8)), "ShapeMismatch");
    assertErrorKind(() => hpss(ch, null, 4, 5), "InvalidParameter");
    assertErrorKind(() => hpss(ch, null, MAX_HPSS_KERNEL + 2, 5), "LimitExceeded");
    assertErrorKind(() => findClipping([ch], 0.05, 1), "InvalidParameter");
    assertErrorKind(() => findClipping([ch], 0.5, 0), "ZeroDimension");
    assertErrorKind(() => findOnsets([], 48_000, new OnsetConfig()), "ZeroDimension");
    assertErrorKind(() => phaseCorrelation(ch, new Float64Array(8)), "ShapeMismatch");
    assertErrorKind(() => truncateSilence([ch], new TruncateSilenceConfig({ compressionRatio: 0.5 })), "InvalidParameter");
    assertErrorKind(() => normalizeLufs([ch], null, 5.0), "InvalidParameter");
    assertErrorKind(() => new KWeightingFilter(48_000, 1).processSample(1, 0.0), "ShapeMismatch");
    assertErrorKind(() => validateInputFrames(MAX_INPUT_FRAMES + 1), "LimitExceeded");
    assertErrorKind(() => validateInputFrames(-1), "InvalidParameter");
    assertErrorKind(() => validateOutputFrames(-1), "InvalidParameter");
    assertErrorKind(() => validateOutputFrames(MAX_OUTPUT_FRAMES + 1), "LimitExceeded");
    assertErrorKind(() => validateMaskCount(-1), "InvalidParameter");
    assertErrorKind(() => validateMaskCount(MAX_MASKS + 1), "LimitExceeded");
    assertErrorKind(() => validateFeatherBins(-1), "InvalidParameter");
    assertErrorKind(() => validateFeatherBins(MAX_FEATHER_BINS + 1), "LimitExceeded");
    assertErrorKind(() => validateFeatherFrames(-1), "InvalidParameter");
    assertErrorKind(() => validateFeatherFrames(MAX_FEATHER_FRAMES + 1), "LimitExceeded");
    assertErrorKind(() => validateSpotRadius(0), "ZeroDimension");
    assertErrorKind(() => validateSpotRadius(-1), "InvalidParameter");
    assertErrorKind(() => validateSpotRadius(MAX_SPOT_RADIUS + 1), "LimitExceeded");
    assertErrorKind(() => validateMaskGainCdb(-10_000), "InvalidParameter");
    assertErrorKind(() => validateClipThresholdMilli(50), "InvalidParameter");
    assertErrorKind(() => validateMinRun(0), "ZeroDimension");
    assertErrorKind(() => validateMinRun(-1), "InvalidParameter");
    assertErrorKind(() => validateMinRun(MAX_INPUT_FRAMES + 1), "LimitExceeded");
    assertErrorKind(() => validateSampleRateInt(0), "ZeroDivision");
    assertErrorKind(() => validateSampleRateInt(100), "InvalidParameter");
    assertErrorKind(() => validateSpectralRegionFrames(5, 5, 10), "InvalidParameter");
    assertErrorKind(() => validateSpectralRegionFrames(0, 5, -1), "InvalidParameter");
    assertErrorKind(() => validateSpectralRegionFrames(0, 5, MAX_INPUT_FRAMES + 1), "LimitExceeded");
    assertErrorKind(() => chargeWorkBudget(-1, 1), "InvalidParameter");
    assertErrorKind(() => writeBackBlockInplace([new Float64Array(2)], [new Float64Array(2), new Float64Array(2)]), "ShapeMismatch");
    assertErrorKind(() => writeBackBlockInplace([new Float64Array(2)], [new Float64Array(3)]), "ShapeMismatch");
    assertErrorKind(() => applySpectralMasks([], new SpectralConfig()), "ZeroDimension");
    assertErrorKind(() => findSilence([], 48_000, -40, 10), "ZeroDimension");
    assertErrorKind(() => findSilence([[]], 48_000, -40, 10), "ZeroDimension");
    assertErrorKind(() => findSilence(new Array(17).fill(new Float64Array(4)), 48_000, -40, 10), "LimitExceeded");
    assertErrorKind(() => applySpectralMasksBlockInplace([new Float64Array(4), new Uint8Array(4) as never]), "ShapeMismatch");
    assertErrorKind(() => applySpectralMasksBlockInplace([new Float64Array(4), new Float64Array(8)]), "ShapeMismatch");
    assertErrorKind(() => ChannelWeights.custom(new Array(MAX_CHANNELS + 1).fill(1.0)), "LimitExceeded");
    assertErrorKind(() => new ChannelWeights("invalid" as never), "InvalidParameter");
    assertErrorKind(() => new ChannelWeights("auto", [1.0]), "InvalidParameter");
    assertErrorKind(() => ChannelWeights.AUTO && resolveChannelWeights(2, ChannelWeights.custom([1.0, 1.0, 1.0])), "ShapeMismatch");
    const tooManyMasks = new Array<SpectralMask>(MAX_MASKS + 1).fill(new SpectralMask(reg, -6));
    assertErrorKind(() => applySpectralMasks(ch, null, tooManyMasks), "LimitExceeded");
    assert.ok(safeFormatValue(Symbol("x")).includes("Symbol"));
    assert.equal(safeFormatValue(null), "null");
    assert.equal(safeFormatValue(undefined), "undefined");
    assert.equal(safeFormatValue(true), "true");
    assert.equal(safeFormatValue(() => {}), "[Function]");
    assert.equal(safeFormatValue(new Uint8Array(3)), "[Uint8Array(3)]");
    assert.equal(safeFormatValue({}), "[object Object]");
    assert.ok(safeFormatValue("a".repeat(200)).endsWith("..."));
    assert.equal(safeText("", "fb"), "fb");
    assert.equal(safeText("x".repeat(200)).length, 128);
  });

  it("rejects aliased/overlapping Float64Array views, SubF64 subclasses, spoofed BiquadCoeffs, and invalid writeBackBlockInplace/neumaierAdd (Findings 12-14)", () => {
    // Finding 12: aliased and overlapping Float64Array channel views rejected
    const shared = new Float64Array(2_048).fill(0.1);
    assertErrorKind(
      () => applySpectralMasksBlockInplace([shared, shared]),
      "ShapeMismatch",
    );
    const backing = new Float64Array(3_072).fill(0.2);
    const overlapA = backing.subarray(0, 2_048);
    const overlapB = backing.subarray(512, 2_560);
    assertErrorKind(
      () => normalizeLufsInplace([overlapA, overlapB]),
      "ShapeMismatch",
    );
    // Disjoint views on the same backing buffer are still permitted
    const disjointA = backing.subarray(0, 1_024);
    const disjointB = backing.subarray(1_024, 2_048);
    applySpectralMasksBlockInplace([disjointA, disjointB]);

    // Finding 13: Float64Array subclass / own method override & spoofed BiquadCoeffs rejected
    class SubF64 extends Float64Array {
      override set(): never {
        throw new Error("hijacked");
      }
    }
    const subF64 = new SubF64(64);
    assertErrorKind(() => measureTruePeak4x([subF64]), "ShapeMismatch");
    assertErrorKind(() => applySpectralMasksBlockInplace([subF64]), "ShapeMismatch");

    const ownSet = new Float64Array(64);
    Object.defineProperty(ownSet, "set", { value: () => {} });
    assertErrorKind(() => measureTruePeak4x([ownSet]), "ShapeMismatch");

    const spoofCoeffs = Object.create(BiquadCoeffs.prototype) as BiquadCoeffs;
    const st = new BiquadState();
    assertErrorKind(() => st.processSample(spoofCoeffs, 1.0), "InvalidParameter");

    // Finding 14: writeBackBlockInplace and neumaierAdd validate arguments
    assertErrorKind(() => writeBackBlockInplace(null as never, []), "ShapeMismatch");
    assertErrorKind(
      () => writeBackBlockInplace(["not-f64" as never], [new Float64Array(1)]),
      "ShapeMismatch",
    );
    assertErrorKind(
      () => writeBackBlockInplace([overlapA, overlapB], [new Float64Array(2_048), new Float64Array(2_048)]),
      "ShapeMismatch",
    );
    assertErrorKind(() => neumaierAdd(1n as never, 0, 0), "NonFiniteInput");
    assertErrorKind(() => neumaierAdd("a" as never, 0, "b" as never), "NonFiniteInput");
    assertErrorKind(() => neumaierAdd(Number.NaN, 0, 1), "NonFiniteInput");
  });
});
