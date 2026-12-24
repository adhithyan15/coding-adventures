import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  AutoDuck,
  AutoDuckConfig,
  AutoDuckTelemetry,
  BandCompressorConfig,
  BiquadState,
  ConvolutionConfig,
  ConvolutionReverb,
  DitherConfig,
  DitherMode,
  DitherProcessor,
  EqBand,
  EqBandType,
  EqTopology,
  GraphicEq,
  LimiterTelemetry,
  LinearPhaseEq,
  LookaheadLimiter,
  LookaheadLimiterConfig,
  MAX_CHANNELS,
  MAX_INPUT_FRAMES,
  MAX_IR_SAMPLES,
  MAX_PARTITIONS,
  MAX_SAMPLE_AMPLITUDE,
  MAX_SAMPLE_RATE_HZ,
  MAX_WORK_BUDGET,
  MIN_SAMPLE_RATE_HZ,
  MasteringError,
  MatchEq,
  MidSideImager,
  MidSideImagerConfig,
  MultibandCompressor,
  MultibandConfig,
  MultibandTelemetry,
  NUM_GRAPHIC_BANDS,
  ParametricEq,
  SUBNORMAL_THRESHOLD,
  SpectralProfile,
  WorkBudget,
  assertPlainRecord,
  assertWorkBudget,
  bitLengthPowerOfTwo,
  canonicalizeSample,
  dbToLinear,
  decodeMidSide,
  designButterworthTrio,
  encodeMidSide,
  finalizeBiquad,
  flushDenormalUnchecked,
  irfftScalar,
  isRealFloat64Array,
  linearToDbFloored,
  measureTruePeak,
  readOwnProp,
  rfftScalar,
  safeFormatValue,
  timeConstantCoeff,
  validateChannels,
  validateConvolverBounds,
  validateCrossoversHz,
  validateDuckDbCenti,
  validateGraphicGainCdb,
  validateInputFrames,
  validateMsWidthMilli,
  validateMultibandRatioCenti,
  validateRange,
  validateWetDryMilli,
  validateWorkBudget,
  verifyBiquadPoles,
} from "../src/index.js";

function assertErrorKind(fn: () => unknown, kind: string): void {
  let caught: unknown;
  try {
    fn();
  } catch (err) {
    caught = err;
  }
  assert.ok(
    caught instanceof MasteringError,
    `expected MasteringError, got ${String(caught)}`,
  );
  assert.equal(caught.kind, kind);
}

const NON_FINITES: readonly number[] = [
  Number.NaN,
  Number.POSITIVE_INFINITY,
  Number.NEGATIVE_INFINITY,
];

describe("AUD05 Hostile Inputs & Zero-CVE Hardening", () => {
  it("rejects NaN, ±Inf, booleans, raw-bounds-before-FTZ, and unstable poles (CWE-20)", () => {
    for (const bad of NON_FINITES) {
      assertErrorKind(
        () => new MultibandCompressor(bad, 2),
        "NonFiniteInput",
      );
      assertErrorKind(
        () =>
          new MultibandCompressor(48_000.0, 2, {
            crossoverHz: [120.0, bad, 6_000.0],
          }),
        "NonFiniteInput",
      );
      assertErrorKind(
        () =>
          GraphicEq.withGainsAndQ(
            48_000.0,
            2,
            new Array<number>(NUM_GRAPHIC_BANDS).fill(bad),
            4.3,
          ),
        "NonFiniteInput",
      );
      assertErrorKind(
        () => new MidSideImager(48_000.0, { width: bad }),
        "NonFiniteInput",
      );
      assertErrorKind(
        () => new AutoDuck(48_000.0, 2, { duckDb: bad }),
        "NonFiniteInput",
      );
      assertErrorKind(
        () => new ConvolutionReverb(48_000.0, 1, [[bad, 0.0]]),
        "NonFiniteInput",
      );
      const badProf = new Array<number>(NUM_GRAPHIC_BANDS).fill(0.0);
      badProf[10] = bad;
      assertErrorKind(() => new SpectralProfile(badProf), "NonFiniteInput");
      assert.throws(() => encodeMidSide(bad, 0.0), MasteringError);
      assert.throws(() => decodeMidSide(0.0, bad), MasteringError);
    }

    // Raw bounds MUST be checked BEFORE FTZ: -5e-324 on [0.0, 1.0] fails closed!
    for (const negTiny of [-5.0e-324, -1.0e-35]) {
      assertErrorKind(
        () => validateRange("v", negTiny, 0.0, 1.0),
        "OutOfRange",
      );
      assertErrorKind(
        () => new MidSideImagerConfig({ width: negTiny }),
        "OutOfRange",
      );
      assertErrorKind(
        () => new ConvolutionConfig({ wetDry: negTiny }),
        "OutOfRange",
      );
    }

    // Booleans rejected wherever numbers are expected
    for (const b of [true, false] as unknown[]) {
      assert.throws(() => validateChannels(b), MasteringError);
      assert.throws(() => validateInputFrames(b), MasteringError);
      assert.throws(() => new WorkBudget(b as number), MasteringError);
      assert.throws(
        () => new MultibandCompressor(b as number, 2),
        MasteringError,
      );
      assert.throws(() => new GraphicEq(48_000.0, b as number), MasteringError);
      assert.throws(
        () => new DitherConfig({ bitDepth: b as number }),
        MasteringError,
      );
    }

    // Jury stability triangle / unstable biquad poles
    assertErrorKind(() => verifyBiquadPoles(0.0, 1.0), "UnstableFilter");
    assertErrorKind(() => verifyBiquadPoles(Number.NaN, 0.5), "UnstableFilter");
    assertErrorKind(() => verifyBiquadPoles(2.1, 0.9), "UnstableFilter");
    assertErrorKind(() => verifyBiquadPoles(0.0, -1.0), "UnstableFilter");
    assertErrorKind(
      () => verifyBiquadPoles(0.5, "bad" as unknown as number),
      "UnstableFilter",
    );
    assertErrorKind(
      () => finalizeBiquad(1.0, 0.0, 0.0, 0.0, 0.0, 0.0),
      "ZeroDivision",
    );
    assertErrorKind(
      () => finalizeBiquad(Number.NaN, 0.0, 0.0, 1.0, 0.0, 0.0),
      "UnstableFilter",
    );
    assertErrorKind(
      () => finalizeBiquad(1.0, 0.0, 0.0, Number.NaN, 0.0, 0.0),
      "NonFiniteInput",
    );
    assertErrorKind(
      () => finalizeBiquad(1.0, 0.0, 0.0, 1.0, Number.NaN, 0.0),
      "UnstableFilter",
    );
  });

  it("rejects zero divisors and zero dimensions (CWE-369)", () => {
    for (const zero of [0.0, -0.0, SUBNORMAL_THRESHOLD * 0.5, -1.0e-31]) {
      assertErrorKind(
        () => new MultibandCompressor(zero, 2),
        "ZeroDivision",
      );
      assertErrorKind(
        () =>
          new MultibandCompressor(48_000.0, 2, {
            bands: [{ ratio: zero }, {}, {}, {}],
          }),
        "ZeroDivision",
      );
      assertErrorKind(
        () =>
          GraphicEq.withGainsAndQ(
            48_000.0,
            2,
            new Array<number>(NUM_GRAPHIC_BANDS).fill(0.0),
            zero,
          ),
        "ZeroDivision",
      );
      assertErrorKind(
        () => new AutoDuck(48_000.0, 2, { attackMs: zero }),
        "ZeroDivision",
      );
      assertErrorKind(
        () => new AutoDuck(48_000.0, 2, { releaseMs: zero }),
        "ZeroDivision",
      );
    }

    assertErrorKind(() => new MultibandCompressor(48_000.0, 0), "ZeroDimension");
    assertErrorKind(() => new GraphicEq(48_000.0, -1), "OutOfRange");
    assertErrorKind(() => new AutoDuck(48_000.0, 0), "ZeroDimension");
    assertErrorKind(
      () => new ConvolutionReverb(48_000.0, 1, []),
      "ZeroDimension",
    );
    assertErrorKind(
      () => new ConvolutionReverb(48_000.0, 1, [[]]),
      "ZeroDimension",
    );
  });

  it("hardens WorkBudget, rejects forged budgets, and enforces CWE-400 bounds upfront", () => {
    assertErrorKind(() => new WorkBudget(MAX_WORK_BUDGET + 1), "LimitExceeded");
    for (const bad of [
      Number.NaN,
      Number.POSITIVE_INFINITY,
      1.5,
      -1,
      Number.MAX_SAFE_INTEGER + 1,
      "10" as unknown as number,
    ]) {
      assert.throws(() => new WorkBudget(bad), MasteringError);
    }

    // Forged WorkBudget rejected by assertWorkBudget
    const forged = Object.setPrototypeOf(
      { remaining: () => 999_999, charge: () => {} },
      WorkBudget.prototype,
    );
    assertErrorKind(() => assertWorkBudget(forged), "OutOfRange");

    const wb = new WorkBudget(50);
    wb.charge(10);
    assert.equal(wb.remaining(), 40);
    assert.equal(wb.used(), 10);
    assertErrorKind(() => wb.charge(41), "WorkBudgetExceeded");
    assert.equal(wb.remaining(), 0);
    assertErrorKind(() => wb.charge(1), "WorkBudgetExceeded");

    // Limits
    assertErrorKind(
      () => new MultibandCompressor(48_000.0, MAX_CHANNELS + 1),
      "LimitExceeded",
    );
    assertErrorKind(
      () => new MultibandCompressor(MIN_SAMPLE_RATE_HZ - 1.0, 2),
      "OutOfRange",
    );
    assertErrorKind(
      () => new MultibandCompressor(MAX_SAMPLE_RATE_HZ + 1.0, 2),
      "OutOfRange",
    );

    const mb = new MultibandCompressor(48_000.0, 1);
    const oversized = new Float64Array(MAX_INPUT_FRAMES + 1);
    assertErrorKind(() => mb.processBlock([oversized]), "LimitExceeded");

    const hot = new Float64Array(16).fill(MAX_SAMPLE_AMPLITUDE + 1.0);
    assertErrorKind(() => mb.processBlock([hot]), "OutOfRange");

    const oversizedIr = new Float64Array(MAX_IR_SAMPLES + 1);
    assertErrorKind(
      () =>
        new ConvolutionReverb(48_000.0, 1, [oversizedIr], {
          blockSize: 4_096,
        }),
      "LimitExceeded",
    );

    const tooManyPartsIr = new Float64Array((MAX_PARTITIONS + 1) * 64).fill(0.1);
    assertErrorKind(
      () =>
        new ConvolutionReverb(48_000.0, 1, [tooManyPartsIr], {
          blockSize: 64,
        }),
      "LimitExceeded",
    );

    // Upfront budget exhaustion across all *_with_budget APIs before scanning NaNs
    const nanL = new Float64Array(16).fill(Number.NaN);
    const nanR = new Float64Array(16).fill(Number.NaN);
    const sc2 = [new Float64Array(16), new Float64Array(16)];
    const lim = new LookaheadLimiter(48_000.0, 2);
    const mb2 = new MultibandCompressor(48_000.0, 2);
    const geq2 = new GraphicEq(48_000.0, 2);
    const meq2 = new MatchEq(48_000.0, 2);
    const peq2 = new ParametricEq(48_000.0, 2);
    const lpeq2 = new LinearPhaseEq(48_000.0, 2, 64);
    const ms2 = new MidSideImager(48_000.0);
    const duck2 = new AutoDuck(48_000.0, 2);
    const conv2 = new ConvolutionReverb(48_000.0, 2, [[1.0], [1.0]]);
    const dith2 = new DitherProcessor(2);

    const exhaustCalls: Array<(b: WorkBudget) => unknown> = [
      (b) => mb2.processBlockWithBudget([nanL, nanR], b),
      (b) => lim.processBlockWithBudget([nanL, nanR], b),
      (b) => geq2.processBlockWithBudget([nanL, nanR], b),
      (b) => MatchEq.measureProfileWithBudget(48_000.0, [nanL, nanR], b),
      (b) => meq2.processBlockWithBudget([nanL, nanR], b),
      (b) => peq2.processBlockWithBudget([nanL, nanR], b),
      (b) => lpeq2.processBlockWithBudget([nanL, nanR], b),
      (b) => ms2.processBlockWithBudget([nanL, nanR], b),
      (b) => duck2.processBlockWithBudget([nanL, nanR], sc2, b),
      (b) => conv2.processBlockWithBudget([nanL, nanR], b),
      (b) => dith2.processBlockWithBudget([nanL, nanR], b),
      (b) =>
        meq2.fitAudioWithBudget([nanL, nanR], [nanL, nanR], 1, 1.0, b),
      (b) =>
        ConvolutionReverb.newWithBudget(
          48_000.0,
          2,
          [nanL, nanR],
          { blockSize: 64 },
          b,
        ),
      (b) => rfftScalar(nanL, b),
      (b) => irfftScalar(new Float64Array(18), 16, b),
    ];

    for (const fn of exhaustCalls) {
      const tight = new WorkBudget(1);
      assertErrorKind(() => fn(tight), "WorkBudgetExceeded");
      assert.equal(tight.remaining(), 0);
    }

    // MultibandCompressor accounts for limiter pass (2*16*5 = 160 < 192)
    const wbNoLim = new WorkBudget(191);
    assertErrorKind(
      () =>
        mb2.processBlockWithBudget(
          [new Float64Array(16), new Float64Array(16)],
          wbNoLim,
        ),
      "WorkBudgetExceeded",
    );
    assert.equal(wbNoLim.remaining(), 0);
  });

  it("defends against CWE-1321 prototype pollution, spoofed buffers, and frozen objects", () => {
    // Own __proto__, constructor, prototype rejected
    for (const key of ["__proto__", "constructor", "prototype"]) {
      const evil: Record<string, unknown> = {};
      Object.defineProperty(evil, key, {
        value: {},
        enumerable: true,
        configurable: true,
      });
      assertErrorKind(
        () => assertPlainRecord(evil, "cfg", "must be plain"),
        "OutOfRange",
      );
      assertErrorKind(
        () => new BandCompressorConfig(evil as never),
        "OutOfRange",
      );
    }
    assert.equal(readOwnProp({}, "__proto__"), undefined);

    // Exported configs, telemetry, profiles, and biquads are frozen
    const cfg = new MultibandConfig();
    assert.ok(Object.isFrozen(cfg));
    assert.ok(Object.isFrozen(cfg.crossoverHz));
    assert.ok(Object.isFrozen(cfg.bands));
    assert.ok(Object.isFrozen(cfg.bands[0]));
    const prof = new SpectralProfile();
    assert.ok(Object.isFrozen(prof));
    assert.ok(Object.isFrozen(prof.bandDb));
    const limTel = new LimiterTelemetry(0.5, 0.5, 1.0, 0);
    assert.ok(Object.isFrozen(limTel));
    const mbTel = new MultibandTelemetry([0.0, 0.0, 0.0, 0.0], 0.5, 1.0);
    assert.ok(Object.isFrozen(mbTel));
    const duckTel = new AutoDuckTelemetry(0.0, 0.0);
    assert.ok(Object.isFrozen(duckTel));
    const bq = finalizeBiquad(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    assert.ok(Object.isFrozen(bq));

    // Spoofed Float64Array, Float32Array, Int32Array, Array subclasses, sparse holes, overlapping slices
    const spoofed = Object.setPrototypeOf([0.1, 0.2], Float64Array.prototype);
    const ownLen = new Float64Array([0.1, 0.2]);
    Object.defineProperty(ownLen, "length", { value: 2 });
    const sparse: number[] = [];
    sparse[0] = 0.1;
    sparse[2] = 0.3;
    class HostileArray extends Array<number> {}
    const subArr = new HostileArray(0.1, 0.2);

    const mb = new MultibandCompressor(48_000.0, 1);
    for (const badBuf of [
      "ab",
      null,
      undefined,
      new Float32Array([0.1, 0.2]),
      new Int32Array([1, 2]),
      spoofed,
      ownLen,
      sparse,
      subArr,
    ]) {
      assertErrorKind(
        () => mb.processBlock([badBuf as Float64Array]),
        badBuf === sparse ? "NonFiniteInput" : "ShapeMismatch",
      );
    }

    // Detached ArrayBuffer rejected
    const ab = new ArrayBuffer(32);
    const detachedView = new Float64Array(ab);
    structuredClone(ab, { transfer: [ab] });
    assertErrorKind(() => mb.processBlock([detachedView]), "ShapeMismatch");

    // Overlapping Float64Array slices rejected
    const shared = new Float64Array(16);
    const sliceA = shared.subarray(0, 8);
    const sliceB = shared.subarray(4, 12);
    const mb2 = new MultibandCompressor(48_000.0, 2);
    assertErrorKind(() => mb2.processBlock([sliceA, sliceB]), "ShapeMismatch");

    // Frozen read-only array writeback rollback preserves intact targets & processor state
    const ro = Object.freeze([0.1, 0.2, 0.3, 0.4]) as unknown as number[];
    const ok = [0.1, 0.2, 0.3, 0.4];
    const snapMb = mb2.clone();
    assertErrorKind(() => mb2.processBlock([ok, ro]), "ShapeMismatch");
    assert.deepEqual(ok, [0.1, 0.2, 0.3, 0.4]);
    assert.ok(mb2.equals(snapMb));

    // Safe error formatting handles symbols, primitives, views, and functions without throwing
    assert.equal(safeFormatValue(null), "null");
    assert.equal(safeFormatValue(undefined), "undefined");
    assert.equal(safeFormatValue(true), "true");
    assert.equal(safeFormatValue(42n), "42");
    assert.ok(safeFormatValue("x".repeat(200)).endsWith("..."));
    assert.equal(safeFormatValue([1, 2]), "[Array(2)]");
    assert.equal(safeFormatValue(new Float32Array(2)), "[Float32Array(8)]");
    assert.equal(safeFormatValue({}), "[object Object]");
    assert.equal(safeFormatValue(Symbol("x")), "Symbol(x)");
    assert.equal(safeFormatValue(() => 1), "[Function]");
    assert.equal(MasteringError.upstreamError("fft").kind, "UpstreamError");
    assertErrorKind(
      () => assertPlainRecord(123, "cfg", "must be plain"),
      "OutOfRange",
    );
    assertErrorKind(
      () => assertPlainRecord(Object.create({}), "cfg", "must be plain"),
      "OutOfRange",
    );

    // Shape mismatches on outer arrays, sparse channel arrays, and mismatched lengths
    const sparseOuter: Float64Array[] = [];
    sparseOuter[1] = new Float64Array(4);
    assertErrorKind(
      () => new MultibandCompressor(48_000.0, 2).processBlock(sparseOuter),
      "ShapeMismatch",
    );
    assertErrorKind(
      () => new MultibandCompressor(48_000.0, 2).processBlock([new Float64Array(4)]),
      "ShapeMismatch",
    );
    assertErrorKind(
      () =>
        new MultibandCompressor(48_000.0, 2).processBlock([
          new Float64Array(4),
          new Float64Array(5),
        ]),
      "ShapeMismatch",
    );
    assertErrorKind(
      () =>
        new AutoDuck(48_000.0, 2).processBlock(
          [new Float64Array(4), new Float64Array(4)],
          [new Float64Array(5)],
        ),
      "ShapeMismatch",
    );
    assertErrorKind(() => measureTruePeak([]), "ZeroDimension");
    assertErrorKind(
      () => measureTruePeak([new Float64Array(4), new Float64Array(5)]),
      "ShapeMismatch",
    );

    // GraphicEq, MatchEq, ParametricEq, LinearPhaseEq, ConvolutionReverb hostile params
    const geqH = new GraphicEq(48_000.0, 1);
    assertErrorKind(() => geqH.setBandGainDb(-1, 0.0), "OutOfRange");
    assertErrorKind(() => geqH.setBandGainDb(31, 0.0), "OutOfRange");
    assertErrorKind(() => geqH.setGainsDb([0.0, 1.0]), "ShapeMismatch");
    assertErrorKind(
      () => new GraphicEq(48_000.0, 1, new Float64Array(10)),
      "ShapeMismatch",
    );
    assertErrorKind(
      () =>
        MatchEq.computeMatchCurve(
          "bad" as never,
          new SpectralProfile(),
          1,
          1.0,
        ),
      "OutOfRange",
    );
    assertErrorKind(
      () =>
        MatchEq.computeMatchCurve(
          new SpectralProfile(),
          new SpectralProfile(),
          -1,
          1.0,
        ),
      "OutOfRange",
    );
    assertErrorKind(
      () =>
        new ParametricEq(
          48_000.0,
          1,
          new Array<EqBand>(9).fill(new EqBand()),
        ),
      "LimitExceeded",
    );
    assertErrorKind(
      () => new EqBand({ enabled: "bad" as never }),
      "OutOfRange",
    );
    assertErrorKind(
      () => new EqBand({ bandType: "bad" as never }),
      "OutOfRange",
    );
    assertErrorKind(
      () => new EqBand({ topology: "bad" as never }),
      "OutOfRange",
    );
    assertErrorKind(() => new LinearPhaseEq(48_000.0, 1, 100), "OutOfRange");
    assertErrorKind(
      () => new ConvolutionConfig({ blockSize: 100 }),
      "OutOfRange",
    );
    assertErrorKind(
      () => new ConvolutionConfig({ irGainNorm: "bad" as never }),
      "OutOfRange",
    );
    assertErrorKind(
      () => new ConvolutionReverb(48_000.0, 2, [[1.0], [1.0, 2.0]]),
      "ShapeMismatch",
    );
    assertErrorKind(
      () => new ConvolutionReverb(48_000.0, 2, [[1.0], [1.0], [1.0]]),
      "ShapeMismatch",
    );
    assertErrorKind(
      () => new DitherConfig({ mode: "bad" as never }),
      "OutOfRange",
    );
    assertErrorKind(
      () => new LookaheadLimiterConfig({ linkChannels: "bad" as never }),
      "OutOfRange",
    );
    assertErrorKind(
      () => new MultibandConfig({ crossoverHz: [100.0, 200.0] }),
      "ShapeMismatch",
    );
    assertErrorKind(
      () => new MultibandConfig({ bands: [{}] }),
      "ShapeMismatch",
    );
    assertErrorKind(
      () => new MultibandCompressor(48_000.0, 1, { crossoverHz: [500, 400, 1000] }),
      "OutOfRange",
    );
    assertErrorKind(
      () => new MultibandTelemetry([0, 0] as never, 0, 1),
      "ShapeMismatch",
    );
  });

  it("snapshots caller audio and configs once (reads === 1) to defeat getter TOCTOU (CWE-367)", () => {
    function makeSingleReadArray(
      len: number,
      fillVal = 0.05,
    ): { arr: number[]; getReads: () => number } {
      let reads = 0;
      const arr = new Array<number>(len).fill(fillVal);
      Object.defineProperty(arr, 0, {
        configurable: true,
        enumerable: true,
        get(): number {
          reads += 1;
          if (reads > 1) {
            throw new Error("TOCTOU double read detected");
          }
          return fillVal;
        },
        set(): void {
          // Allow in-place writeback
        },
      });
      return { arr, getReads: () => reads };
    }

    const rMb = makeSingleReadArray(32);
    new MultibandCompressor(48_000.0, 1).processBlock([rMb.arr]);
    assert.equal(rMb.getReads(), 1);

    const rLim = makeSingleReadArray(32);
    new LookaheadLimiter(48_000.0, 1).processBlock([rLim.arr]);
    assert.equal(rLim.getReads(), 1);

    const rGeq = makeSingleReadArray(32);
    new GraphicEq(48_000.0, 1).processBlock([rGeq.arr]);
    assert.equal(rGeq.getReads(), 1);

    const rMeq = makeSingleReadArray(64);
    MatchEq.measureProfile(48_000.0, [rMeq.arr]);
    assert.equal(rMeq.getReads(), 1);

    const rPeq = makeSingleReadArray(32);
    new ParametricEq(48_000.0, 1, [new EqBand()]).processBlock([rPeq.arr]);
    assert.equal(rPeq.getReads(), 1);

    const rLpeq = makeSingleReadArray(32);
    new LinearPhaseEq(48_000.0, 1, 64).processBlock([rLpeq.arr]);
    assert.equal(rLpeq.getReads(), 1);

    const rMsL = makeSingleReadArray(32);
    const rMsR = makeSingleReadArray(32);
    new MidSideImager(48_000.0, { width: 1.5 }).processBlock([
      rMsL.arr,
      rMsR.arr,
    ]);
    assert.equal(rMsL.getReads(), 1);
    assert.equal(rMsR.getReads(), 1);

    const rDuckT = makeSingleReadArray(32);
    const rDuckS = makeSingleReadArray(32);
    new AutoDuck(48_000.0, 1).processBlock([rDuckT.arr], [rDuckS.arr]);
    assert.equal(rDuckT.getReads(), 1);
    assert.equal(rDuckS.getReads(), 1);

    const rConv = makeSingleReadArray(32);
    new ConvolutionReverb(48_000.0, 1, [[1.0]], { blockSize: 64 }).processBlock([
      rConv.arr,
    ]);
    assert.equal(rConv.getReads(), 1);

    const rDith = makeSingleReadArray(32);
    new DitherProcessor(1).processBlock([rDith.arr]);
    assert.equal(rDith.getReads(), 1);

    const rTp = makeSingleReadArray(32);
    measureTruePeak([rTp.arr]);
    assert.equal(rTp.getReads(), 1);

    const rFft = makeSingleReadArray(16);
    rfftScalar(rFft.arr);
    assert.equal(rFft.getReads(), 1);

    // Config getter TOCTOU single-read check
    let cfgReads = 0;
    const cfgOpts = {};
    Object.defineProperty(cfgOpts, "width", {
      enumerable: true,
      get(): number {
        cfgReads += 1;
        if (cfgReads > 1) throw new Error("TOCTOU config double read");
        return 1.25;
      },
    });
    const msCfg = new MidSideImagerConfig(cfgOpts);
    assert.equal(cfgReads, 1);
    assert.equal(msCfg.width, 1.25);
  });

  it("canonicalizes FTZ and rolls back atomically on mid-block NaN or output overflow", () => {
    const tiny = SUBNORMAL_THRESHOLD * 0.1;
    const lTiny = new Float64Array([tiny, -0.0, 1.0e-310, tiny]);
    const rTiny = new Float64Array([-tiny, -0.0, -1.0e-310, tiny]);
    const mb = new MultibandCompressor(48_000.0, 2);
    mb.processBlock([lTiny, rTiny]);
    for (let i = 0; i < 4; i++) {
      assert.ok(Object.is(lTiny[i], 0.0));
      assert.ok(Object.is(rTiny[i], 0.0));
    }

    const geqHot = GraphicEq.withGainsAndQ(
      48_000.0,
      1,
      new Float64Array(NUM_GRAPHIC_BANDS).fill(18.0),
      4.3,
    );
    const eqBuf = new Float64Array(128).fill(500_000.0);
    const eqSnap = geqHot.clone();
    assertErrorKind(() => geqHot.processBlock([eqBuf]), "OutOfRange");
    assert.ok(geqHot.equals(eqSnap));
    assert.equal(eqBuf[0], 500_000.0);

    assertErrorKind(() => canonicalizeSample(Number.NaN), "NonFiniteOutput");
    assert.equal(flushDenormalUnchecked(Number.NaN), 0.0);
    assert.throws(() => flushDenormalUnchecked(true), MasteringError);
    assert.throws(() => linearToDbFloored(true), MasteringError);
    assert.throws(() => dbToLinear(10_000.0), MasteringError);
    assertErrorKind(
      () => new BiquadState().process("bad" as never, 1.0),
      "OutOfRange",
    );
    assertErrorKind(
      () =>
        new BiquadState().process(
          { b0: Number.NaN, b1: 0, b2: 0, a1: 0, a2: 0, maxPoleRadius: 0 },
          1.0,
        ),
      "UnstableFilter",
    );
    assertErrorKind(
      () =>
        new BiquadState().process(
          finalizeBiquad(1.0, 0.0, 0.0, 1.0, 0.0, 0.0),
          Number.NaN,
        ),
      "NonFiniteInput",
    );
    assertErrorKind(
      () =>
        new BiquadState().process(
          finalizeBiquad(1.0e308, 0.0, 0.0, 1.0, 0.0, 0.0),
          10.0,
        ),
      "NonFiniteOutput",
    );
  });

  it("enforces exact Warrant domain validators", () => {
    assertErrorKind(() => validateInputFrames(-1), "OutOfRange");
    assertErrorKind(
      () => validateInputFrames(MAX_INPUT_FRAMES + 1),
      "LimitExceeded",
    );
    assertErrorKind(() => validateWorkBudget(-1, 1, 1), "OutOfRange");
    assertErrorKind(() => validateWorkBudget(0, 1, 1), "ZeroDimension");
    assertErrorKind(() => validateWorkBudget(17, 1, 1), "LimitExceeded");
    assertErrorKind(
      () => validateWorkBudget(1, MAX_INPUT_FRAMES + 1, 1),
      "LimitExceeded",
    );
    assertErrorKind(
      () => validateWorkBudget(16, 1_048_576, Number.MAX_SAFE_INTEGER),
      "CheckedOverflow",
    );
    assertErrorKind(
      () => validateWorkBudget(16, 1_048_576, 31),
      "WorkBudgetExceeded",
    );
    assert.equal(validateWorkBudget(2, 1_048_576, 31), 65_011_712);

    assertErrorKind(() => validateConvolverBounds(-1, 64), "OutOfRange");
    assertErrorKind(() => validateConvolverBounds(0, 64), "ZeroDimension");
    assert.equal(validateConvolverBounds(960_000, 2_048), true);
    assertErrorKind(() => validateConvolverBounds(960_000, 64), "LimitExceeded");
    assertErrorKind(() => validateConvolverBounds(1_024, 100), "OutOfRange");

    assertErrorKind(
      () => validateCrossoversHz(-1, 100, 200, 1_000),
      "OutOfRange",
    );
    assert.equal(validateCrossoversHz(120, 1_200, 6_000, 21_600), true);
    assertErrorKind(
      () => validateCrossoversHz(1_200, 1_200, 6_000, 21_600),
      "OutOfRange",
    );

    assert.equal(validateGraphicGainCdb(1_800), 1_800);
    assertErrorKind(() => validateGraphicGainCdb(1_801), "OutOfRange");

    assertErrorKind(() => validateMultibandRatioCenti(-1), "OutOfRange");
    assertErrorKind(() => validateMultibandRatioCenti(0), "ZeroDivision");
    assert.equal(validateMultibandRatioCenti(2_000), 2_000);
    assertErrorKind(() => validateMultibandRatioCenti(2_001), "OutOfRange");

    assertErrorKind(() => validateDuckDbCenti(-1), "OutOfRange");
    assert.equal(validateDuckDbCenti(4_800), 4_800);
    assertErrorKind(() => validateDuckDbCenti(4_801), "OutOfRange");

    assertErrorKind(() => validateMsWidthMilli(-1), "OutOfRange");
    assert.equal(validateMsWidthMilli(2_000), 2_000);
    assertErrorKind(() => validateMsWidthMilli(2_001), "OutOfRange");

    assertErrorKind(() => validateWetDryMilli(-1), "OutOfRange");
    assert.equal(validateWetDryMilli(1_000), 1_000);
    assertErrorKind(() => validateWetDryMilli(1_001), "OutOfRange");
  });

  it("authenticates all 9 config/profile/band classes via WeakSets against Object.create spoofs (Finding 7)", () => {
    // Valid instance round-trip through constructor
    assert.equal(
      new BandCompressorConfig(new BandCompressorConfig({ ratio: 4.0 })).ratio,
      4.0,
    );
    assert.equal(
      new LookaheadLimiterConfig(new LookaheadLimiterConfig({ ceilingDb: -2.0 }))
        .ceilingDb,
      -2.0,
    );
    assert.equal(
      new MultibandConfig(new MultibandConfig({ ceilingDb: -1.0 })).ceilingDb,
      -1.0,
    );
    assert.equal(new EqBand(new EqBand({ freqHz: 500.0 })).freqHz, 500.0);
    assert.equal(
      new MidSideImagerConfig(new MidSideImagerConfig({ width: 1.2 })).width,
      1.2,
    );
    assert.equal(
      new AutoDuckConfig(new AutoDuckConfig({ duckDb: 6.0 })).duckDb,
      6.0,
    );
    assert.equal(
      new ConvolutionConfig(new ConvolutionConfig({ wetDry: 0.5 })).wetDry,
      0.5,
    );
    assert.equal(
      new DitherConfig(new DitherConfig({ bitDepth: 24 })).bitDepth,
      24,
    );

    const bandSpoof = Object.assign(
      Object.create(BandCompressorConfig.prototype),
      { thresholdDb: 999.0 },
    );
    assertErrorKind(() => new BandCompressorConfig(bandSpoof), "OutOfRange");
    assertErrorKind(
      () => new MultibandConfig({ bands: [bandSpoof, {}, {}, {}] }),
      "OutOfRange",
    );

    const limCfgSpoof = Object.assign(
      Object.create(LookaheadLimiterConfig.prototype),
      { ceilingDb: 100.0 },
    );
    assertErrorKind(
      () => new LookaheadLimiterConfig(limCfgSpoof),
      "OutOfRange",
    );
    assertErrorKind(
      () => new LookaheadLimiter(48_000.0, 2, limCfgSpoof),
      "OutOfRange",
    );

    const mbCfgSpoof = Object.create(MultibandConfig.prototype);
    assertErrorKind(() => new MultibandConfig(mbCfgSpoof), "OutOfRange");
    assertErrorKind(
      () => new MultibandCompressor(48_000.0, 2, mbCfgSpoof),
      "OutOfRange",
    );
    const mb = new MultibandCompressor(48_000.0, 2);
    assertErrorKind(() => mb.setConfig(mbCfgSpoof), "OutOfRange");

    const eqBandSpoof = Object.assign(Object.create(EqBand.prototype), {
      freqHz: -1.0,
    });
    assertErrorKind(() => new EqBand(eqBandSpoof), "OutOfRange");
    assertErrorKind(
      () => new ParametricEq(48_000.0, 2, [eqBandSpoof]),
      "OutOfRange",
    );

    const profSpoof = Object.create(SpectralProfile.prototype);
    assertErrorKind(
      () => MatchEq.computeMatchCurve(profSpoof, new SpectralProfile(), 1, 1.0),
      "OutOfRange",
    );
    assertErrorKind(
      () => MatchEq.computeMatchCurve(new SpectralProfile(), profSpoof, 1, 1.0),
      "OutOfRange",
    );
    assertErrorKind(
      () =>
        new MatchEq(48_000.0, 1).fitProfiles(
          profSpoof,
          new SpectralProfile(),
          1,
          1.0,
        ),
      "OutOfRange",
    );

    const msCfgSpoof = Object.assign(
      Object.create(MidSideImagerConfig.prototype),
      { width: 99.0 },
    );
    assertErrorKind(() => new MidSideImagerConfig(msCfgSpoof), "OutOfRange");
    assertErrorKind(
      () => new MidSideImager(48_000.0, msCfgSpoof),
      "OutOfRange",
    );
    assertErrorKind(
      () => new MidSideImager(48_000.0).setConfig(msCfgSpoof),
      "OutOfRange",
    );

    const duckCfgSpoof = Object.create(AutoDuckConfig.prototype);
    assertErrorKind(() => new AutoDuckConfig(duckCfgSpoof), "OutOfRange");
    assertErrorKind(
      () => new AutoDuck(48_000.0, 2, duckCfgSpoof),
      "OutOfRange",
    );
    assertErrorKind(
      () => new AutoDuck(48_000.0, 2).setConfig(duckCfgSpoof),
      "OutOfRange",
    );

    const convCfgSpoof = Object.create(ConvolutionConfig.prototype);
    assertErrorKind(() => new ConvolutionConfig(convCfgSpoof), "OutOfRange");
    assertErrorKind(
      () => new ConvolutionReverb(48_000.0, 1, [[1.0]], convCfgSpoof),
      "OutOfRange",
    );
    assertErrorKind(
      () =>
        ConvolutionReverb.newWithBudget(
          48_000.0,
          1,
          [[1.0]],
          convCfgSpoof,
          WorkBudget.defaultMax(),
        ),
      "OutOfRange",
    );

    const ditherCfgSpoof = Object.assign(Object.create(DitherConfig.prototype), {
      bitDepth: 8,
    });
    assertErrorKind(() => new DitherConfig(ditherCfgSpoof), "OutOfRange");
    assertErrorKind(() => new DitherProcessor(2, ditherCfgSpoof), "OutOfRange");
  });

  it("rejects aliased JS arrays, zero-frame aliases, and Float64Array subclasses/overrides (Findings 8-9)", () => {
    const mb2 = new MultibandCompressor(48_000.0, 2);

    // Same plain JS Array with frames > 0 and frames === 0
    const sharedArr = [0.1, 0.2, 0.3, 0.4];
    assertErrorKind(() => mb2.processBlock([sharedArr, sharedArr]), "ShapeMismatch");
    const emptyArr: number[] = [];
    assertErrorKind(() => mb2.processBlock([emptyArr, emptyArr]), "ShapeMismatch");

    // Same Float64Array with frames === 0 and frames > 0
    const emptyF64 = new Float64Array(0);
    assertErrorKind(() => mb2.processBlock([emptyF64, emptyF64]), "ShapeMismatch");
    const f64 = new Float64Array(4);
    assertErrorKind(() => mb2.processBlock([f64, f64]), "ShapeMismatch");

    // Distinct 0-frame buffers and disjoint subarray views succeed
    mb2.processBlock([new Float64Array(0), new Float64Array(0)]);
    const buf = new Float64Array(16);
    mb2.processBlock([buf.subarray(0, 8), buf.subarray(8, 16)]);

    // Subclassed Float64Array and own property overrides rejected by isRealFloat64Array
    class SubF64 extends Float64Array {}
    const sub = new SubF64(4);
    assert.equal(isRealFloat64Array(sub), false);
    const mb1 = new MultibandCompressor(48_000.0, 1);
    assertErrorKind(() => mb1.processBlock([sub]), "ShapeMismatch");

    for (const prop of [
      "length",
      "byteLength",
      "byteOffset",
      "set",
      "subarray",
    ] as const) {
      const f = new Float64Array([0.1, 0.2]);
      Object.defineProperty(f, prop, {
        value: prop === "set" || prop === "subarray" ? () => {} : 2,
      });
      assert.equal(isRealFloat64Array(f), false);
      assertErrorKind(() => mb1.processBlock([f]), "ShapeMismatch");
    }
  });

  it("guards all 8 public .equals methods against null, non-instances, and prototype spoofs (Finding 10)", () => {
    const convWithBudget = ConvolutionReverb.newWithBudget(
      48_000.0,
      1,
      [[1.0]],
      undefined,
      WorkBudget.defaultMax(),
    );
    assert.equal(convWithBudget.equals(convWithBudget.clone()), true);

    const targets: Array<{ inst: { equals(x: unknown): boolean }; proto: object }> = [
      { inst: new BiquadState(), proto: BiquadState.prototype },
      { inst: new LookaheadLimiter(48_000.0, 2), proto: LookaheadLimiter.prototype },
      { inst: new MultibandCompressor(48_000.0, 2), proto: MultibandCompressor.prototype },
      { inst: new GraphicEq(48_000.0, 2), proto: GraphicEq.prototype },
      { inst: new MatchEq(48_000.0, 2), proto: MatchEq.prototype },
      { inst: new MidSideImager(48_000.0), proto: MidSideImager.prototype },
      { inst: new AutoDuck(48_000.0, 2), proto: AutoDuck.prototype },
      { inst: convWithBudget, proto: ConvolutionReverb.prototype },
    ];

    for (const { inst, proto } of targets) {
      const spoof = Object.create(proto);
      assert.equal(inst.equals(null), false);
      assert.equal(inst.equals(undefined), false);
      assert.equal(inst.equals({}), false);
      assert.equal(inst.equals(123), false);
      assert.equal(inst.equals(spoof), false);
      assert.equal(
        (proto as { equals(x: unknown): boolean }).equals.call(spoof, inst),
        false,
      );
    }
  });

  it("validates bitLengthPowerOfTwo, timeConstantCoeff, and designButterworthTrio upfront (Finding 11)", () => {
    assert.equal(bitLengthPowerOfTwo(1), 0);
    assert.equal(bitLengthPowerOfTwo(2), 1);
    assert.equal(bitLengthPowerOfTwo(1_024), 10);
    assert.equal(bitLengthPowerOfTwo(1 << 30), 30);

    for (const badN of [
      0,
      -4,
      3,
      6,
      1.5,
      2 ** 31,
      2 ** 32,
      Number.MAX_SAFE_INTEGER,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
      Number.NaN,
      2n as unknown as number,
      "4" as unknown as number,
    ]) {
      assert.throws(() => bitLengthPowerOfTwo(badN), MasteringError);
    }

    assert.equal(timeConstantCoeff(0.0, 48_000.0), 0.0);
    assert.equal(timeConstantCoeff(-0.0, 48_000.0), 0.0);
    assert.equal(timeConstantCoeff(1.0e-35, 48_000.0), 0.0);
    assert.ok(timeConstantCoeff(10.0, 48_000.0) > 0.99);

    assertErrorKind(() => timeConstantCoeff(Number.NaN, 48_000.0), "NonFiniteInput");
    assertErrorKind(() => timeConstantCoeff(Number.POSITIVE_INFINITY, 48_000.0), "NonFiniteInput");
    assertErrorKind(() => timeConstantCoeff(-1.0, 48_000.0), "OutOfRange");
    assertErrorKind(() => timeConstantCoeff(-5.0e-324, 48_000.0), "OutOfRange");
    assertErrorKind(() => timeConstantCoeff(1.0e308, 48_000.0), "CheckedOverflow");
    assertErrorKind(() => timeConstantCoeff(10.0, 0.0), "ZeroDivision");
    assertErrorKind(() => timeConstantCoeff(10.0, 100.0), "OutOfRange");
    assertErrorKind(() => timeConstantCoeff(10.0, Number.NaN), "NonFiniteInput");

    const trio = designButterworthTrio(48_000.0, 1_000.0);
    assert.equal(trio.length, 3);
    assert.ok(trio[0].maxPoleRadius < 1.0);

    assertErrorKind(() => designButterworthTrio(0.0, 1_000.0), "ZeroDivision");
    assertErrorKind(() => designButterworthTrio(100.0, 10.0), "OutOfRange");
    assertErrorKind(() => designButterworthTrio(Number.NaN, 1_000.0), "NonFiniteInput");
    assertErrorKind(() => designButterworthTrio(48_000.0, Number.NaN), "NonFiniteInput");
    assertErrorKind(() => designButterworthTrio(48_000.0, 0.0), "ZeroDivision");
    assertErrorKind(() => designButterworthTrio(48_000.0, 1.0e-31), "ZeroDivision");
    assertErrorKind(() => designButterworthTrio(48_000.0, -100.0), "OutOfRange");
    assertErrorKind(() => designButterworthTrio(48_000.0, 24_000.0), "OutOfRange");
    assertErrorKind(() => designButterworthTrio(48_000.0, 60_000.0), "OutOfRange");
  });
});
