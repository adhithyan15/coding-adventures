import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { checkProperty } from "@coding-adventures/test-bootstrap";
import {
  MAX_CHUNK_FRAMES,
  MAX_LEVELS,
  MAX_QUERY_BINS,
  MAX_SOURCE_FRAMES,
  MAX_TILES,
  MAX_WORK_BUDGET,
  PeaksError,
  SUBNORMAL_THRESHOLD,
  SpectrogramCache,
  SpectrogramConfig,
  U64_MAX,
  WaveformPyramid,
  WindowType,
  computeBucketSpanU64,
  dirtyStftFrameBoundsU64,
  rfftScalar,
  selectMipLevelU64,
  validateChunkBoundsU64,
  validateFrameRangeU64,
  validateTileBudgetU64,
  validateWorkBudgetU64,
} from "../src/index.js";

function randSampleF32(bits: bigint): number {
  const frac = Number(bits & 0x00ff_ffffn) / 0x0100_0000;
  const raw = (frac * 2.0 - 1.0) * 100.0;
  return Math.abs(raw) < SUBNORMAL_THRESHOLD ? 0.0 : raw;
}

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

describe("AUD07 Property-Based Tests (SplitMix64)", () => {
  it("PBT: all 7 Warrant v1 U64 operations match exact formal models", () => {
    const verdict = checkProperty(
      0x4155_4430_375f_5741n,
      { numTests: 400 },
      (rng) => ({
        s: BigInt(rng.bounded(2000)),
        e: BigInt(rng.bounded(2000)),
        tot: BigInt(rng.bounded(2000)),
        cur: BigInt(rng.bounded(MAX_SOURCE_FRAMES + 100)),
        chk: BigInt(rng.bounded(MAX_CHUNK_FRAMES + 100)),
        bf: BigInt(rng.bounded(1 << 21)),
        ml: BigInt(rng.bounded(MAX_LEVELS + 3)),
        nb: BigInt(rng.bounded(MAX_QUERY_BINS + 16)),
        idx: BigInt(rng.bounded(64)),
        tx: BigInt(rng.bounded(300)),
        ty: BigInt(rng.bounded(300)),
        ex: BigInt(rng.bounded(MAX_TILES + 10)),
        rem: BigInt(rng.bounded(MAX_WORK_BUDGET + 100)),
        req: BigInt(rng.bounded(MAX_WORK_BUDGET + 100)),
        ds: BigInt(rng.bounded(512)),
        de: BigInt(rng.bounded(512)),
        nf: BigInt(rng.bounded(128)),
        hop: BigInt(rng.bounded(64)),
        tstft: BigInt(rng.bounded(128)),
      }),
      (v) => {
        // 1. validateFrameRangeU64
        try {
          const [rs, re] = validateFrameRangeU64(v.s, v.e, v.tot);
          if (v.tot > BigInt(MAX_SOURCE_FRAMES) || v.s >= v.e || v.e > v.tot) return false;
          if (rs !== v.s || re !== v.e) return false;
        } catch (err) {
          if (!(err instanceof PeaksError)) return false;
          const expected =
            v.tot > BigInt(MAX_SOURCE_FRAMES)
              ? "LIMIT_EXCEEDED"
              : v.s >= v.e
                ? "INVALID_PARAMETER"
                : "OUT_OF_BOUNDS";
          if (err.code !== expected) return false;
        }

        // 2. validateChunkBoundsU64
        try {
          const ft = validateChunkBoundsU64(v.cur, v.chk);
          if (
            v.chk === 0n ||
            v.chk > BigInt(MAX_CHUNK_FRAMES) ||
            v.cur + v.chk > BigInt(MAX_SOURCE_FRAMES)
          ) {
            return false;
          }
          if (ft.frames !== v.cur + v.chk) return false;
        } catch (err) {
          if (!(err instanceof PeaksError)) return false;
          const expected =
            v.chk === 0n
              ? "INVALID_PARAMETER"
              : v.chk > BigInt(MAX_CHUNK_FRAMES)
                ? "LIMIT_EXCEEDED"
                : v.cur + v.chk > U64_MAX
                  ? "ARITHMETIC_OVERFLOW"
                  : "LIMIT_EXCEEDED";
          if (err.code !== expected) return false;
        }

        // 3. selectMipLevelU64
        try {
          const mc = selectMipLevelU64(v.bf, v.ml);
          if (mc.level >= v.ml || mc.stride < 1n || mc.stride > v.bf) return false;
          if (mc.stride !== 1n << mc.level) return false;
        } catch (err) {
          if (!(err instanceof PeaksError)) return false;
          const expected =
            v.bf === 0n
              ? "ZERO_DIVISION"
              : v.ml === 0n
                ? "INVALID_PARAMETER"
                : "LIMIT_EXCEEDED";
          if (err.code !== expected) return false;
        }

        // 4. computeBucketSpanU64
        const bIdx = v.nb > 0n ? v.idx % (v.nb + 2n) : 0n;
        try {
          const [bs, be] = computeBucketSpanU64(v.s, v.e, v.nb, bIdx);
          if (bs < v.s || be > v.e || bs >= be) return false;
        } catch (err) {
          if (!(err instanceof PeaksError)) return false;
          const expected =
            v.nb === 0n
              ? "ZERO_DIVISION"
              : v.nb > BigInt(MAX_QUERY_BINS) || v.e > BigInt(MAX_SOURCE_FRAMES)
                ? "LIMIT_EXCEEDED"
                : v.s >= v.e
                  ? "INVALID_PARAMETER"
                  : "OUT_OF_BOUNDS";
          if (err.code !== expected) return false;
        }

        // 5. validateTileBudgetU64
        try {
          const tc = validateTileBudgetU64(v.tx, v.ty, v.ex);
          if (tc.tiles !== v.ex + v.tx * v.ty || tc.tiles > BigInt(MAX_TILES)) return false;
        } catch (err) {
          if (!(err instanceof PeaksError)) return false;
          const expected = v.tx === 0n || v.ty === 0n ? "ZERO_DIVISION" : "LIMIT_EXCEEDED";
          if (err.code !== expected) return false;
        }

        // 6. validateWorkBudgetU64
        try {
          const br = validateWorkBudgetU64(v.rem, v.req);
          if (br.remaining !== v.rem - v.req || br.remaining > v.rem) return false;
        } catch (err) {
          if (!(err instanceof PeaksError)) return false;
          const expected =
            v.rem > BigInt(MAX_WORK_BUDGET) ? "LIMIT_EXCEEDED" : "WORK_BUDGET_EXHAUSTED";
          if (err.code !== expected) return false;
        }

        // 7. dirtyStftFrameBoundsU64
        try {
          const [fs, ls] = dirtyStftFrameBoundsU64(v.ds, v.de, v.nf, v.hop, v.tstft);
          if (fs > ls || ls > v.tstft) return false;
        } catch (err) {
          if (!(err instanceof PeaksError)) return false;
          const expected =
            v.nf === 0n || v.hop === 0n
              ? "ZERO_DIVISION"
              : v.de > BigInt(MAX_SOURCE_FRAMES) || v.tstft > BigInt(MAX_SOURCE_FRAMES)
                ? "LIMIT_EXCEEDED"
                : "INVALID_PARAMETER";
          if (err.code !== expected) return false;
        }

        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: WaveformPyramid incremental push + dirty update + queryPeaks matches brute-force extrema across all levels", () => {
    const verdict = checkProperty(
      0x4155_4430_375f_5042n,
      { numTests: 32 },
      (rng) => {
        const channels = rng.bounded(4) + 1;
        const numPushes = rng.bounded(6) + 2;
        const pushes: number[][][] = [];
        let total = 0;
        for (let p = 0; p < numPushes; p++) {
          const chunkLen = rng.bounded(300) + 1;
          const chunk: number[][] = [];
          for (let c = 0; c < channels; c++) {
            const vals = new Array<number>(chunkLen);
            for (let i = 0; i < chunkLen; i++) {
              vals[i] = randSampleF32(rng.nextU64());
            }
            chunk.push(vals);
          }
          pushes.push(chunk);
          total += chunkLen;
        }
        const dirtyUpdates: Array<{ start: number; patch: number[][] }> = [];
        for (let u = 0; u < 6; u++) {
          const start = rng.bounded(total);
          const maxLen = Math.max(1, Math.min(120, total - start));
          const len = rng.bounded(maxLen) + 1;
          const patch: number[][] = [];
          for (let c = 0; c < channels; c++) {
            const vals = new Array<number>(len);
            for (let i = 0; i < len; i++) {
              vals[i] = randSampleF32(rng.nextU64());
            }
            patch.push(vals);
          }
          dirtyUpdates.push({ start, patch });
        }
        const queries: Array<{ ch: number; s: number; e: number; nb: number }> = [];
        for (let q = 0; q < 16; q++) {
          const ch = rng.bounded(channels);
          const a = rng.bounded(total);
          const b = rng.bounded(total);
          const s = Math.min(a, b);
          const e = a === b ? Math.min(total, a + 1) : Math.max(a, b);
          const nb = rng.bounded(64) + 1;
          queries.push({ ch, s: e > s ? s : 0, e: e > s ? e : 1, nb });
        }
        return { channels, pushes, dirtyUpdates, queries };
      },
      ({ channels, pushes, dirtyUpdates, queries }) => {
        const pyr = new WaveformPyramid(channels, 48_000);
        const refBuf: number[][] = Array.from({ length: channels }, () => []);
        for (const chunk of pushes) {
          pyr.pushChunk(chunk);
          for (let c = 0; c < channels; c++) {
            for (const x of chunk[c]) refBuf[c].push(x);
          }
        }
        for (const upd of dirtyUpdates) {
          pyr.updateDirtyRange(upd.start, upd.patch);
          for (let c = 0; c < channels; c++) {
            for (let i = 0; i < upd.patch[c].length; i++) {
              refBuf[c][upd.start + i] = upd.patch[c][i];
            }
          }
        }

        const total = refBuf[0].length;
        for (let c = 0; c < channels; c++) {
          for (let lvl = 0; lvl < MAX_LEVELS; lvl++) {
            const stride = 1 << lvl;
            const peaks = pyr.levelPeaks(c, lvl);
            const expectedBlocks = Math.floor((total + stride - 1) / stride);
            if (peaks.length !== expectedBlocks) return false;
            for (let b = 0; b < peaks.length; b++) {
              const bStart = b * stride;
              const bEnd = Math.min(bStart + stride, total);
              const [eMin, eMax, eRms] = bruteForceSpan(refBuf[c], bStart, bEnd);
              const p = peaks[b];
              if (p.min !== eMin || p.max !== eMax || p.min > p.max) return false;
              if (Math.abs(p.rms - eRms) > 1e-6 * Math.max(eRms, 1.0)) return false;
            }
          }
        }

        for (const q of queries) {
          const res = pyr.queryPeaks(q.ch, q.s, q.e, q.nb);
          for (let b = 0; b < q.nb; b++) {
            const [bs, be] = computeBucketSpanU64(
              BigInt(q.s),
              BigInt(q.e),
              BigInt(q.nb),
              BigInt(b),
            );
            const [eMin, eMax, eRms] = bruteForceSpan(
              refBuf[q.ch],
              Number(bs),
              Number(be),
            );
            const p = res.peaks[b];
            if (p.min !== eMin || p.max !== eMax || p.min > p.max) return false;
            if (Math.abs(p.rms - eRms) > 1e-6 * Math.max(eRms, 1.0)) return false;
          }
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: SpectrogramCache incremental updates match fresh rebuild across all LOD levels", () => {
    const verdict = checkProperty(
      0x5350_4543_5f50_4254n,
      { numTests: 24 },
      (rng) => {
        const nFft = [16, 24, 32][rng.bounded(3)];
        const hop = Math.max(4, Math.floor(nFft / 2));
        const initLen = nFft + hop * (rng.bounded(6) + 2);
        const sig = Array.from({ length: initLen }, () => randSampleF32(rng.nextU64()) * 0.01);
        const appendLen = rng.bounded(48) + 1;
        const tail = Array.from({ length: appendLen }, () => randSampleF32(rng.nextU64()) * 0.01);
        const dirtyStart = rng.bounded(initLen);
        const dirtyLen = Math.min(24, initLen - dirtyStart) || 1;
        const dirty = Array.from({ length: dirtyLen }, () => randSampleF32(rng.nextU64()) * 0.01);
        return { nFft, hop, sig, tail, dirtyStart, dirty };
      },
      ({ nFft, hop, sig, tail, dirtyStart, dirty }) => {
        const cfg = new SpectrogramConfig(
          48_000,
          nFft,
          hop,
          WindowType.HANN,
          4,
          8,
          -120.0,
        );
        const cache = SpectrogramCache.fromSamples(cfg, sig);
        cache.pushChunk(tail);
        cache.updateDirtyRange(dirtyStart, dirty);

        const full = [...sig, ...tail];
        for (let i = 0; i < dirty.length; i++) {
          full[dirtyStart + i] = dirty[i];
        }
        const fresh = SpectrogramCache.fromSamples(cfg, full);
        if (!cache.equals(fresh)) return false;

        const q = cache.queryTiles(0, full.length, 0, cache.freqBins(), 4, 6);
        for (const c of q.summary) {
          if (c.magMin > c.magMax || c.magRms < 0.0 || c.dbMax < cfg.dbFloor) {
            return false;
          }
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: rfftScalar Bluestein and radix-2 match direct DFT reference", () => {
    const verdict = checkProperty(
      0x4646_545f_5042_5401n,
      { numTests: 30 },
      (rng) => {
        const len = rng.bounded(25) + 2; // covers power-of-2 and primes/composites
        const sig = Array.from({ length: len }, () => randSampleF32(rng.nextU64()) * 0.01);
        return { len, sig };
      },
      ({ len, sig }) => {
        const spec = rfftScalar(sig);
        const bins = Math.floor(len / 2) + 1;
        if (spec.length !== bins * 2) return false;
        for (let k = 0; k < bins; k++) {
          let dftRe = 0.0;
          let dftIm = 0.0;
          for (let n = 0; n < len; n++) {
            const angle = (-2.0 * Math.PI * k * n) / len;
            dftRe += sig[n] * Math.cos(angle);
            dftIm += sig[n] * Math.sin(angle);
          }
          if (Math.abs(spec[2 * k] - dftRe) > 1e-6) return false;
          if (Math.abs(spec[2 * k + 1] - dftIm) > 1e-6) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });
});
