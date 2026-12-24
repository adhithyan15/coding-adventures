import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  DSP_STFT_MAX_FFT_LEN,
  MAX_CHANNELS,
  MAX_CHUNK_FRAMES,
  MAX_LEVELS,
  MAX_QUERY_BINS,
  MAX_SOURCE_FRAMES,
  MAX_TILES,
  MAX_WORK_BUDGET,
  MIN_CHANNELS,
  MIN_SAMPLE_RATE_HZ,
  PeakQueryResult,
  PeaksError,
  SpectrogramCache,
  SpectrogramCell,
  SpectrogramConfig,
  SpectrogramQueryResult,
  SpectrogramTile,
  SUBNORMAL_THRESHOLD,
  U32_MAX,
  U64_MAX,
  WaveformPeak,
  WaveformPyramid,
  WindowType,
  WorkBudget,
  assertSpectrogramCache,
  assertSpectrogramConfig,
  assertWaveformPyramid,
  assertWindowType,
  assertWorkBudget,
  buildWindow,
  computeBucketSpanU64,
  dirtyStftFrameBoundsU64,
  makeBudgetRemaining,
  makeFrameTotal,
  makeMipChoice,
  makeTileCount,
  resolveWorkBudget,
  rfftScalar,
  selectMipLevelU64,
  stft,
  validateChunkBoundsU64,
  validateFrameRangeU64,
  validateTileBudgetU64,
  validateWorkBudgetU64,
} from "../src/index.js";

function bruteForceSpan(
  samples: readonly number[],
  start: number,
  end: number,
): readonly [number, number, number] {
  let minV = Number.POSITIVE_INFINITY;
  let maxV = Number.NEGATIVE_INFINITY;
  let sumSq = 0.0;
  for (let i = start; i < end; i++) {
    const s = samples[i];
    if (s < minV) minV = s;
    if (s > maxV) maxV = s;
    sumSq += s * s;
  }
  let rms = Math.sqrt(sumSq / (end - start));
  if (rms === 0.0 || Math.abs(rms) < SUBNORMAL_THRESHOLD) {
    rms = 0.0;
  }
  return [minV, maxV, rms] as const;
}

describe("AUD07 Unit Tests", () => {
  it("WaveformPyramid incremental push, dirty update, and queryPeaks match exact extrema", () => {
    const pyr = WaveformPyramid.new(2, 48_000);
    assert.equal(pyr.channels(), 2);
    assert.equal(pyr.sampleRateHz(), 48_000);
    assert.equal(pyr.numLevels(), MAX_LEVELS);
    assert.equal(assertWaveformPyramid(pyr), pyr);

    const ch0A = Array.from({ length: 64 }, (_, i) => Math.sin(i * 0.15));
    const ch1A = Array.from({ length: 64 }, (_, i) => -Math.cos(i * 0.15));
    pyr.pushChunk([ch0A, ch1A]);

    const ch0B = Float64Array.from({ length: 64 }, (_, i) =>
      Math.sin((i + 64) * 0.15) * 0.5,
    );
    const ch1B = Float64Array.from({ length: 64 }, (_, i) =>
      -Math.cos((i + 64) * 0.15) * 0.5,
    );
    pyr.pushChunkF64([ch0B, ch1B]);
    assert.equal(pyr.totalFrames(), 128);

    const full0 = [...ch0A, ...Array.from(ch0B)];
    const patch0 = [0.95, -0.88, 0.12, -0.33];
    const patch1 = [-0.5, 0.5, 0.25, -0.25];
    pyr.updateDirtyRange(30, [patch0, patch1]);
    for (let i = 0; i < patch0.length; i++) {
      full0[30 + i] = patch0[i];
    }

    const res = pyr.queryPeaks(0, 10, 110, 10);
    assert.equal(res.mipLevel, 3);
    assert.equal(res.stride, 8);
    assert.equal(res.peaks.length, 10);

    for (let b = 0; b < res.peaks.length; b++) {
      const bStart = 10 + Math.floor((b * 100) / 10);
      const bEnd = 10 + Math.floor(((b + 1) * 100) / 10);
      const [eMin, eMax, eRms] = bruteForceSpan(full0, bStart, bEnd);
      const peak = res.peaks[b];
      assert.equal(peak.min, eMin);
      assert.equal(peak.max, eMax);
      assert.ok(Math.abs(peak.rms - eRms) < 1e-9);
      assert.ok(peak.min <= peak.max);
      assert.ok(peak.rms >= 0.0);
    }
  });

  it("WaveformPyramid f64/f32 constructors, Float32Array input, zoomed-in query, clone, and equals", () => {
    const ch0 = Float32Array.from({ length: 100 }, (_, i) => i * 0.01 - 0.5);
    const pyr32 = WaveformPyramid.fromSamples(44_100, [ch0]);
    assert.equal(pyr32.totalFrames(), 100);

    const pyr = WaveformPyramid.fromSamplesF64(44_100, [
      Array.from({ length: 100 }, (_, i) => i * 0.01 - 0.5),
    ]);
    assert.equal(pyr.totalFrames(), 100);
    assert.equal(pyr.levelPeaks(0, 0).length, 100);

    pyr.updateDirtyRangeF64(10, [[0.75, -0.75]]);
    const res = pyr.queryPeaks(0, 10, 13, 10);
    assert.equal(res.mipLevel, 0);
    assert.equal(res.stride, 1);
    assert.equal(res.peaks.length, 10);
    assert.equal(res.peaks[0].min, 0.75);
    assert.equal(res.peaks[5].min, -0.75);

    const cloned = pyr.clone();
    assert.equal(cloned.equals(pyr), true);
    assert.equal(cloned.equals("bad"), false);
    cloned.pushChunk([[0.25]]);
    assert.equal(cloned.equals(pyr), false);

    const wb = WorkBudget.defaultMax();
    const pyrF64Wb = WaveformPyramid.fromSamplesF64WithBudget(
      48_000,
      [[0.2, -0.4, 0.6, -0.8]],
      wb,
    );
    pyrF64Wb.updateDirtyRangeF64WithBudget(1, [[0.1, -0.1]], wb);
    assert.equal(pyrF64Wb.totalFrames(), 4);
  });

  it("WaveformPyramid level-19 segment-tree reduction handles >= 2^20 frames", () => {
    const pyr = new WaveformPyramid(1, 48_000);
    const blk = new Float32Array(1 << 19);
    blk.fill(0.25);
    pyr.pushChunk([blk]);
    pyr.pushChunk([blk]);
    pyr.pushChunk([[0.5, 0.5, 0.5, 0.5]]);
    const res = pyr.queryPeaks(0, 0, pyr.totalFrames(), 1);
    assert.equal(res.mipLevel, 19);
    assert.equal(res.stride, 1 << 19);
    assert.equal(res.peaks[0].max, 0.5);
    assert.equal(res.peaks[0].min, 0.25);
  });

  it("FFT windows, radix-2, Bluestein, and STFT paths work deterministically", () => {
    assert.equal(assertWindowType(WindowType.HANN), WindowType.HANN);
    assert.equal(buildWindow(WindowType.RECTANGULAR, 1)[0], 1.0);
    assert.equal(buildWindow(WindowType.RECTANGULAR, 4)[2], 1.0);

    const wb = WorkBudget.new(100_000);
    assert.equal(buildWindow(WindowType.RECTANGULAR, 1, wb)[0], 1.0);
    const ham = buildWindow(WindowType.HAMMING, 8, wb);
    const han = buildWindow(WindowType.HANN, 8, wb);
    const blk = buildWindow(WindowType.BLACKMAN, 8, wb);
    assert.equal(ham.length, 8);
    assert.ok(Math.abs(han[0]) < 1e-12);
    assert.ok(Math.abs(blk[0]) < 1e-12);
    assert.ok(wb.spent() === 25);

    // rfftScalar for N=1, N=8 (radix-2), N=6 (Bluestein)
    const r1 = rfftScalar([3.25], wb);
    assert.equal(r1[0], 3.25);
    assert.equal(r1[1], 0.0);

    const r8 = rfftScalar([1, 0, -1, 0, 1, 0, -1, 0], wb);
    assert.equal(r8.length, 10);
    assert.ok(Math.abs(r8[2 * 2] - 4.0) < 1e-9);
    assert.ok(Math.abs(r8[2 * 4]) < 1e-9);

    const r6 = rfftScalar([1, 1, 1, 1, 1, 1], wb);
    assert.equal(r6.length, 8);
    assert.ok(Math.abs(r6[0] - 6.0) < 1e-9);
    assert.ok(Math.abs(r6[2]) < 1e-9);

    // stft for nFft=2 fast path, nFft=8 radix-2, nFft=6 Bluestein
    const sig = Array.from({ length: 16 }, (_, i) => Math.sin(i * 0.4));
    const s2 = stft(sig, 2, 2, WindowType.RECTANGULAR, wb);
    assert.equal(s2.length, 8 * 2 * 2);
    const s8 = stft(sig, 8, 4, WindowType.HANN, wb);
    assert.equal(s8.length, 3 * 5 * 2);
    const s6 = stft(sig, 6, 3, WindowType.HAMMING, wb);
    assert.equal(s6.length, 4 * 4 * 2);
  });

  it("SpectrogramCache incremental push, dirty update, and queryTiles match fresh rebuild", () => {
    const cfg = SpectrogramConfig.new(
      48_000,
      64,
      32,
      WindowType.HANN,
      8,
      16,
      -120.0,
    );
    assert.equal(assertSpectrogramConfig(cfg), cfg);
    assert.equal(cfg.equals(SpectrogramConfig.default()), false);
    assert.equal(cfg.equals("bad"), false);

    const sig = Array.from({ length: 512 }, (_, i) =>
      Math.sin((2.0 * Math.PI * 440.0 * i) / 48_000.0),
    );
    const cache = SpectrogramCache.new(cfg);
    assert.equal(assertSpectrogramCache(cache), cache);
    assert.equal(cache.config(), cfg);
    assert.equal(cache.freqBins(), 33);

    cache.pushChunk(sig.slice(0, 256));
    cache.pushChunk(sig.slice(256));
    assert.equal(cache.totalSourceFrames(), 512);
    assert.equal(cache.totalStftFrames(), 1 + Math.floor((512 - 64) / 32));
    assert.ok(cache.totalTiles() > 0);
    assert.ok(cache.numLevels() > 0);

    const dirty = Array.from({ length: 64 }, () => 0.4);
    cache.updateDirtyRange(128, dirty);
    for (let i = 0; i < 64; i++) {
      sig[128 + i] = 0.4;
    }

    const fresh = SpectrogramCache.fromSamples(cfg, sig);
    assert.equal(cache.equals(fresh), true);
    assert.equal(cache.equals("bad"), false);

    const t0Cache = cache.levelTiles(0);
    const t0Fresh = fresh.levelTiles(0);
    assert.equal(t0Cache.length, t0Fresh.length);
    for (let i = 0; i < t0Cache.length; i++) {
      assert.equal(t0Cache[i].equals(t0Fresh[i]), true);
    }

    const q = cache.queryTiles(0, 512, 0, cache.freqBins(), 6, 12);
    assert.ok(q.width <= 6);
    assert.ok(q.height <= 12);
    assert.ok(q.tiles.length > 0);
    assert.equal(q.summary.length, q.width * q.height);
    for (const cell of q.summary) {
      assert.ok(cell.magMin <= cell.magMax);
      assert.ok(cell.magRms >= 0.0);
      assert.ok(cell.dbMax >= cfg.dbFloor);
    }
    assert.ok(q.summaryCell(0, 0) !== undefined);
    assert.equal(q.summaryCell(q.width, 0), undefined);
  });

  it("SpectrogramCache handles empty frames, tail queries, f64, and clone", () => {
    const cfg = SpectrogramConfig.new(
      48_000,
      64,
      32,
      WindowType.HANN,
      4,
      16,
      -120.0,
    );
    const emptySpec = SpectrogramCache.fromSamples(cfg, [0.1, 0.2, 0.3]);
    assert.equal(emptySpec.totalStftFrames(), 0);
    const qEmpty = emptySpec.queryTiles(0, 3, 0, 10, 4, 4);
    assert.equal(qEmpty.width, 0);
    assert.equal(qEmpty.height, 0);

    const oneFrame = SpectrogramCache.fromSamples(
      cfg,
      Array.from({ length: 80 }, () => 0.1),
    );
    assert.equal(oneFrame.totalStftFrames(), 1);
    const qTail = oneFrame.queryTiles(64, 80, 0, oneFrame.freqBins(), 4, 4);
    assert.equal(qTail.width, 0);
    assert.equal(qTail.height, 0);

    const wb = WorkBudget.defaultMax();
    const specF64 = SpectrogramCache.new(cfg);
    specF64.pushChunkF64(Array.from({ length: 64 }, () => 0.1));
    specF64.pushChunkF64WithBudget(Array.from({ length: 64 }, () => 0.2), wb);
    specF64.updateDirtyRangeF64(0, Array.from({ length: 32 }, () => 0.3));
    specF64.updateDirtyRangeF64WithBudget(
      32,
      Array.from({ length: 32 }, () => -0.3),
      wb,
    );
    const cloned = specF64.clone();
    assert.equal(cloned.equals(specF64), true);
    cloned.pushChunk(Array.from({ length: 32 }, () => 0.05));
    assert.equal(cloned.equals(specF64), false);
  });

  it("PCM16 ingestion supports camelCase, snake_case, and method-style PCM buffers", () => {
    const samples: number[] = [];
    for (let i = 0; i < 1024; i++) {
      const s = Math.trunc(Math.sin(i * 0.05) * 16_000.0);
      samples.push(s, -s);
    }
    const pcmSnake = {
      pcm_format: { sample_rate_hz: 44_100.0, channel_count: 2 },
      samples,
    };
    const pcmCamel = {
      pcmFormat: { sampleRateHz: 44_100.0, channelCount: 2 },
      samples: Int32Array.from(samples),
    };
    const pcmRust = {
      format: () => ({
        sample_rate_hz: () => 44_100.0,
        channel_count: () => 2,
      }),
      samples: () => samples,
    };

    const pyr1 = WaveformPyramid.fromPcmAudio(pcmSnake);
    const pyr2 = WaveformPyramid.fromPcmAudio(pcmCamel);
    const pyr3 = WaveformPyramid.fromPcmAudio(pcmRust);
    assert.equal(pyr1.channels(), 2);
    assert.equal(pyr1.totalFrames(), 1024);
    assert.equal(pyr1.equals(pyr2), true);
    assert.equal(pyr1.equals(pyr3), true);

    const cfg = new SpectrogramConfig(44_100);
    const spec = SpectrogramCache.fromPcmAudio(cfg, pcmCamel, 1);
    assert.equal(spec.totalSourceFrames(), 1024);
    assert.ok(spec.totalStftFrames() > 0);

    const emptyPcm = {
      pcmFormat: { sampleRateHz: 48_000, channelCount: 1 },
      samples: [],
    };
    assert.equal(WaveformPyramid.fromPcmAudio(emptyPcm).totalFrames(), 0);
    assert.equal(
      SpectrogramCache.fromPcmAudio(
        SpectrogramConfig.default(),
        emptyPcm,
        0,
      ).totalSourceFrames(),
      0,
    );
  });

  it("WorkBudget, Warrant v1 known examples, and result records behave accurately", () => {
    assert.ok(MIN_CHANNELS === 1 && MAX_CHANNELS === 16);
    assert.ok(MAX_SOURCE_FRAMES === 268_435_456 && MAX_CHUNK_FRAMES === 1_048_576);
    assert.ok(MAX_TILES === 65_536 && MAX_QUERY_BINS === 16_384);
    assert.ok(MIN_SAMPLE_RATE_HZ === 8_000 && U32_MAX === 0xffff_ffff);
    assert.ok(U64_MAX === 0xffff_ffff_ffff_ffffn);
    assert.ok(DSP_STFT_MAX_FFT_LEN === 1 << 20);

    const wb = WorkBudget.new(100);
    assert.equal(wb.limit(), 100);
    assert.equal(wb.remaining(), 100);
    assert.equal(wb.spent(), 0);
    wb.checkAvailable(40);
    wb.charge(40);
    assert.equal(wb.remaining(), 60);
    assert.equal(wb.spent(), 40);
    assert.equal(wb.equals(WorkBudget.new(100)), false);
    assert.equal(wb.equals("bad"), false);
    assert.equal(assertWorkBudget(wb), wb);
    assert.equal(resolveWorkBudget(undefined).limit(), MAX_WORK_BUDGET);
    assert.equal(resolveWorkBudget(wb), wb);

    assert.deepEqual(validateFrameRangeU64(100n, 500n, 1000n), [100n, 500n]);
    assert.deepEqual(validateChunkBoundsU64(1024n, 512n), makeFrameTotal(1536n));
    assert.deepEqual(selectMipLevelU64(1n, 20n), makeMipChoice(0n, 1n));
    assert.deepEqual(selectMipLevelU64(10n, 20n), makeMipChoice(3n, 8n));
    assert.deepEqual(selectMipLevelU64(1024n, 5n), makeMipChoice(4n, 16n));
    assert.deepEqual(computeBucketSpanU64(100n, 200n, 10n, 3n), [130n, 140n]);
    assert.deepEqual(computeBucketSpanU64(10n, 13n, 10n, 5n), [11n, 12n]);
    assert.deepEqual(validateTileBudgetU64(8n, 4n, 100n), makeTileCount(132n));
    assert.deepEqual(validateWorkBudgetU64(1000n, 250n), makeBudgetRemaining(750n));
    assert.deepEqual(
      dirtyStftFrameBoundsU64(256n, 512n, 256n, 128n, 10n),
      [1n, 4n],
    );

    const pk = new WaveformPeak(-0.5, 0.5, 0.25);
    assert.equal(pk.equals(new WaveformPeak(-0.5, 0.5, 0.25)), true);
    assert.equal(pk.equals("bad"), false);
    const pqr = new PeakQueryResult(0, 0, 10, 0, 1, [pk]);
    assert.equal(pqr.peaks[0].equals(pk), true);

    const cell = new SpectrogramCell(0.1, 0.5, 0.3, -10.0);
    assert.equal(cell.equals(new SpectrogramCell(0.1, 0.5, 0.3, -10.0)), true);
    assert.equal(cell.equals("bad"), false);
    const tile = new SpectrogramTile(0, 0, 0, 1, 0, 0, 1, 1, [cell]);
    assert.equal(tile.cell(0, 0), cell);
    assert.equal(tile.cell(1, 0), undefined);
    assert.equal(tile.equals("bad"), false);
    const sqr = new SpectrogramQueryResult(0, 10, 0, 1, 0, 1, 1, 1, [tile], [cell]);
    assert.equal(sqr.summaryCell(0, 0), cell);

    assert.throws(
      () => validateFrameRangeU64(500n, 500n, 1000n),
      (err: unknown) => err instanceof PeaksError && err.kind === "InvalidParameter",
    );
  });
});
