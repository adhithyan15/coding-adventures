import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  F32_MAX,
  MAX_ALLOC_BYTES,
  MAX_CHANNELS,
  MAX_CHUNK_FRAMES,
  MAX_LEVELS,
  MAX_QUERY_BINS,
  MAX_SAMPLE_AMPLITUDE,
  MAX_SAMPLE_AMPLITUDE_F32,
  MAX_SAMPLE_RATE_HZ,
  MAX_SOURCE_FRAMES,
  MAX_TILES,
  MAX_WORK_BUDGET,
  MIN_DB_FLOOR,
  MIN_SAMPLE_RATE_HZ,
  PeakQueryResult,
  PeaksError,
  SUBNORMAL_THRESHOLD,
  SUBNORMAL_THRESHOLD_F32,
  SpectrogramCache,
  SpectrogramCell,
  SpectrogramConfig,
  SpectrogramQueryResult,
  SpectrogramTile,
  U64_MAX,
  WaveformPeak,
  WaveformPyramid,
  WindowType,
  WorkBudget,
  assertPlainRecord,
  assertPeakQueryResult,
  assertSpectrogramCache,
  assertSpectrogramCell,
  assertSpectrogramConfig,
  assertSpectrogramQueryResult,
  assertSpectrogramTile,
  assertWaveformPeak,
  assertWaveformPyramid,
  assertWorkBudget,
  buildWindow,
  canonicalizeSampleF32,
  canonicalizeSampleF64ToF32,
  checkCumulativePyramidAlloc,
  checkedAllocCount,
  computeBucketSpanU64,
  copyDenseArray,
  dirtyStftFrameBoundsU64,
  extractPcmFields,
  flushFtzF32,
  isRealFloat32Array,
  isRealFloat64Array,
  isRealInt32Array,
  isRealUint8Array,
  makeBudgetRemaining,
  makeFrameTotal,
  makeMipChoice,
  makeTileCount,
  readOwnProp,
  resolveWorkBudget,
  rfftScalar,
  safeFormatValue,
  safeText,
  selectMipLevelU64,
  stft,
  validateChannelCount,
  validateChunkBoundsU64,
  validateDenseArrayHeader,
  validateFrameRangeU64,
  validateSampleRate,
  validateSequenceBounds,
  validateSequenceHeader,
  validateTileBudgetU64,
  validateU64,
  validateWorkBudgetU64,
} from "../src/index.js";

function expectPeaksError(
  fn: () => unknown,
  expectedKind: string,
  expectedCode?: string,
): PeaksError {
  let caught: unknown;
  try {
    fn();
  } catch (err) {
    caught = err;
  }
  assert.ok(caught instanceof PeaksError, `expected PeaksError, got ${String(caught)}`);
  assert.equal(caught.kind, expectedKind);
  if (expectedCode !== undefined) {
    assert.equal(caught.code, expectedCode);
  }
  return caught;
}

describe("AUD07 Hostile-Input & Zero-CVE Security Tests", () => {
  it("CWE-20: rejects non-finite, over-amplitude, and non-numeric samples; FTZ canonicalizes subnormals and -0.0", () => {
    for (const bad of [
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
      MAX_SAMPLE_AMPLITUDE_F32 + 1.0,
      -(MAX_SAMPLE_AMPLITUDE_F32 + 1.0),
      true,
      false,
      "1.0",
      null,
      undefined,
      {},
    ]) {
      expectPeaksError(() => canonicalizeSampleF32("s", bad), "InvalidParameter", "INVALID_PARAMETER");
    }

    for (const bad64 of [
      Number.NaN,
      Number.POSITIVE_INFINITY,
      -(MAX_SAMPLE_AMPLITUDE + 0.5),
      true,
      "0.5",
    ]) {
      expectPeaksError(() => canonicalizeSampleF64ToF32("s", bad64), "InvalidParameter");
    }

    for (const tiny of [-0.0, 1.0e-31, -1.0e-31, 1.0e-40, -1.0e-40]) {
      const c = canonicalizeSampleF32("s", tiny);
      assert.equal(c, 0.0);
      assert.ok(Object.is(c, 0.0));
    }
    assert.equal(canonicalizeSampleF32("s", SUBNORMAL_THRESHOLD_F32), SUBNORMAL_THRESHOLD_F32);
    assert.equal(canonicalizeSampleF64ToF32("s", -1.0e-31), 0.0);
    assert.ok(Object.is(canonicalizeSampleF64ToF32("s", -0.0), 0.0));
    assert.equal(canonicalizeSampleF64ToF32("s", SUBNORMAL_THRESHOLD), SUBNORMAL_THRESHOLD_F32);

    expectPeaksError(() => flushFtzF32(F32_MAX * 2.0), "InvalidParameter");
    assert.ok(Object.is(flushFtzF32(-0.0), 0.0));
  });

  it("CWE-1321 / CWE-843: enforces prototype-pollution, typed-array brand, and WeakSet checks", () => {
    // Plain record & own property checks
    const cleanRec = assertPlainRecord({ a: 1 }, "rec");
    assert.equal(readOwnProp(cleanRec, "a"), 1);
    assert.equal(readOwnProp(cleanRec, "toString"), undefined);
    assert.equal(readOwnProp(cleanRec, "__proto__"), undefined);
    assert.equal(readOwnProp(cleanRec, "constructor"), undefined);
    assert.equal(readOwnProp(cleanRec, "prototype"), undefined);

    expectPeaksError(() => assertPlainRecord(null, "rec"), "InvalidParameter");
    expectPeaksError(() => assertPlainRecord([1, 2], "rec"), "InvalidParameter");
    expectPeaksError(() => assertPlainRecord(new Uint8Array(2), "rec"), "InvalidParameter");
    expectPeaksError(() => assertPlainRecord(new Map(), "rec"), "InvalidParameter");
    const polluted = JSON.parse('{"__proto__":{"polluted":true}}');
    expectPeaksError(() => assertPlainRecord(polluted, "rec"), "InvalidParameter");

    // Sparse array rejection without allocating
    const sparse = new Array(100);
    sparse[0] = 1.0;
    expectPeaksError(
      () => copyDenseArray(sparse, "arr", 1000, "MAX_CHUNK_FRAMES"),
      "InvalidParameter",
    );
    expectPeaksError(
      () => copyDenseArray([1, 2, 3], "arr", 2, "MAX_CHUNK_FRAMES"),
      "LimitExceeded",
    );
    expectPeaksError(
      () => copyDenseArray("not-array", "arr", 10, "MAX_CHUNK_FRAMES"),
      "InvalidParameter",
    );

    // Typed-array brand & detached buffer hardening
    const f64 = new Float64Array([1.0, 2.0]);
    const f32 = new Float32Array([1.0, 2.0]);
    const u8 = new Uint8Array([1, 2]);
    const i32 = new Int32Array([1, 2]);
    assert.equal(isRealFloat64Array(f64), true);
    assert.equal(isRealFloat32Array(f32), true);
    assert.equal(isRealUint8Array(u8), true);
    assert.equal(isRealInt32Array(i32), true);

    const forgedProto = Object.create(Float64Array.prototype);
    assert.equal(isRealFloat64Array(forgedProto), false);
    const spoofedLen = new Float64Array([1.0]);
    Object.defineProperty(spoofedLen, "length", { value: 999_999 });
    assert.equal(isRealFloat64Array(spoofedLen), false);
    const spoofedTag = new Float32Array([1.0]);
    Object.defineProperty(spoofedTag, Symbol.toStringTag, { value: "Fake" });
    assert.equal(isRealFloat32Array(spoofedTag), true); // prototype getter still reads slot, but forged proto fails
    const badBuf = new ArrayBuffer(16);
    const viewOnDetached = new Float64Array(badBuf);
    structuredClone(badBuf, { transfer: [badBuf] });
    assert.equal(isRealFloat64Array(viewOnDetached), false);

    // Sequence bounds reject huge typed arrays before copy
    expectPeaksError(
      () => validateSequenceBounds(new Float32Array(10), "seq", 5, "MAX_CHUNK_FRAMES"),
      "LimitExceeded",
    );
    expectPeaksError(
      () => validateSequenceBounds(new Float64Array(10), "seq", 5, "MAX_CHUNK_FRAMES"),
      "LimitExceeded",
    );

    // WeakSet brand checks reject spoofed instances
    const fakeWb = Object.create(WorkBudget.prototype);
    expectPeaksError(() => assertWorkBudget(fakeWb), "InvalidParameter");
    expectPeaksError(() => resolveWorkBudget(fakeWb), "InvalidParameter");
    expectPeaksError(() => assertWaveformPyramid(Object.create(WaveformPyramid.prototype)), "InvalidParameter");
    expectPeaksError(() => assertSpectrogramConfig(Object.create(SpectrogramConfig.prototype)), "InvalidParameter");
    expectPeaksError(() => assertSpectrogramCache(Object.create(SpectrogramCache.prototype)), "InvalidParameter");

    // safeFormatValue & safeText never invoke user traps
    const evilTrap = {
      toString() {
        throw new Error("boom");
      },
      valueOf() {
        throw new Error("boom");
      },
    };
    assert.equal(safeFormatValue(evilTrap), "[object Object]");
    assert.equal(safeFormatValue(Symbol("sym")), "Symbol(sym)");
    assert.equal(safeFormatValue(() => 1), "[Function]");
    assert.equal(safeFormatValue(null), "null");
    assert.equal(safeFormatValue(undefined), "undefined");
    assert.equal(safeText("", "fb"), "fb");
    assert.ok(safeFormatValue("x".repeat(200)).endsWith("..."));
  });

  it("CWE-369: explicit ZeroDivision on every zero divisor", () => {
    const pyr = WaveformPyramid.fromSamples(48_000, [[0.1, 0.2, 0.3, 0.4]]);
    expectPeaksError(() => pyr.queryPeaks(0, 0, 4, 0), "ZeroDivision", "ZERO_DIVISION");

    expectPeaksError(() => selectMipLevelU64(0n, 20n), "ZeroDivision");
    expectPeaksError(() => computeBucketSpanU64(0n, 10n, 0n, 0n), "ZeroDivision");
    expectPeaksError(() => validateTileBudgetU64(0n, 4n, 0n), "ZeroDivision");
    expectPeaksError(() => validateTileBudgetU64(4n, 0n, 0n), "ZeroDivision");
    expectPeaksError(() => dirtyStftFrameBoundsU64(0n, 10n, 0n, 8n, 1n), "ZeroDivision");
    expectPeaksError(() => dirtyStftFrameBoundsU64(0n, 10n, 8n, 0n, 1n), "ZeroDivision");

    expectPeaksError(() => new SpectrogramConfig(48_000, 0, 128, WindowType.HANN, 8, 8, -120), "ZeroDivision");
    expectPeaksError(() => new SpectrogramConfig(48_000, 64, 0, WindowType.HANN, 8, 8, -120), "ZeroDivision");
    expectPeaksError(() => new SpectrogramConfig(48_000, 64, 32, WindowType.HANN, 0, 8, -120), "ZeroDivision");
    expectPeaksError(() => new SpectrogramConfig(48_000, 64, 32, WindowType.HANN, 8, 0, -120), "ZeroDivision");

    const cache = SpectrogramCache.fromSamples(
      new SpectrogramConfig(48_000, 8, 4, WindowType.HANN, 4, 4, -120),
      Array.from({ length: 16 }, () => 0.1),
    );
    expectPeaksError(() => cache.queryTiles(0, 16, 0, 5, 0, 4), "ZeroDivision");
    expectPeaksError(() => cache.queryTiles(0, 16, 0, 5, 4, 0), "ZeroDivision");
    expectPeaksError(() => buildWindow(WindowType.HANN, 0), "ZeroDivision");
    expectPeaksError(() => stft([1, 2], 0, 1, WindowType.HANN), "ZeroDivision");
    expectPeaksError(() => stft([1, 2], 2, 0, WindowType.HANN), "ZeroDivision");

    const cell = new SpectrogramCell(0, 0, 0, -120);
    expectPeaksError(() => new SpectrogramTile(0, 0, 0, 1, 0, 0, 0, 1, [cell]), "ZeroDivision");
    expectPeaksError(() => new SpectrogramTile(0, 0, 0, 1, 0, 0, 1, 0, [cell]), "ZeroDivision");
  });

  it("CWE-190 / CWE-789 / CWE-400: enforces U64 bounds, cumulative alloc caps, and record invariants", () => {
    expectPeaksError(() => validateU64("x", -1n), "ArithmeticOverflow");
    expectPeaksError(() => validateU64("x", U64_MAX + 1n), "ArithmeticOverflow");
    expectPeaksError(() => validateU64("x", 123 as unknown as bigint), "InvalidParameter");
    expectPeaksError(() => validateChunkBoundsU64(U64_MAX, 1n), "ArithmeticOverflow");
    expectPeaksError(() => validateChunkBoundsU64(0n, 0n), "InvalidParameter");
    expectPeaksError(() => validateChunkBoundsU64(0n, BigInt(MAX_CHUNK_FRAMES) + 1n), "LimitExceeded");
    expectPeaksError(() => validateChunkBoundsU64(BigInt(MAX_SOURCE_FRAMES), 1n), "LimitExceeded");
    expectPeaksError(() => validateFrameRangeU64(0n, 1n, BigInt(MAX_SOURCE_FRAMES) + 1n), "LimitExceeded");
    expectPeaksError(() => validateFrameRangeU64(5n, 10n, 8n), "OutOfBounds");
    expectPeaksError(() => selectMipLevelU64(4n, 0n), "InvalidParameter");
    expectPeaksError(() => selectMipLevelU64(4n, BigInt(MAX_LEVELS) + 1n), "LimitExceeded");
    expectPeaksError(() => computeBucketSpanU64(0n, 10n, BigInt(MAX_QUERY_BINS) + 1n, 0n), "LimitExceeded");
    expectPeaksError(() => computeBucketSpanU64(0n, BigInt(MAX_SOURCE_FRAMES) + 1n, 2n, 0n), "LimitExceeded");
    expectPeaksError(() => computeBucketSpanU64(5n, 5n, 2n, 0n), "InvalidParameter");
    expectPeaksError(() => computeBucketSpanU64(0n, 10n, 2n, 2n), "OutOfBounds");
    expectPeaksError(() => validateTileBudgetU64(BigInt(MAX_TILES), 2n, 0n), "LimitExceeded");
    expectPeaksError(() => validateTileBudgetU64(U64_MAX, 2n, 0n), "ArithmeticOverflow");
    expectPeaksError(() => validateWorkBudgetU64(BigInt(MAX_WORK_BUDGET) + 1n, 1n), "LimitExceeded");
    expectPeaksError(() => validateWorkBudgetU64(10n, 11n), "WorkBudgetExhausted");
    expectPeaksError(() => dirtyStftFrameBoundsU64(0n, BigInt(MAX_SOURCE_FRAMES) + 1n, 8n, 4n, 1n), "LimitExceeded");
    expectPeaksError(() => dirtyStftFrameBoundsU64(0n, 10n, 8n, 4n, BigInt(MAX_SOURCE_FRAMES) + 1n), "LimitExceeded");
    expectPeaksError(() => dirtyStftFrameBoundsU64(10n, 10n, 8n, 4n, 1n), "InvalidParameter");

    expectPeaksError(() => makeFrameTotal(BigInt(MAX_SOURCE_FRAMES) + 1n), "LimitExceeded");
    expectPeaksError(() => makeMipChoice(BigInt(MAX_LEVELS), 1n), "LimitExceeded");
    expectPeaksError(() => makeMipChoice(2n, 8n), "InvalidParameter");
    expectPeaksError(() => makeTileCount(BigInt(MAX_TILES) + 1n), "LimitExceeded");
    expectPeaksError(() => makeBudgetRemaining(BigInt(MAX_WORK_BUDGET) + 1n), "LimitExceeded");

    // Memory / alloc limits
    expectPeaksError(() => checkedAllocCount(MAX_ALLOC_BYTES + 1, 1, "big"), "LimitExceeded");
    expectPeaksError(() => checkCumulativePyramidAlloc(MAX_CHANNELS, 4_000_000), "LimitExceeded");
    expectPeaksError(() => validateChannelCount(0), "InvalidParameter");
    expectPeaksError(() => validateChannelCount(MAX_CHANNELS + 1), "LimitExceeded");
    expectPeaksError(() => validateSampleRate(MIN_SAMPLE_RATE_HZ - 1), "InvalidParameter");
    expectPeaksError(() => validateSampleRate(MAX_SAMPLE_RATE_HZ + 1), "InvalidParameter");
  });

  it("CWE-400 / CWE-407: WorkBudget zeroes remaining on exhaustion and rolls back mutating state atomically", () => {
    expectPeaksError(() => WorkBudget.new(MAX_WORK_BUDGET + 1), "LimitExceeded");
    const wb = WorkBudget.new(5);
    wb.charge(3);
    assert.equal(wb.remaining(), 2);
    expectPeaksError(() => wb.charge(4), "WorkBudgetExhausted", "WORK_BUDGET_EXHAUSTED");
    assert.equal(wb.remaining(), 0);
    expectPeaksError(() => wb.checkAvailable(1), "WorkBudgetExhausted");

    // WaveformPyramid atomic rollback on WorkBudget exhaustion & invalid sample
    const pyr = WaveformPyramid.fromSamples(48_000, [[0.1, 0.2, 0.3, 0.4]]);
    const snapBefore = pyr.clone();

    const smallWb = WorkBudget.new(2);
    expectPeaksError(
      () => pyr.pushChunkWithBudget([[0.5, 0.6, 0.7, 0.8]], smallWb),
      "WorkBudgetExhausted",
    );
    assert.equal(smallWb.remaining(), 0);
    assert.equal(pyr.equals(snapBefore), true);

    const okWb = WorkBudget.new(100);
    expectPeaksError(
      () => pyr.updateDirtyRangeWithBudget(0, [[0.5, Number.NaN]], okWb),
      "InvalidParameter",
    );
    assert.ok(okWb.spent() > 0);
    assert.equal(pyr.equals(snapBefore), true);

    // SpectrogramCache atomic rollback on WorkBudget exhaustion & invalid sample
    const cfg = new SpectrogramConfig(48_000, 8, 4, WindowType.HANN, 4, 4, -120);
    const cache = SpectrogramCache.fromSamples(cfg, Array.from({ length: 16 }, () => 0.25));
    const cacheSnap = cache.clone();

    const tinySpecWb = WorkBudget.new(5);
    expectPeaksError(
      () => cache.pushChunkWithBudget([0.1, 0.2, 0.3, 0.4], tinySpecWb),
      "WorkBudgetExhausted",
    );
    assert.equal(tinySpecWb.remaining(), 0);
    assert.equal(cache.equals(cacheSnap), true);

    const specWb2 = WorkBudget.new(10_000);
    expectPeaksError(
      () => cache.updateDirtyRangeWithBudget(0, [0.1, Number.POSITIVE_INFINITY], specWb2),
      "InvalidParameter",
    );
    assert.equal(cache.equals(cacheSnap), true);

    const queryWb = WorkBudget.new(2);
    expectPeaksError(
      () => cache.queryTilesWithBudget(0, 16, 0, cache.freqBins(), 4, 4, queryWb),
      "WorkBudgetExhausted",
    );
    assert.equal(queryWb.remaining(), 0);
  });

  it("rejects malformed structs, invalid FFT/STFT inputs, and hostile PCM buffers", () => {
    expectPeaksError(() => new WaveformPeak(0.5, 0.1, 0.2), "InvalidParameter");
    expectPeaksError(() => new WaveformPeak(-0.5, 0.5, -0.1), "InvalidParameter");
    const pk = new WaveformPeak(-0.5, 0.5, 0.2);
    expectPeaksError(() => new PeakQueryResult(MAX_CHANNELS, 0, 1, 0, 1, [pk]), "OutOfBounds");
    expectPeaksError(() => new PeakQueryResult(0, 0, 1, MAX_LEVELS, 1, [pk]), "LimitExceeded");
    expectPeaksError(() => new PeakQueryResult(0, 0, 1, 1, 1, [pk]), "InvalidParameter");
    expectPeaksError(() => new PeakQueryResult(0, 0, 1, 0, 1, ["bad" as unknown as WaveformPeak]), "InvalidParameter");

    expectPeaksError(() => new SpectrogramCell(-0.1, 0.5, 0.1, -10), "InvalidParameter");
    expectPeaksError(() => new SpectrogramCell(0.6, 0.5, 0.1, -10), "InvalidParameter");
    expectPeaksError(() => new SpectrogramCell(0.1, 0.5, -0.1, -10), "InvalidParameter");
    expectPeaksError(() => new SpectrogramCell(0.1, 0.5, 0.1, MIN_DB_FLOOR - 1), "InvalidParameter");

    const cell = new SpectrogramCell(0.1, 0.5, 0.2, -10);
    expectPeaksError(() => new SpectrogramTile(MAX_LEVELS, 0, 0, 1, 0, 0, 1, 1, [cell]), "LimitExceeded");
    expectPeaksError(() => new SpectrogramTile(0, MAX_TILES, 0, 1, 0, 0, 1, 1, [cell]), "LimitExceeded");
    expectPeaksError(() => new SpectrogramTile(1, 0, 0, 1, 0, 0, 1, 1, [cell]), "InvalidParameter");
    expectPeaksError(() => new SpectrogramTile(0, 0, 0, 1, 0, MAX_QUERY_BINS + 1, 1, 1, [cell]), "LimitExceeded");
    expectPeaksError(() => new SpectrogramTile(0, 0, 0, 1, 0, 0, MAX_CHUNK_FRAMES + 1, 1, [cell]), "LimitExceeded");
    expectPeaksError(() => new SpectrogramTile(0, 0, 0, 1, 0, 0, 1, MAX_QUERY_BINS + 1, [cell]), "LimitExceeded");
    expectPeaksError(() => new SpectrogramTile(0, 0, 0, 1, 0, 0, 1, 2, [cell]), "InvalidParameter");
    expectPeaksError(() => new SpectrogramTile(0, 0, 0, 1, 0, 0, 1, 1, ["bad" as unknown as SpectrogramCell]), "InvalidParameter");

    const tile = new SpectrogramTile(0, 0, 0, 1, 0, 0, 1, 1, [cell]);
    expectPeaksError(() => new SpectrogramQueryResult(0, 1, 2, 2, 0, 1, 1, 1, [tile], [cell]), "InvalidParameter");
    expectPeaksError(() => new SpectrogramQueryResult(0, 1, 0, MAX_QUERY_BINS + 1, 0, 1, 1, 1, [tile], [cell]), "LimitExceeded");
    expectPeaksError(() => new SpectrogramQueryResult(0, 1, 0, 1, MAX_LEVELS, 1, 1, 1, [tile], [cell]), "LimitExceeded");
    expectPeaksError(() => new SpectrogramQueryResult(0, 1, 0, 1, 1, 1, 1, 1, [tile], [cell]), "InvalidParameter");
    expectPeaksError(() => new SpectrogramQueryResult(0, 1, 0, 1, 0, 1, MAX_QUERY_BINS + 1, 1, [tile], [cell]), "LimitExceeded");
    expectPeaksError(() => new SpectrogramQueryResult(0, 1, 0, 1, 0, 1, 1, MAX_QUERY_BINS + 1, [tile], [cell]), "LimitExceeded");
    expectPeaksError(() => new SpectrogramQueryResult(0, 1, 0, 1, 0, 1, 1, 1, ["bad" as unknown as SpectrogramTile], [cell]), "InvalidParameter");
    expectPeaksError(() => new SpectrogramQueryResult(0, 1, 0, 1, 0, 1, 1, 1, [tile], []), "InvalidParameter");
    expectPeaksError(() => new SpectrogramQueryResult(0, 1, 0, 1, 0, 1, 1, 1, [tile], ["bad" as unknown as SpectrogramCell]), "InvalidParameter");

    // SpectrogramConfig bounds
    expectPeaksError(() => new SpectrogramConfig(48_000, 1, 1, WindowType.HANN, 4, 4, -120), "InvalidParameter");
    expectPeaksError(() => new SpectrogramConfig(48_000, MAX_QUERY_BINS + 1, 1, WindowType.HANN, 4, 4, -120), "LimitExceeded");
    expectPeaksError(() => new SpectrogramConfig(48_000, 8, -1, WindowType.HANN, 4, 4, -120), "InvalidParameter");
    expectPeaksError(() => new SpectrogramConfig(48_000, 8, MAX_CHUNK_FRAMES + 1, WindowType.HANN, 4, 4, -120), "LimitExceeded");
    expectPeaksError(() => new SpectrogramConfig(48_000, 8, 4, WindowType.HANN, MAX_CHUNK_FRAMES + 1, 4, -120), "LimitExceeded");
    expectPeaksError(() => new SpectrogramConfig(48_000, 8, 4, WindowType.HANN, 4, MAX_QUERY_BINS + 1, -120), "LimitExceeded");
    expectPeaksError(() => new SpectrogramConfig(48_000, 8, 4, "bad" as unknown as WindowType, 4, 4, -120), "InvalidParameter");
    expectPeaksError(() => new SpectrogramConfig(48_000, 8, 4, WindowType.HANN, 4, 4, -250), "InvalidParameter");

    // FFT / STFT errors
    expectPeaksError(() => rfftScalar([]), "StftFailure", "STFT_FAILURE");
    expectPeaksError(() => rfftScalar("bad" as never), "StftFailure");
    expectPeaksError(() => rfftScalar([Number.NaN]), "StftFailure");
    expectPeaksError(() => rfftScalar([Number.MAX_VALUE, Number.MAX_VALUE]), "StftFailure");
    expectPeaksError(() => rfftScalar([Number.MAX_VALUE, Number.MAX_VALUE, Number.MAX_VALUE]), "StftFailure");
    expectPeaksError(() => buildWindow(WindowType.RECTANGULAR, 1 << 21), "LimitExceeded");
    expectPeaksError(() => stft("bad" as never, 4, 2, WindowType.HANN), "StftFailure");
    expectPeaksError(() => stft([], 4, 2, WindowType.HANN), "StftFailure");
    expectPeaksError(() => stft([1, 2], 4, 2, WindowType.HANN), "StftFailure");
    expectPeaksError(() => stft([1, 2], (1 << 20) + 1, 2, WindowType.HANN), "StftFailure");
    expectPeaksError(() => stft([1, 2, Number.NaN, 4], 4, 2, WindowType.HANN), "StftFailure");
    expectPeaksError(() => stft([Number.MAX_VALUE, Number.MAX_VALUE], 2, 1, WindowType.RECTANGULAR), "StftFailure");
    expectPeaksError(() => stft([Number.MAX_VALUE, Number.MAX_VALUE, Number.MAX_VALUE, Number.MAX_VALUE], 4, 1, WindowType.RECTANGULAR), "StftFailure");
    expectPeaksError(() => stft([Number.MAX_VALUE, Number.MAX_VALUE, Number.MAX_VALUE], 3, 1, WindowType.RECTANGULAR), "StftFailure");

    // Pyramid & Spectrogram parameter / bounds rejections
    const p2 = new WaveformPyramid(2, 48_000);
    expectPeaksError(() => p2.pushChunk([[0.1]]), "InvalidParameter");
    expectPeaksError(() => p2.pushChunk([[0.1, 0.2], [0.1]]), "InvalidParameter");
    p2.pushChunk([[0.1, 0.2], [0.1, 0.2]]);
    expectPeaksError(() => p2.updateDirtyRange(0, [[0.1]]), "InvalidParameter");
    expectPeaksError(() => p2.updateDirtyRange(0, [[0.1, 0.2], [0.1]]), "InvalidParameter");
    expectPeaksError(() => p2.updateDirtyRange(0, [[], []]), "InvalidParameter");
    expectPeaksError(() => p2.levelPeaks(-1, 0), "OutOfBounds");
    expectPeaksError(() => p2.levelPeaks(0, MAX_LEVELS), "OutOfBounds");
    expectPeaksError(() => p2.queryPeaks(2, 0, 2, 1), "OutOfBounds");
    expectPeaksError(() => p2.queryPeaks(0, 0, 2, -1), "InvalidParameter");
    expectPeaksError(() => p2.queryPeaks(0, 0, 2, MAX_QUERY_BINS + 1), "LimitExceeded");

    const sc = SpectrogramCache.fromSamples(
      new SpectrogramConfig(48_000, 8, 4, WindowType.HANN, 4, 4, -120),
      Array.from({ length: 16 }, () => 0.1),
    );
    expectPeaksError(() => sc.levelTiles(-1), "OutOfBounds");
    expectPeaksError(() => sc.updateDirtyRange(0, []), "InvalidParameter");
    expectPeaksError(() => sc.updateDirtyRange(0, new Array(MAX_CHUNK_FRAMES + 1).fill(0)), "LimitExceeded");
    expectPeaksError(() => sc.queryTiles(0, 16, 0, 5, -1, 4), "InvalidParameter");
    expectPeaksError(() => sc.queryTiles(0, 16, 0, 5, 4, -1), "InvalidParameter");
    expectPeaksError(() => sc.queryTiles(0, 16, 0, 5, MAX_QUERY_BINS + 1, 4), "LimitExceeded");
    expectPeaksError(() => sc.queryTiles(0, 16, 0, 5, 4, MAX_QUERY_BINS + 1), "LimitExceeded");
    expectPeaksError(() => sc.queryTiles(0, 16, 2, 2, 4, 4), "InvalidParameter");
    expectPeaksError(() => sc.queryTiles(0, 16, 0, 6, 4, 4), "OutOfBounds");

    // PCM errors
    expectPeaksError(() => WaveformPyramid.fromPcmAudio(null as never), "PcmFailure", "PCM_FAILURE");
    expectPeaksError(
      () => WaveformPyramid.fromPcmAudio({ pcmFormat: { sampleRateHz: -1, channelCount: 1 }, samples: [0] }),
      "PcmFailure",
    );
    expectPeaksError(
      () => WaveformPyramid.fromPcmAudio({ pcmFormat: { sampleRateHz: 48_000, channelCount: 2 }, samples: [0, 1, 2] }),
      "PcmFailure",
    );
    expectPeaksError(
      () => WaveformPyramid.fromPcmAudio({ pcmFormat: { sampleRateHz: 48_000, channelCount: 1 }, samples: [40_000] }),
      "PcmFailure",
    );
    const cfgDefault = SpectrogramConfig.default();
    expectPeaksError(
      () => SpectrogramCache.fromPcmAudio(cfgDefault, { pcmFormat: { sampleRateHz: 44_100, channelCount: 1 }, samples: [0] }, 0),
      "InvalidParameter",
    );
    expectPeaksError(
      () => SpectrogramCache.fromPcmAudio(cfgDefault, { pcmFormat: { sampleRateHz: 48_000, channelCount: 1 }, samples: [0] }, 1),
      "OutOfBounds",
    );
  });

  it("F2 regression: enforces assertPlainRecord, Object.prototype isolation, and single-read TOCTOU in extractPcmFields", () => {
    const protoTop = JSON.parse(
      '{"__proto__":{"polluted":1},"pcmFormat":{"channelCount":1,"sampleRateHz":48000},"samples":[0,0]}',
    );
    expectPeaksError(() => WaveformPyramid.fromPcmAudio(protoTop), "InvalidParameter");

    const protoFmt = JSON.parse(
      '{"pcmFormat":{"__proto__":{"x":1},"channelCount":1,"sampleRateHz":48000},"samples":[0,0]}',
    );
    expectPeaksError(() => WaveformPyramid.fromPcmAudio(protoFmt), "InvalidParameter");

    class FakeFmt {
      get channelCount(): number {
        return 1;
      }
      get sampleRateHz(): number {
        return 48_000;
      }
    }
    class FakePcm {
      #fmt = new FakeFmt();
      format(): FakeFmt {
        return this.#fmt;
      }
      get samples(): number[] {
        return [0, 1000];
      }
    }

    const pollutedInst = new FakePcm();
    Object.defineProperty(pollutedInst, "__proto__", { value: { evil: true } });
    expectPeaksError(() => WaveformPyramid.fromPcmAudio(pollutedInst), "InvalidParameter");

    const pollutedFmt = new FakeFmt();
    Object.defineProperty(pollutedFmt, "constructor", { value: () => {} });
    expectPeaksError(
      () => WaveformPyramid.fromPcmAudio({ pcmFormat: pollutedFmt, samples: [0, 0] }),
      "InvalidParameter",
    );

    // Class instance / null-prototype / deep-chain isolation (without mutating Object.prototype)
    class EmptyPcm {}
    class EmptyFmt {}
    expectPeaksError(
      () => WaveformPyramid.fromPcmAudio(new EmptyPcm() as never),
      "PcmFailure",
    );
    expectPeaksError(
      () =>
        WaveformPyramid.fromPcmAudio({
          pcmFormat: new EmptyFmt() as never,
          samples: [0, 0],
        }),
      "InvalidParameter",
    );
    expectPeaksError(
      () => WaveformPyramid.fromPcmAudio({} as never),
      "PcmFailure",
    );
    expectPeaksError(
      () => WaveformPyramid.fromPcmAudio(Object.create(null) as never),
      "PcmFailure",
    );

    // Beyond MAX_PROTO_HOPS (32), prototype chain traversal stops safely
    let deepProto: object = {
      pcmFormat: { channelCount: 1, sampleRateHz: 48_000 },
      samples: [0, 0],
    };
    for (let i = 0; i < 40; i += 1) {
      deepProto = Object.create(deepProto);
    }
    expectPeaksError(
      () => WaveformPyramid.fromPcmAudio(deepProto as never),
      "PcmFailure",
    );

    // Single-read getter TOCTOU check on class instance & plain record
    let fmtReads = 0;
    let chReads = 0;
    let srReads = 0;
    let sampleReads = 0;
    class SingleReadFmt {
      get channelCount(): number {
        chReads += 1;
        return 1;
      }
      get sampleRateHz(): number {
        srReads += 1;
        return 48_000;
      }
    }
    class SingleReadPcm {
      format(): SingleReadFmt {
        fmtReads += 1;
        return new SingleReadFmt();
      }
      get samples(): Int32Array {
        sampleReads += 1;
        return new Int32Array([0, 32_767]);
      }
    }
    const [ch, sr, extracted] = extractPcmFields(new SingleReadPcm());
    assert.equal(ch, 1);
    assert.equal(sr, 48_000);
    assert.equal(extracted.length, 2);
    assert.equal(fmtReads, 1);
    assert.equal(chReads, 1);
    assert.equal(srReads, 1);
    assert.equal(sampleReads, 1);
  });

  it("F3 regression: enforces WeakSet brands and assert* validators for all 5 value/result classes", () => {
    const pk = new WaveformPeak(-0.5, 0.5, 0.25);
    assert.equal(assertWaveformPeak(pk), pk);
    const pqr = new PeakQueryResult(0, 0, 1, 0, 1, [pk]);
    assert.equal(assertPeakQueryResult(pqr), pqr);

    const cell = new SpectrogramCell(0.1, 0.5, 0.2, -10);
    assert.equal(assertSpectrogramCell(cell), cell);
    const tile = new SpectrogramTile(0, 0, 0, 1, 0, 0, 1, 1, [cell]);
    assert.equal(assertSpectrogramTile(tile), tile);
    const sqr = new SpectrogramQueryResult(0, 1, 0, 1, 0, 1, 1, 1, [tile], [cell]);
    assert.equal(assertSpectrogramQueryResult(sqr), sqr);

    const forgedPeak = Object.assign(Object.create(WaveformPeak.prototype), {
      min: -0.5,
      max: 0.5,
      rms: 0.25,
    });
    const forgedPqr = Object.assign(Object.create(PeakQueryResult.prototype), {
      channel: 0,
      startFrame: 0,
      endFrame: 1,
      mipLevel: 0,
      stride: 1,
      peaks: [pk],
    });
    const forgedCell = Object.assign(Object.create(SpectrogramCell.prototype), {
      magMin: 0.1,
      magMax: 0.5,
      magRms: 0.2,
      dbMax: -10,
    });
    const forgedTile = Object.assign(Object.create(SpectrogramTile.prototype), {
      level: 0,
      tileX: 0,
      tileY: 0,
      stride: 1,
      frameOffset: 0,
      binOffset: 0,
      width: 1,
      height: 1,
      cells: [cell],
    });
    const forgedSqr = Object.assign(
      Object.create(SpectrogramQueryResult.prototype),
      {
        startFrame: 0,
        endFrame: 1,
        lowBin: 0,
        highBin: 1,
        mipLevel: 0,
        stride: 1,
        width: 1,
        height: 1,
        tiles: [tile],
        summary: [cell],
      },
    );

    expectPeaksError(() => assertWaveformPeak(forgedPeak), "InvalidParameter");
    expectPeaksError(() => assertPeakQueryResult(forgedPqr), "InvalidParameter");
    expectPeaksError(() => assertSpectrogramCell(forgedCell), "InvalidParameter");
    expectPeaksError(() => assertSpectrogramTile(forgedTile), "InvalidParameter");
    expectPeaksError(() => assertSpectrogramQueryResult(forgedSqr), "InvalidParameter");

    expectPeaksError(() => new PeakQueryResult(0, 0, 1, 0, 1, [forgedPeak]), "InvalidParameter");
    expectPeaksError(() => new SpectrogramTile(0, 0, 0, 1, 0, 0, 1, 1, [forgedCell]), "InvalidParameter");
    expectPeaksError(() => new SpectrogramQueryResult(0, 1, 0, 1, 0, 1, 1, 1, [forgedTile], [cell]), "InvalidParameter");
    expectPeaksError(() => new SpectrogramQueryResult(0, 1, 0, 1, 0, 1, 1, 1, [tile], [forgedCell]), "InvalidParameter");

    const forgedArr = Object.assign(Object.create(Array.prototype), { 0: cell, length: 1 });
    expectPeaksError(() => new SpectrogramTile(0, 0, 0, 1, 0, 0, 1, 1, forgedArr as never), "InvalidParameter");
    expectPeaksError(() => new PeakQueryResult(0, 0, 1, 0, 1, forgedArr as never), "InvalidParameter");

    assert.equal(pk.equals(forgedPeak), false);
    assert.equal(WaveformPeak.prototype.equals.call(forgedPeak, pk), false);
    assert.equal(cell.equals(forgedCell), false);
    assert.equal(SpectrogramCell.prototype.equals.call(forgedCell, cell), false);
    assert.equal(tile.equals(forgedTile), false);
    assert.equal(SpectrogramTile.prototype.equals.call(forgedTile, tile), false);

    expectPeaksError(() => SpectrogramTile.prototype.cell.call(forgedTile, 0, 0), "InvalidParameter");
    expectPeaksError(() => SpectrogramQueryResult.prototype.summaryCell.call(forgedSqr, 0, 0), "InvalidParameter");
  });

  it("F4 regression: safeFormatValue guards Proxy arrays and TypedArray/DataView own byteLength getters", () => {
    const proxyTrap = new Proxy([], {
      get() {
        throw new Error("PROXY_TRAP");
      },
    });
    assert.equal(safeFormatValue(proxyTrap), "[Array(0)]");

    const proxyDescTrap = new Proxy([], {
      getOwnPropertyDescriptor() {
        throw new Error("DESC_TRAP");
      },
    });
    assert.equal(safeFormatValue(proxyDescTrap), "[Array]");

    const { proxy: revoked, revoke } = Proxy.revocable([], {});
    revoke();
    assert.equal(safeFormatValue(revoked), "[Array]");

    class SubArray extends Array<number> {}
    assert.equal(safeFormatValue(new SubArray(1, 2)), "[Array]");
    assert.equal(safeFormatValue([1, 2, 3]), "[Array(3)]");

    const u8 = new Uint8Array(8);
    Object.defineProperty(u8, "byteLength", {
      get() {
        throw new Error("TYPED_ARRAY_TRAP");
      },
    });
    assert.equal(safeFormatValue(u8), "[ArrayBufferView]");
    assert.equal(safeFormatValue(new Uint8Array(8)), "[Uint8Array(8)]");

    const dv = new DataView(new ArrayBuffer(16));
    assert.equal(safeFormatValue(dv), "[DataView(16)]");
    Object.defineProperty(dv, "byteLength", {
      get() {
        throw new Error("DATAVIEW_TRAP");
      },
    });
    assert.equal(safeFormatValue(dv), "[ArrayBufferView]");

    const subDv = new DataView(new ArrayBuffer(4));
    Object.setPrototypeOf(subDv, Object.create(DataView.prototype));
    assert.equal(safeFormatValue(subDv), "[ArrayBufferView]");
  });

  it("F6 regression: rejects negative subnormals before FTZ canonicalization", () => {
    expectPeaksError(() => new WaveformPeak(-1, 1, -1e-31), "InvalidParameter");
    expectPeaksError(() => new WaveformPeak(1e-31, -1e-31, 0.0), "InvalidParameter");
    expectPeaksError(() => new WaveformPeak(-1, 1, Number.NaN as never), "InvalidParameter");

    const okNegZeroPeak = new WaveformPeak(-1, 1, -0.0);
    assert.ok(Object.is(okNegZeroPeak.rms, 0.0));
    const okSubPeak = new WaveformPeak(-1, 1, 1e-31);
    assert.ok(Object.is(okSubPeak.rms, 0.0));

    expectPeaksError(() => new SpectrogramCell(-1e-31, 1, 0, -10), "InvalidParameter");
    expectPeaksError(() => new SpectrogramCell(0, -1e-31, 0, -10), "InvalidParameter");
    expectPeaksError(() => new SpectrogramCell(0, 1, -1e-31, -10), "InvalidParameter");
    expectPeaksError(() => new SpectrogramCell(2e-31, 1e-31, 0, -10), "InvalidParameter");

    const okCell = new SpectrogramCell(-0.0, 1e-31, -0.0, -10);
    assert.ok(Object.is(okCell.magMin, 0.0));
    assert.ok(Object.is(okCell.magMax, 0.0));
    assert.ok(Object.is(okCell.magRms, 0.0));
  });

  it("F7 regression: validates container/length in O(1) and checks WorkBudget upfront before copying elements", () => {
    const trapArr = new Array<number>(100_000).fill(0);
    Object.defineProperty(trapArr, 50, {
      configurable: true,
      get() {
        throw new Error("COPIED_BEFORE_BUDGET_CHECK");
      },
    });

    assert.equal(
      validateDenseArrayHeader(trapArr, "arr", 200_000, "MAX_CHUNK_FRAMES"),
      100_000,
    );
    assert.equal(
      validateSequenceHeader(trapArr, "arr", 200_000, "MAX_CHUNK_FRAMES").length,
      100_000,
    );

    expectPeaksError(() => rfftScalar(trapArr, WorkBudget.new(2)), "WorkBudgetExhausted");
    expectPeaksError(
      () => stft(trapArr, 8, 4, WindowType.HANN, WorkBudget.new(2)),
      "WorkBudgetExhausted",
    );
    expectPeaksError(
      () => WaveformPyramid.fromSamplesWithBudget(48_000, [trapArr], WorkBudget.new(2)),
      "WorkBudgetExhausted",
    );
    expectPeaksError(
      () => WaveformPyramid.fromSamplesF64WithBudget(48_000, [trapArr], WorkBudget.new(2)),
      "WorkBudgetExhausted",
    );

    const pyr = WaveformPyramid.fromSamples(48_000, [new Float32Array(100_000)]);
    expectPeaksError(
      () => pyr.pushChunkWithBudget([trapArr], WorkBudget.new(2)),
      "WorkBudgetExhausted",
    );
    expectPeaksError(
      () => pyr.updateDirtyRangeWithBudget(0, [trapArr], WorkBudget.new(2)),
      "WorkBudgetExhausted",
    );
    expectPeaksError(
      () =>
        WaveformPyramid.fromPcmAudioWithBudget(
          { pcmFormat: { channelCount: 1, sampleRateHz: 48_000 }, samples: trapArr },
          WorkBudget.new(2),
        ),
      "WorkBudgetExhausted",
    );

    const specCfg = new SpectrogramConfig(48_000, 8, 4, WindowType.HANN, 4, 4, -120);
    expectPeaksError(
      () => SpectrogramCache.fromSamplesWithBudget(specCfg, trapArr, WorkBudget.new(2)),
      "WorkBudgetExhausted",
    );
    const cache = SpectrogramCache.fromSamples(specCfg, new Float32Array(100_000));
    expectPeaksError(
      () => cache.pushChunkWithBudget(trapArr, WorkBudget.new(2)),
      "WorkBudgetExhausted",
    );
    expectPeaksError(
      () => cache.updateDirtyRangeWithBudget(0, trapArr, WorkBudget.new(2)),
      "WorkBudgetExhausted",
    );
    expectPeaksError(
      () =>
        SpectrogramCache.fromPcmAudioWithBudget(
          specCfg,
          { pcmFormat: { channelCount: 1, sampleRateHz: 48_000 }, samples: trapArr },
          0,
          WorkBudget.new(2),
        ),
      "WorkBudgetExhausted",
    );

    // Sparse arrays still fail cleanly when budget is sufficient
    const sparse4 = new Array<number>(4);
    sparse4[0] = 1;
    expectPeaksError(() => rfftScalar(sparse4), "StftFailure");
    expectPeaksError(() => stft(sparse4, 2, 1, WindowType.HANN), "StftFailure");
    expectPeaksError(
      () => WaveformPyramid.fromPcmAudio({ pcmFormat: { channelCount: 1, sampleRateHz: 48_000 }, samples: sparse4 }),
      "InvalidParameter",
    );
    expectPeaksError(
      () => SpectrogramCache.fromPcmAudio(specCfg, { pcmFormat: { channelCount: 2, sampleRateHz: 48_000 }, samples: sparse4 }, 0),
      "InvalidParameter",
    );
  });
});
