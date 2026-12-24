import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  BiquadState,
  DcRemover,
  DcRemoverConfig,
  DeClicker,
  DeClickerConfig,
  DeClipper,
  DeClipperConfig,
  DeCrackle,
  DeCrackleConfig,
  DeEsser,
  DeEsserConfig,
  DeHummer,
  DeHummerConfig,
  HumFrequency,
  MAX_CHAIN_STAGES,
  MAX_CHANNELS,
  MAX_CLICK_RUN,
  MAX_CLICK_WINDOW,
  MAX_CLIP_RUN,
  MAX_FFT_SIZE,
  MAX_FREQ_SMOOTHING_BINS,
  MAX_HUM_HARMONICS,
  MAX_INPUT_FRAMES,
  MAX_PHASE_LAG_FRAMES,
  MAX_SAMPLE_AMPLITUDE,
  MAX_WORK_BUDGET,
  PhaseRepair,
  PhaseRepairConfig,
  RestorationChain,
  RestorationError,
  SUBNORMAL_THRESHOLD,
  SpectralDenoiser,
  SpectralDenoiserConfig,
  WorkBudget,
  canonicalizeSample,
  canonicalizeScalar,
  chargeWorkBudget,
  dbToLinearClamped,
  finalizeBiquad,
  finishOutputSample,
  flushDenormalUnchecked,
  flushSubnormalAbs,
  irfftScalar,
  removeDcMean,
  removeDcMeanInplace,
  repairStereoPhase,
  rfftScalar,
  safeFormatValue,
  validateChannels,
  validateClickRun,
  validateClipRun,
  validateClipThresholdMilli,
  validateDcPoleBps,
  validateDeessFreqHz,
  validateDeessRatioCenti,
  validateFftSize,
  validateFiniteRange,
  validateFreqSmoothing,
  validateHumHarmonics,
  validateInputFrames,
  validatePositiveNonzero,
  validateReductionCdb,
  validateSampleRate,
  validateSampleRateInt,
  verifyBiquadPoles,
} from "../src/index.js";

function assertErrorKind(fn: () => unknown, kind: string): void {
  let caught: unknown;
  try {
    fn();
  } catch (err) {
    caught = err;
  }
  assert.ok(caught instanceof RestorationError, `expected RestorationError, got ${String(caught)}`);
  assert.equal(caught.kind, kind);
}

describe("AUD03 Hostile Inputs & VER15 Zero-CVE Security Hardening", () => {
  it("rejects NaN, ±Inf, subnormals, -0.0, and raw-bounds-before-FTZ violations (CWE-20)", () => {
    for (const bad of [
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
    ]) {
      assertErrorKind(() => canonicalizeScalar("x", bad), "NonFiniteInput");
      assertErrorKind(() => canonicalizeSample("x", bad), "NonFiniteInput");
      assertErrorKind(() => validateFiniteRange("x", bad, 0.0, 1.0), "NonFiniteInput");
      assertErrorKind(() => validatePositiveNonzero("x", bad, 0.1, 10.0), "NonFiniteInput");
    }

    // Raw bounds MUST be checked BEFORE FTZ canonicalization:
    // -5e-324 on [0.0, 1.0] or [0.0, 48.0] MUST fail closed!
    for (const negTiny of [-5.0e-324, -1.0e-35]) {
      assertErrorKind(
        () => validateFiniteRange("v", negTiny, 0.0, 1.0),
        "InvalidParameter",
      );
      assertErrorKind(
        () => new SpectralDenoiserConfig({ reductionDb: negTiny }),
        "InvalidParameter",
      );
      assertErrorKind(
        () => new PhaseRepairConfig({ minCorrelation: negTiny }),
        "InvalidParameter",
      );
      assertErrorKind(
        () => new DeEsserConfig({ maxReductionDb: negTiny }),
        "InvalidParameter",
      );
    }

    // -0.0 and positive subnormals inside [0.0, 1.0] canonicalize to +0.0
    for (const tiny of [-0.0, 1.0e-35, 5.0e-324]) {
      assert.ok(Object.is(canonicalizeScalar("s", tiny), 0));
      assert.ok(Object.is(canonicalizeSample("s", tiny), 0));
      assert.ok(Object.is(validateFiniteRange("v", tiny, 0.0, 1.0), 0));
    }
    assert.equal(canonicalizeSample("s", SUBNORMAL_THRESHOLD), SUBNORMAL_THRESHOLD);
    assert.equal(canonicalizeSample("s", -SUBNORMAL_THRESHOLD), -SUBNORMAL_THRESHOLD);

    // Zero divisors & out-of-range amplitude
    assertErrorKind(() => validatePositiveNonzero("q", 0.0, 1.0, 10.0), "ZeroDivision");
    assertErrorKind(() => validatePositiveNonzero("q", -0.0, 1.0, 10.0), "ZeroDivision");
    assertErrorKind(() => validateSampleRate(0.0), "ZeroDivision");
    assertErrorKind(() => validateSampleRate(7_999.99), "InvalidParameter");
    assertErrorKind(() => validateSampleRate(384_000.01), "InvalidParameter");
    assertErrorKind(
      () => canonicalizeSample("sample", MAX_SAMPLE_AMPLITUDE + 0.01),
      "InvalidParameter",
    );
    assertErrorKind(() => finishOutputSample(Number.NaN), "NonFiniteOutput");
  });

  it("hardens WorkBudget against NaN/Inf/float/negative/>MAX_SAFE_INTEGER and zeroes on exhaustion", () => {
    for (const bad of [
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
      1.5,
      -1,
      Number.MAX_SAFE_INTEGER + 1,
      "10" as unknown as number,
      null as unknown as number,
      true as unknown as number,
      Symbol("b") as unknown as number,
    ]) {
      assert.throws(() => new WorkBudget(bad), RestorationError);
      const b = new WorkBudget(100);
      assert.throws(() => b.charge(bad), RestorationError);
    }

    const b = new WorkBudget(10);
    assert.equal(b.limit(), 10);
    b.charge(4);
    assert.equal(b.remaining(), 6);
    assertErrorKind(() => b.charge(7), "LimitExceeded");
    // Exhaustion zeroes remaining BEFORE throwing and never rolls back
    assert.equal(b.remaining(), 0);
    assertErrorKind(() => b.charge(1), "LimitExceeded");
    assert.equal(b.remaining(), 0);

    // Zero-cost charge on exhausted budget succeeds
    b.charge(0);
    assert.equal(b.remaining(), 0);
  });

  it("rejects hostile buffers, strings, non-arrays, spoofed Float64Arrays, and non-numeric holes upfront", () => {
    const spoofed = Object.setPrototypeOf([0.1, 0.2], Float64Array.prototype);
    const ownLen = new Float64Array([0.1, 0.2]);
    Object.defineProperty(ownLen, "length", { value: 2 });
    const sparse: number[] = [];
    sparse[0] = 0.1;
    sparse[2] = 0.3;

    const dc = new DcRemover(1);
    const dclick = new DeClicker();
    const dclip = new DeClipper();
    const dhum = new DeHummer(48_000, 1);
    const dess = new DeEsser(48_000, 1);
    const den = new SpectralDenoiser({ fftSize: 64, hopSize: 32 });
    den.captureNoiseProfile(new Float64Array(64).fill(0.01));
    const chain = new RestorationChain(48_000, 1);
    chain.addDcRemover();

    const hostileReadonly: unknown[] = [
      "0.1,0.2",
      null,
      undefined,
      { 0: 0.1, length: 1 },
      new Float32Array([0.1, 0.2]),
      new Int32Array([1, 2]),
      new DataView(new ArrayBuffer(16)),
      new BigInt64Array([1n, 2n]),
      ownLen,
    ];
    for (const h of hostileReadonly) {
      assertErrorKind(() => dc.process(0, h as Float64Array), "ShapeMismatch");
      assertErrorKind(() => dclick.process(h as Float64Array), "ShapeMismatch");
      assertErrorKind(() => dclip.process(h as Float64Array), "ShapeMismatch");
      assertErrorKind(() => dhum.process(0, h as Float64Array), "ShapeMismatch");
      assertErrorKind(() => dess.process(0, h as Float64Array), "ShapeMismatch");
      assertErrorKind(() => den.process(h as Float64Array), "ShapeMismatch");
      assertErrorKind(() => den.captureNoiseProfile(h as Float64Array), "ShapeMismatch");
      assertErrorKind(() => removeDcMean(h as Float64Array), "ShapeMismatch");
      assertErrorKind(() => repairStereoPhase(h as Float64Array, [0.1]), "ShapeMismatch");
      assertErrorKind(() => rfftScalar(h as Float64Array), "ShapeMismatch");
    }

    // Sparse array hole & non-numeric element
    assertErrorKind(() => dc.process(0, sparse), "NonFiniteInput");
    assertErrorKind(
      () => dc.process(0, [0.1, "bad" as unknown as number]),
      "NonFiniteInput",
    );

    // *_inplace and processBlock REQUIRE genuine Float64Array (reject plain number[])
    for (const notF64 of [[0.1, 0.2], spoofed, ownLen, new Float32Array([0.1, 0.2])]) {
      assertErrorKind(() => dc.processInplace(0, notF64 as Float64Array), "ShapeMismatch");
      assertErrorKind(() => dclick.processInplace(notF64 as Float64Array), "ShapeMismatch");
      assertErrorKind(() => dclip.processInplace(notF64 as Float64Array), "ShapeMismatch");
      assertErrorKind(() => dhum.processInplace(0, notF64 as Float64Array), "ShapeMismatch");
      assertErrorKind(() => dess.processInplace(0, notF64 as Float64Array), "ShapeMismatch");
      assertErrorKind(() => den.processInplace(notF64 as Float64Array), "ShapeMismatch");
      assertErrorKind(() => removeDcMeanInplace(notF64 as Float64Array), "ShapeMismatch");
      assertErrorKind(() => chain.processBlock([notF64 as Float64Array]), "ShapeMismatch");
    }

    // > MAX_INPUT_FRAMES rejected upfront
    const oversized = new Float64Array(MAX_INPUT_FRAMES + 1);
    assertErrorKind(() => dc.process(0, oversized), "LimitExceeded");
    assertErrorKind(() => dc.processInplace(0, oversized), "LimitExceeded");
    assertErrorKind(() => den.captureNoiseProfile(oversized), "LimitExceeded");
    assertErrorKind(() => chain.processBlock([oversized]), "LimitExceeded");
  });

  it("enforces atomic rollback and state preservation across RestorationChain and processors", () => {
    const chain = new RestorationChain(48_000, 2);
    chain.addDcRemover({ poleR: 0.99 });
    chain.addDeHummer({ fundamental: HumFrequency.Hz60, harmonics: 3 });
    chain.addDeClicker();
    chain.addDeClipper();
    chain.addDeEsser();

    // Warm up state
    const warmL = new Float64Array(256).fill(0.25);
    const warmR = new Float64Array(256).fill(-0.25);
    chain.processBlock([warmL, warmR]);

    // Exhaust budget mid-pipeline: caller buffers and internal state MUST remain untouched!
    const ch0 = new Float64Array(512).fill(0.3);
    const ch1 = new Float64Array(512).fill(-0.3);
    const orig0 = new Float64Array(ch0);
    const orig1 = new Float64Array(ch1);
    assertErrorKind(() => chain.processBlockWithBudget([ch0, ch1], 1_500), "LimitExceeded");
    assert.deepEqual(ch0, orig0);
    assert.deepEqual(ch1, orig1);

    // Non-finite sample in channel 1 rolls back / leaves channel 0 untouched
    const bad1 = new Float64Array(512).fill(-0.3);
    bad1[300] = Number.NaN;
    assertErrorKind(() => chain.processBlock([ch0, bad1]), "NonFiniteInput");
    assert.deepEqual(ch0, orig0);

    // Overlapping ArrayBuffer views rejected; non-overlapping views accepted
    const backing = new Float64Array(64);
    assertErrorKind(
      () => chain.processBlock([backing.subarray(0, 32), backing.subarray(16, 48)]),
      "ShapeMismatch",
    );
    chain.processBlock([backing.subarray(0, 32), backing.subarray(32, 64)]);

    // Channel count / length mismatch
    assertErrorKind(() => chain.process([new Float64Array(10)]), "ShapeMismatch");
    assertErrorKind(
      () => chain.process("bad" as unknown as Float64Array[]),
      "ShapeMismatch",
    );
    assertErrorKind(
      () => chain.process([new Float64Array(10), new Float64Array(11)]),
      "ShapeMismatch",
    );
    assertErrorKind(
      () => chain.processBlock([new Float64Array(10), new Float64Array(11)]),
      "ShapeMismatch",
    );
    assertErrorKind(
      () => chain.processBlock("bad" as unknown as Float64Array[]),
      "ShapeMismatch",
    );
  });

  it("enforces Jury stability, Nyquist guards, MissingNoiseProfile, and structural limits", () => {
    // Jury stability violations
    assertErrorKind(() => verifyBiquadPoles(Number.NaN, 0.5), "UnstableFilter");
    assertErrorKind(() => verifyBiquadPoles(0.0, 1.0), "UnstableFilter");
    assertErrorKind(() => verifyBiquadPoles(-2.0, 0.5), "UnstableFilter");
    assertErrorKind(() => verifyBiquadPoles(2.0, 0.99), "UnstableFilter");
    assertErrorKind(() => finalizeBiquad(1, 0, 0, 0, 0, 0), "ZeroDivision");
    assertErrorKind(
      () => finalizeBiquad(Number.POSITIVE_INFINITY, 0, 0, 1, 0, 0),
      "UnstableFilter",
    );

    const bq = new BiquadState();
    const unstableCoeffs = { b0: 1e308, b1: 0, b2: 0, a1: 0, a2: 0, maxPoleRadius: 0 };
    assertErrorKind(() => bq.processSample(unstableCoeffs, 10.0), "NonFiniteOutput");

    // Missing noise profile
    const den = new SpectralDenoiser();
    assertErrorKind(() => den.process([0.1, 0.2]), "MissingNoiseProfile");
    assertErrorKind(() => den.captureNoiseProfile([]), "ZeroDimension");

    // Chain limits & denoiser rate mismatch
    const chain = new RestorationChain(48_000, 1);
    assertErrorKind(
      () => chain.addSpectralDenoiser("not-denoiser" as unknown as SpectralDenoiser),
      "InvalidParameter",
    );
    assertErrorKind(() => chain.addSpectralDenoiser(den), "MissingNoiseProfile");
    const den44 = new SpectralDenoiser({ sampleRateHz: 44_100, fftSize: 64, hopSize: 32 });
    den44.captureNoiseProfile(new Float64Array(64).fill(0.01));
    assertErrorKind(() => chain.addSpectralDenoiser(den44), "ShapeMismatch");

    for (let i = 0; i < MAX_CHAIN_STAGES; i++) {
      chain.addDcRemover();
    }
    assertErrorKind(() => chain.addDcRemover(), "LimitExceeded");

    // Config & parameter bounds
    assertErrorKind(() => new SpectralDenoiserConfig({ fftSize: 0 }), "ZeroDimension");
    assertErrorKind(() => new SpectralDenoiserConfig({ fftSize: 32 }), "InvalidParameter");
    assertErrorKind(
      () => new SpectralDenoiserConfig({ fftSize: MAX_FFT_SIZE * 2 }),
      "LimitExceeded",
    );
    assertErrorKind(() => new SpectralDenoiserConfig({ fftSize: 100 }), "InvalidParameter");
    assertErrorKind(() => new SpectralDenoiserConfig({ hopSize: 0 }), "ZeroDimension");
    assertErrorKind(() => new SpectralDenoiserConfig({ hopSize: 10 }), "InvalidParameter");
    assertErrorKind(
      () => new SpectralDenoiserConfig({ freqSmoothingBins: MAX_FREQ_SMOOTHING_BINS + 1 }),
      "LimitExceeded",
    );

    assertErrorKind(() => new DeClickerConfig({ windowSize: 0 }), "ZeroDimension");
    assertErrorKind(() => new DeClickerConfig({ windowSize: 3 }), "InvalidParameter");
    assertErrorKind(
      () => new DeClickerConfig({ windowSize: MAX_CLICK_WINDOW + 2 }),
      "LimitExceeded",
    );
    assertErrorKind(() => new DeClickerConfig({ windowSize: 14 }), "InvalidParameter");
    assertErrorKind(() => new DeClickerConfig({ maxClickLen: 0 }), "ZeroDimension");
    assertErrorKind(
      () => new DeClickerConfig({ maxClickLen: MAX_CLICK_RUN + 1 }),
      "LimitExceeded",
    );
    assertErrorKind(
      () => new DeClickerConfig({ interpolationMode: "linear" as "hermite" }),
      "InvalidParameter",
    );
    assertErrorKind(() => new DeCrackleConfig({ maxCrackleLen: 9 }), "InvalidParameter");

    assertErrorKind(() => new DeClipperConfig({ maxClipRun: 0 }), "ZeroDimension");
    assertErrorKind(
      () => new DeClipperConfig({ maxClipRun: MAX_CLIP_RUN + 1 }),
      "LimitExceeded",
    );
    assertErrorKind(
      () => new DeClipperConfig({ method: "poly" as "hermite" }),
      "InvalidParameter",
    );

    assertErrorKind(
      () => new DeHummerConfig({ fundamental: 55 as HumFrequency }),
      "InvalidParameter",
    );
    assertErrorKind(() => new DeHummerConfig({ harmonics: 0 }), "ZeroDimension");
    assertErrorKind(
      () => new DeHummerConfig({ harmonics: MAX_HUM_HARMONICS + 1 }),
      "LimitExceeded",
    );
    assertErrorKind(
      () => new DeHummerConfig({ adaptiveTracking: "yes" as unknown as boolean }),
      "InvalidParameter",
    );

    // Nyquist guard on DeEsser
    assertErrorKind(
      () => new DeEsser(8_000, 1, { sibilanceFreqHz: 4_000 }),
      "InvalidParameter",
    );

    // PhaseRepair bounds & safeFormatValue on hostile JS values
    assertErrorKind(
      () => new PhaseRepairConfig({ maxDelayFrames: MAX_PHASE_LAG_FRAMES + 1 }),
      "LimitExceeded",
    );
    assertErrorKind(
      () => new PhaseRepairConfig({ autoPolarity: 1 as unknown as boolean }),
      "InvalidParameter",
    );
    assertErrorKind(
      () => new PhaseRepair().process([0.1, 0.2], [0.1]),
      "ShapeMismatch",
    );

    const sym = Symbol("hostile");
    const nullProto = Object.create(null);
    assert.equal(safeFormatValue(sym), "Symbol(hostile)");
    assert.equal(safeFormatValue(nullProto), "[object Object]");
    assert.equal(safeFormatValue(null), "null");
    assert.equal(safeFormatValue(undefined), "undefined");

    // Channel index out of range with Symbol / negative / float
    const dc = new DcRemover(2);
    assertErrorKind(() => dc.process(sym as unknown as number, [0.1]), "ShapeMismatch");
    assertErrorKind(() => dc.process(2, [0.1]), "ShapeMismatch");
    assertErrorKind(() => validateChannels(0), "ZeroDimension");
    assertErrorKind(() => validateChannels(MAX_CHANNELS + 1), "LimitExceeded");

    // Warrant validators hostile inputs
    assertErrorKind(() => validateInputFrames(-1), "InvalidParameter");
    assertErrorKind(() => validateInputFrames(MAX_INPUT_FRAMES + 1), "LimitExceeded");
    assertErrorKind(() => validateReductionCdb(4801), "InvalidParameter");
    assertErrorKind(() => validateFreqSmoothing(16), "LimitExceeded");
    assertErrorKind(() => validateClickRun(129), "LimitExceeded");
    assertErrorKind(() => validateClipRun(129), "LimitExceeded");
    assertErrorKind(() => validateClipThresholdMilli(99), "InvalidParameter");
    assertErrorKind(() => validateHumHarmonics(11), "LimitExceeded");
    assertErrorKind(() => validateDeessFreqHz(6_000, 0), "ZeroDivision");
    assertErrorKind(() => validateDeessRatioCenti(2_001), "InvalidParameter");
    assertErrorKind(() => validateDcPoleBps(9_499), "InvalidParameter");
    assertErrorKind(() => chargeWorkBudget(-1, 1), "InvalidParameter");
    assertErrorKind(() => flushSubnormalAbs(-1, 1), "InvalidParameter");

    // FFT invalid sizes & invalid budget
    assertErrorKind(() => rfftScalar([1.0]), "InvalidParameter");
    assertErrorKind(() => rfftScalar([1.0, 2.0], "bad" as unknown as WorkBudget), "InvalidParameter");
    assertErrorKind(() => irfftScalar([1.0, 0.0, 0.0, 0.0], 3), "InvalidParameter");
    assertErrorKind(() => irfftScalar([1.0, 0.0], 4), "ShapeMismatch");
    assertErrorKind(() => rfftScalar([1.0, Number.NaN]), "NonFiniteInput");
    assertErrorKind(
      () => irfftScalar([1.0, 0.0, Number.NaN, 0.0], 2),
      "NonFiniteInput",
    );

    // Additional config & budget & validator error branches for full coverage
    const badCfg = "not-an-object" as unknown as Record<string, unknown>;
    assertErrorKind(() => new SpectralDenoiserConfig(badCfg), "InvalidParameter");
    assertErrorKind(() => new SpectralDenoiserConfig({ fftSize: -4 }), "InvalidParameter");
    assertErrorKind(() => new SpectralDenoiserConfig({ hopSize: -1 }), "InvalidParameter");
    assertErrorKind(() => new SpectralDenoiserConfig({ freqSmoothingBins: -1 }), "InvalidParameter");
    assertErrorKind(() => new DeClickerConfig(badCfg), "InvalidParameter");
    assertErrorKind(() => new DeClickerConfig({ windowSize: -1 }), "InvalidParameter");
    assertErrorKind(() => new DeClickerConfig({ maxClickLen: -1 }), "InvalidParameter");
    assertErrorKind(() => new DeCrackleConfig(badCfg), "InvalidParameter");
    assertErrorKind(() => new DeCrackleConfig({ windowSize: 0 }), "ZeroDimension");
    assertErrorKind(() => new DeCrackleConfig({ windowSize: -1 }), "InvalidParameter");
    assertErrorKind(() => new DeCrackleConfig({ windowSize: 3 }), "InvalidParameter");
    assertErrorKind(() => new DeCrackleConfig({ windowSize: MAX_CLICK_WINDOW + 2 }), "LimitExceeded");
    assertErrorKind(() => new DeCrackleConfig({ windowSize: 8 }), "InvalidParameter");
    assertErrorKind(() => new DeClipperConfig(badCfg), "InvalidParameter");
    assertErrorKind(() => new DeClipperConfig({ maxClipRun: -1 }), "InvalidParameter");
    assertErrorKind(() => new DeHummerConfig(badCfg), "InvalidParameter");
    assertErrorKind(() => new DeHummerConfig({ harmonics: -1 }), "InvalidParameter");
    assertErrorKind(() => new DeEsserConfig(badCfg), "InvalidParameter");
    assertErrorKind(() => new DcRemoverConfig(badCfg), "InvalidParameter");
    assertErrorKind(() => new PhaseRepairConfig(badCfg), "InvalidParameter");

    const dclick = new DeClicker();
    const dclip = new DeClipper();
    const dhum = new DeHummer(48_000, 1);
    const dess = new DeEsser(48_000, 1);
    const fbuf = new Float64Array(8);
    assertErrorKind(() => dc.processChannelWithBudget(0, fbuf, "bad" as unknown as WorkBudget), "InvalidParameter");
    assertErrorKind(() => dclick.processWithBudget(fbuf, "bad" as unknown as WorkBudget), "InvalidParameter");
    assertErrorKind(() => dclip.processWithBudget(fbuf, "bad" as unknown as WorkBudget), "InvalidParameter");
    assertErrorKind(() => dhum.processChannelWithBudget(0, fbuf, "bad" as unknown as WorkBudget), "InvalidParameter");
    assertErrorKind(() => dess.processChannelWithBudget(0, fbuf, "bad" as unknown as WorkBudget), "InvalidParameter");
    assertErrorKind(() => den.processWithBudget(fbuf, "bad" as unknown as WorkBudget), "InvalidParameter");
    assertErrorKind(() => dhum.process(2, [0.1]), "ShapeMismatch");
    assertErrorKind(() => dess.process(2, [0.1]), "ShapeMismatch");

    // Missing slots in chain.process & non-finite Warrant inputs
    const sparseChannels: Float64Array[] = [];
    sparseChannels.length = 1;
    assertErrorKind(() => chain.process(sparseChannels), "ShapeMismatch");
    const sparseBlocks: Float64Array[] = [];
    sparseBlocks.length = 1;
    assertErrorKind(() => chain.processBlock(sparseBlocks), "ShapeMismatch");

    assertErrorKind(() => validateChannels(-1), "InvalidParameter");
    assertErrorKind(() => validateSampleRateInt(7_999), "InvalidParameter");
    assertErrorKind(() => validateFftSize(0), "ZeroDimension");
    assertErrorKind(() => validateFftSize(100), "InvalidParameter");
    assertErrorKind(() => validateFreqSmoothing(-1), "InvalidParameter");
    assertErrorKind(() => validateClickRun(-1), "ZeroDimension");
    assertErrorKind(() => validateClipRun(-1), "ZeroDimension");
    assertErrorKind(() => validateHumHarmonics(-1), "ZeroDimension");
    assertErrorKind(() => validateDeessFreqHz(6_000, 7_999), "InvalidParameter");
    assertErrorKind(() => validateDeessRatioCenti(0), "ZeroDivision");
    assertErrorKind(() => validateDeessRatioCenti(50), "InvalidParameter");
    assertErrorKind(() => validateReductionCdb(-1), "InvalidParameter");
    assertErrorKind(() => validateClipThresholdMilli(1_001), "InvalidParameter");
    assertErrorKind(() => validateDcPoleBps(10_000), "InvalidParameter");

    assert.equal(RestorationError.arithmeticOverflow("test").kind, "ArithmeticOverflow");
    assert.equal(safeFormatValue("x".repeat(140)).endsWith("..."), true);
    assert.equal(safeFormatValue(() => {}), "[Function]");
    assert.equal(safeFormatValue([1, 2]), "[Array(2)]");
    assert.equal(safeFormatValue(new Float64Array(2)), "[Float64Array(16)]");
  });

  it("enforces WorkBudget MAX_WORK_BUDGET cap and shared budget threading (#10)", () => {
    assertErrorKind(() => new WorkBudget(MAX_WORK_BUDGET + 1), "LimitExceeded");
    const maxBudget = new WorkBudget(MAX_WORK_BUDGET);
    assert.equal(maxBudget.limit(), MAX_WORK_BUDGET);

    const chain = new RestorationChain(48_000, 1);
    chain.addDcRemover();

    const shared = new WorkBudget(1_000);
    const blk1 = [new Float64Array(100).fill(0.1)];
    chain.processBlockWithBudget(blk1, shared);
    const afterFirst = shared.remaining();
    assert.ok(afterFirst < 1_000 && afterFirst > 0);

    const blk2 = [new Float64Array(100).fill(0.2)];
    chain.processBlockWithBudget(blk2, shared);
    assert.ok(shared.remaining() < afterFirst);

    // Exhaust shared budget across calls: remaining() becomes 0 and buffers stay untouched
    const big = [new Float64Array(500).fill(0.3)];
    const bigOrig = new Float64Array(big[0]);
    assertErrorKind(() => chain.processBlockWithBudget(big, shared), "LimitExceeded");
    assert.equal(shared.remaining(), 0);
    assert.deepEqual(big[0], bigOrig);

    assertErrorKind(
      () => chain.processBlockWithBudget([new Float64Array(8)], MAX_WORK_BUDGET + 1),
      "LimitExceeded",
    );
    for (const badBudget of ["bad", null, undefined, true, {}]) {
      assertErrorKind(
        () => chain.processBlockWithBudget([new Float64Array(8)], badBudget as unknown as WorkBudget),
        "InvalidParameter",
      );
    }

    // Single shared WorkBudget path in RestorationChain.process and removeDcMean
    const procOut = chain.process([[0.2, 0.2, 0.2, 0.2]]);
    assert.equal(procOut.length, 1);
    assert.equal(procOut[0].length, 4);
    const [centered, mean] = removeDcMean([0.5, 0.5, 0.5, 0.5]);
    assert.ok(Math.abs(mean - 0.5) < 1e-12);
    assert.equal(centered[0], 0);
  });

  it("hardens BiquadState.processSample, finalizeBiquad, verifyBiquadPoles, and scalar helpers (#11)", () => {
    // flushDenormalUnchecked rejects non-numbers and flushes NaN/±Inf/-0.0/subnormals
    for (const nonNum of ["evil", true, false, 1n, null, undefined, {}]) {
      assertErrorKind(
        () => flushDenormalUnchecked(nonNum as unknown as number),
        "NonFiniteInput",
      );
      assertErrorKind(
        () => finishOutputSample(nonNum as unknown as number),
        "NonFiniteInput",
      );
      assertErrorKind(
        () => dbToLinearClamped(nonNum as unknown as number),
        "NonFiniteInput",
      );
    }
    for (const flushable of [
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
      -0.0,
      1.0e-35,
    ]) {
      assert.ok(Object.is(flushDenormalUnchecked(flushable), 0));
    }

    for (const nonFinite of [
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
    ]) {
      assertErrorKind(() => finishOutputSample(nonFinite), "NonFiniteOutput");
      assertErrorKind(() => dbToLinearClamped(nonFinite), "NonFiniteInput");
    }
    assert.equal(dbToLinearClamped(10_000), MAX_SAMPLE_AMPLITUDE);

    // verifyBiquadPoles & finalizeBiquad reject booleans, bigints, strings, NaN, ±Inf
    for (const bad of [true, 1n, "0.1", Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY]) {
      assertErrorKind(
        () => verifyBiquadPoles(bad as unknown as number, 0.25),
        "UnstableFilter",
      );
      assertErrorKind(
        () => verifyBiquadPoles(0.0, bad as unknown as number),
        "UnstableFilter",
      );
      assertErrorKind(
        () => finalizeBiquad(bad as unknown as number, 0, 0, 1, 0, 0),
        "UnstableFilter",
      );
      assertErrorKind(
        () => finalizeBiquad(1, 0, 0, 1, bad as unknown as number, 0),
        "UnstableFilter",
      );
      assertErrorKind(
        () => finalizeBiquad(1, 0, 0, bad as unknown as number, 0, 0),
        "NonFiniteInput",
      );
    }
    assertErrorKind(() => finalizeBiquad(1, 0, 0, -0.0, 0, 0), "ZeroDivision");

    const frozen = finalizeBiquad(1, 0, 0, 1, 0, 0.25);
    assert.equal(Object.isFrozen(frozen), true);
    assert.throws(() => {
      (frozen as { b0: number }).b0 = 999;
    }, TypeError);

    // BiquadState.processSample runtime validation
    const bq = new BiquadState();
    for (const badCoeffs of [null, undefined, "bad", [], new Float64Array(6)]) {
      assertErrorKind(
        () => bq.processSample(badCoeffs as unknown as typeof frozen, 0.5),
        "InvalidParameter",
      );
    }
    const protoCoeffs = Object.create(frozen);
    assertErrorKind(() => bq.processSample(protoCoeffs, 0.5), "UnstableFilter");

    for (const badField of [true, 1n, "1", Number.NaN, Number.POSITIVE_INFINITY]) {
      assertErrorKind(
        () => bq.processSample({ ...frozen, b0: badField as unknown as number }, 0.5),
        "UnstableFilter",
      );
      assertErrorKind(
        () => bq.processSample({ ...frozen, a1: badField as unknown as number }, 0.5),
        "UnstableFilter",
      );
    }
    assertErrorKind(
      () => bq.processSample({ ...frozen, a1: 2.0, a2: 0.99 }, 0.5),
      "UnstableFilter",
    );
    for (const badX of ["0.5", true, 1n, Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY]) {
      assertErrorKind(
        () => bq.processSample(frozen, badX as unknown as number),
        "NonFiniteInput",
      );
    }

    const nullProtoCoeffs = Object.assign(Object.create(null), frozen);
    assert.equal(bq.processSample(nullProtoCoeffs, 0.5), 0.5);
  });

  it("rejects Array subclasses with modified prototypes before element access (#12)", () => {
    class HostileArray extends Array<number> {}
    let getterAccessed = false;
    const subSamples = new HostileArray(2);
    Object.defineProperty(subSamples, 0, {
      get() {
        getterAccessed = true;
        return 0.1;
      },
    });

    const protoSamples = [0.1, 0.2];
    Object.setPrototypeOf(protoSamples, Object.create(Array.prototype));

    const dc = new DcRemover(1);
    const chain = new RestorationChain(48_000, 1);
    chain.addDcRemover();

    assertErrorKind(() => dc.process(0, subSamples), "ShapeMismatch");
    assertErrorKind(() => dc.process(0, protoSamples), "ShapeMismatch");
    assertErrorKind(() => removeDcMean(subSamples), "ShapeMismatch");
    assertErrorKind(() => chain.process([subSamples]), "ShapeMismatch");
    assert.equal(getterAccessed, false);

    class HostileChannels extends Array<Float64Array> {}
    const subChannels = new HostileChannels(new Float64Array(8));
    Object.defineProperty(subChannels, 0, {
      get() {
        getterAccessed = true;
        return new Float64Array(8);
      },
    });
    const protoChannels = [new Float64Array(8)];
    Object.setPrototypeOf(protoChannels, Object.create(Array.prototype));

    assertErrorKind(() => chain.processBlock(subChannels), "ShapeMismatch");
    assertErrorKind(() => chain.processBlock(protoChannels), "ShapeMismatch");
    assertErrorKind(() => chain.process(subChannels), "ShapeMismatch");
    assertErrorKind(() => chain.process(protoChannels), "ShapeMismatch");
    assert.equal(getterAccessed, false);
  });
});
