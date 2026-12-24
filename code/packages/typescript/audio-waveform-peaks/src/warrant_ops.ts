/**
 * Exact-domain `bigint` (`U64`) validation and geometry operations matching
 * `audio-waveform-peaks.warrant` (`AUD07` / `VER04h`).
 *
 * All 7 functions execute purely in checked `[0n, 0xFFFF_FFFF_FFFF_FFFFn]`
 * `bigint` arithmetic with zero floating-point math, zero heap-growth loops,
 * and zero recursion (**CWE-190 / CWE-369 / CWE-674**).
 */

import {
  MAX_CHUNK_FRAMES,
  MAX_LEVELS,
  MAX_QUERY_BINS,
  MAX_SOURCE_FRAMES,
  MAX_TILES,
  MAX_WORK_BUDGET,
  PeaksError,
  U64_MAX,
  validateU64,
} from "./error.js";

const MAX_LEVELS_U64 = BigInt(MAX_LEVELS);
const MAX_SOURCE_FRAMES_U64 = BigInt(MAX_SOURCE_FRAMES);
const MAX_CHUNK_FRAMES_U64 = BigInt(MAX_CHUNK_FRAMES);
const MAX_TILES_U64 = BigInt(MAX_TILES);
const MAX_QUERY_BINS_U64 = BigInt(MAX_QUERY_BINS);
const MAX_WORK_BUDGET_U64 = BigInt(MAX_WORK_BUDGET);

/** Validated total frame count returned by `validateChunkBoundsU64`. */
export interface FrameTotal {
  readonly frames: bigint;
}

/** Selected mipmap level and stride (`2n ** level`) from `selectMipLevelU64`. */
export interface MipChoice {
  readonly level: bigint;
  readonly stride: bigint;
}

/** Validated cumulative tile count returned by `validateTileBudgetU64`. */
export interface TileCount {
  readonly tiles: bigint;
}

/** Remaining work budget returned by `validateWorkBudgetU64`. */
export interface BudgetRemaining {
  readonly remaining: bigint;
}

/** Construct a validated, frozen `FrameTotal` record. */
export function makeFrameTotal(frames: bigint): FrameTotal {
  const f = validateU64("frames", frames);
  if (f > MAX_SOURCE_FRAMES_U64) {
    throw PeaksError.limitExceeded(
      "MAX_SOURCE_FRAMES",
      f,
      MAX_SOURCE_FRAMES_U64,
    );
  }
  return Object.freeze({ frames: f });
}

/** Construct a validated, frozen `MipChoice` record. */
export function makeMipChoice(level: bigint, stride: bigint): MipChoice {
  const lvl = validateU64("level", level);
  const st = validateU64("stride", stride);
  if (lvl >= MAX_LEVELS_U64) {
    throw PeaksError.limitExceeded("MAX_LEVELS", lvl + 1n, MAX_LEVELS_U64);
  }
  if (st !== 1n << lvl) {
    throw PeaksError.invalidParameter(
      "stride",
      `stride ${st} must equal 2^${lvl}`,
    );
  }
  return Object.freeze({ level: lvl, stride: st });
}

/** Construct a validated, frozen `TileCount` record. */
export function makeTileCount(tiles: bigint): TileCount {
  const t = validateU64("tiles", tiles);
  if (t > MAX_TILES_U64) {
    throw PeaksError.limitExceeded("MAX_TILES", t, MAX_TILES_U64);
  }
  return Object.freeze({ tiles: t });
}

/** Construct a validated, frozen `BudgetRemaining` record. */
export function makeBudgetRemaining(remaining: bigint): BudgetRemaining {
  const r = validateU64("remaining", remaining);
  if (r > MAX_WORK_BUDGET_U64) {
    throw PeaksError.limitExceeded(
      "MAX_WORK_BUDGET",
      r,
      MAX_WORK_BUDGET_U64,
    );
  }
  return Object.freeze({ remaining: r });
}

function bitLengthU64(n: bigint): bigint {
  let bits = 0n;
  let x = n;
  // Bounded by 64 iterations for validated U64 inputs (CWE-835).
  for (let i = 0; i < 64 && x > 0n; i++) {
    x >>= 1n;
    bits += 1n;
  }
  return bits;
}

/**
 * 1. Validate half-open frame range `[startFrame, endFrame)` against `totalFrames`
 * and `MAX_SOURCE_FRAMES`.
 */
export function validateFrameRangeU64(
  startFrame: bigint,
  endFrame: bigint,
  totalFrames: bigint,
): readonly [bigint, bigint] {
  const s = validateU64("start_frame", startFrame);
  const e = validateU64("end_frame", endFrame);
  const tot = validateU64("total_frames", totalFrames);
  if (tot > MAX_SOURCE_FRAMES_U64) {
    throw PeaksError.limitExceeded(
      "MAX_SOURCE_FRAMES",
      tot,
      MAX_SOURCE_FRAMES_U64,
    );
  }
  if (s >= e) {
    throw PeaksError.invalidParameter(
      "start_frame",
      "start_frame must be strictly less than end_frame",
    );
  }
  if (e > tot) {
    throw PeaksError.outOfBounds("end_frame exceeds total_frames");
  }
  return Object.freeze([s, e] as const);
}

/**
 * 2. Validate appending `chunkFrames` onto `currentFrames`.
 */
export function validateChunkBoundsU64(
  currentFrames: bigint,
  chunkFrames: bigint,
): FrameTotal {
  const cur = validateU64("current_frames", currentFrames);
  const chk = validateU64("chunk_frames", chunkFrames);
  if (chk === 0n) {
    throw PeaksError.invalidParameter(
      "chunk_frames",
      "chunk length must be >= 1",
    );
  }
  if (chk > MAX_CHUNK_FRAMES_U64) {
    throw PeaksError.limitExceeded(
      "MAX_CHUNK_FRAMES",
      chk,
      MAX_CHUNK_FRAMES_U64,
    );
  }
  const nextTotal = cur + chk;
  if (nextTotal > U64_MAX) {
    throw PeaksError.arithmeticOverflow("chunk total frames");
  }
  if (nextTotal > MAX_SOURCE_FRAMES_U64) {
    throw PeaksError.limitExceeded(
      "MAX_SOURCE_FRAMES",
      nextTotal,
      MAX_SOURCE_FRAMES_U64,
    );
  }
  return Object.freeze({ frames: nextTotal });
}

/**
 * 3. Pick coarsest mipmap level `k in 0..maxLevels` with `2^k <= bucketFrames`.
 */
export function selectMipLevelU64(
  bucketFrames: bigint,
  maxLevels: bigint,
): MipChoice {
  const bf = validateU64("bucket_frames", bucketFrames);
  const ml = validateU64("max_levels", maxLevels);
  if (bf === 0n) {
    throw PeaksError.zeroDivision("select_mip_level_u64 (bucket_frames == 0)");
  }
  if (ml === 0n) {
    throw PeaksError.invalidParameter(
      "max_levels",
      "max_levels must be >= 1",
    );
  }
  if (ml > MAX_LEVELS_U64) {
    throw PeaksError.limitExceeded("MAX_LEVELS", ml, MAX_LEVELS_U64);
  }
  const rawLevel = bitLengthU64(bf) - 1n;
  const maxAllowed = ml - 1n;
  const level = rawLevel < maxAllowed ? rawLevel : maxAllowed;
  const stride = 1n << level;
  return Object.freeze({ level, stride });
}

/**
 * 4. Compute half-open sample span `[bStart, bEnd)` for `bucketIdx` in `[0, numBuckets)`.
 */
export function computeBucketSpanU64(
  startFrame: bigint,
  endFrame: bigint,
  numBuckets: bigint,
  bucketIdx: bigint,
): readonly [bigint, bigint] {
  const s = validateU64("start_frame", startFrame);
  const e = validateU64("end_frame", endFrame);
  const nb = validateU64("num_buckets", numBuckets);
  const idx = validateU64("bucket_idx", bucketIdx);
  if (nb === 0n) {
    throw PeaksError.zeroDivision("compute_bucket_span_u64 (num_buckets == 0)");
  }
  if (nb > MAX_QUERY_BINS_U64) {
    throw PeaksError.limitExceeded("MAX_QUERY_BINS", nb, MAX_QUERY_BINS_U64);
  }
  if (e > MAX_SOURCE_FRAMES_U64) {
    throw PeaksError.limitExceeded(
      "MAX_SOURCE_FRAMES",
      e,
      MAX_SOURCE_FRAMES_U64,
    );
  }
  if (s >= e) {
    throw PeaksError.invalidParameter(
      "start_frame",
      "start_frame must be strictly less than end_frame",
    );
  }
  if (idx >= nb) {
    throw PeaksError.outOfBounds("bucket_idx >= num_buckets");
  }
  const span = e - s;
  const bStart = s + (idx * span) / nb;
  const bEnd = span < nb ? bStart + 1n : s + ((idx + 1n) * span) / nb;
  return Object.freeze([bStart, bEnd] as const);
}

/**
 * 5. Validate adding `tilesX * tilesY` tiles onto `existingTiles`.
 */
export function validateTileBudgetU64(
  tilesX: bigint,
  tilesY: bigint,
  existingTiles: bigint,
): TileCount {
  const tx = validateU64("tiles_x", tilesX);
  const ty = validateU64("tiles_y", tilesY);
  const ex = validateU64("existing_tiles", existingTiles);
  if (tx === 0n || ty === 0n) {
    throw PeaksError.zeroDivision(
      "validate_tile_budget_u64 (zero tile grid dimension)",
    );
  }
  const grid = tx * ty;
  if (grid > U64_MAX) {
    throw PeaksError.arithmeticOverflow("tile grid product");
  }
  const total = ex + grid;
  if (total > U64_MAX) {
    throw PeaksError.arithmeticOverflow("total tile count");
  }
  if (total > MAX_TILES_U64) {
    throw PeaksError.limitExceeded("MAX_TILES", total, MAX_TILES_U64);
  }
  return Object.freeze({ tiles: total });
}

/**
 * 6. Deduct `requested` work units from `remaining` (`<= MAX_WORK_BUDGET`).
 */
export function validateWorkBudgetU64(
  remaining: bigint,
  requested: bigint,
): BudgetRemaining {
  const rem = validateU64("remaining", remaining);
  const req = validateU64("requested", requested);
  if (rem > MAX_WORK_BUDGET_U64) {
    throw PeaksError.limitExceeded(
      "MAX_WORK_BUDGET",
      rem,
      MAX_WORK_BUDGET_U64,
    );
  }
  if (req > rem) {
    throw PeaksError.workBudgetExhausted(Number(req), Number(rem));
  }
  return Object.freeze({ remaining: rem - req });
}

/**
 * 7. Compute half-open STFT frame range `[firstStft, lastStft)` touched by `[dirtyStart, dirtyEnd)`.
 */
export function dirtyStftFrameBoundsU64(
  dirtyStart: bigint,
  dirtyEnd: bigint,
  nFft: bigint,
  hopLength: bigint,
  totalStftFrames: bigint,
): readonly [bigint, bigint] {
  const ds = validateU64("dirty_start", dirtyStart);
  const de = validateU64("dirty_end", dirtyEnd);
  const nf = validateU64("n_fft", nFft);
  const hop = validateU64("hop_length", hopLength);
  const tot = validateU64("total_stft_frames", totalStftFrames);
  if (nf === 0n || hop === 0n) {
    throw PeaksError.zeroDivision(
      "dirty_stft_frame_bounds_u64 (n_fft or hop_length == 0)",
    );
  }
  if (de > MAX_SOURCE_FRAMES_U64) {
    throw PeaksError.limitExceeded(
      "MAX_SOURCE_FRAMES",
      de,
      MAX_SOURCE_FRAMES_U64,
    );
  }
  if (tot > MAX_SOURCE_FRAMES_U64) {
    throw PeaksError.limitExceeded(
      "MAX_SOURCE_FRAMES",
      tot,
      MAX_SOURCE_FRAMES_U64,
    );
  }
  if (ds >= de) {
    throw PeaksError.invalidParameter(
      "dirty_start",
      "dirty_start must be strictly less than dirty_end",
    );
  }
  const firstRaw = ds < nf ? 0n : (ds - nf) / hop + 1n;
  const first = firstRaw < tot ? firstRaw : tot;
  const lastRaw = (de - 1n) / hop + 1n;
  const lastClamped = lastRaw < tot ? lastRaw : tot;
  const last = lastClamped > first ? lastClamped : first;
  return Object.freeze([first, last] as const);
}
