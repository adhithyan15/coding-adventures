/**
 * 2D STFT Spectrogram LOD Tile Cache (`AUD07`).
 *
 * ## Literate Architecture
 *
 * `SpectrogramCache` partitions a time-frequency STFT magnitude/dB spectrogram
 * into fixed-dimension tiles (`tileFrames x tileBins`) across up to
 * `MAX_LEVELS` (`20`) time-LOD levels (`stride = 2^level`), bounded globally
 * by `MAX_TILES` (`65,536`):
 *
 * - **Zero uncharged full-buffer scans or tile clones**: `pushChunk` computes
 *   STFT only for newly completed frames; `updateDirtyRange` recomputes only
 *   the overlapping `[firstStft, lastStft)` frames and stages only the
 *   contiguous dirty column strip per level.
 * - **`O(log N)` zoom/pan rendering (`queryTiles`)**: selects the coarsest LOD
 *   level whose time stride `<= targetTimeStride`, returning intersecting tiles
 *   and a downsampled `width x height` (`<= maxWidth x maxHeight`) grid while
 *   enforcing `WorkBudget` upfront (including radix-2 / Bluestein FFT butterfly
 *   ops and cloned tile cell counts) and inside every inner loop.
 * - **Exact weighted RMS (`CWE-682`)**: combines `magRms^2` weighted by each
 *   column's actual covered level-0 STFT frame count across every LOD level and
 *   query region.
 * - **Atomic data rollback**: every mutating call validates samples, tile
 *   budgets, cumulative allocations (`<= MAX_ALLOC_BYTES`), and `WorkBudget`
 *   before modifying state; spent work remains charged to `WorkBudget`.
 */

import { WorkBudget, resolveWorkBudget } from "./budget.js";
import {
  FLOAT32_BYTES,
  INTEGER_TOLERANCE,
  MAX_CHUNK_FRAMES,
  MAX_LEVELS,
  MAX_QUERY_BINS,
  MAX_SOURCE_FRAMES,
  MAX_TILES,
  PeaksError,
  SPECTROGRAM_CELL_BYTES,
  SampleSequence,
  SequenceHeader,
  canonicalizeSampleF32,
  canonicalizeSampleF64ToF32,
  checkedAllocCount,
  copyDenseArray,
  flushFtzF32,
  readDenseElement,
  safeFormatValue,
  validateFiniteNumber,
  validateNonNegSafeInt,
  validateSampleRate,
  validateSequenceHeader,
  validateSignedSafeInt,
  validateU64,
} from "./error.js";
import {
  DSP_STFT_MAX_SAMPLES,
  WindowType,
  assertWindowType,
  stft,
} from "./fft.js";
import {
  dirtyStftFrameBoundsU64,
  selectMipLevelU64,
  validateChunkBoundsU64,
  validateFrameRangeU64,
  validateTileBudgetU64,
} from "./warrant_ops.js";
import {
  PcmAudioLike,
  extractPcmHeader,
  pcm16ToF32,
} from "./waveform.js";

/** Minimum allowed FFT size (`2`). */
export const MIN_FFT_SIZE = 2;

/** Minimum allowed dB floor (`-200.0` dB). */
export const MIN_DB_FLOOR = -200.0;

/** Maximum allowed dB floor (`-1.0` dB). */
export const MAX_DB_FLOOR = -1.0;

const validConfigs = new WeakSet<SpectrogramConfig>();
const validCaches = new WeakSet<SpectrogramCache>();
const validSpectrogramCells = new WeakSet<SpectrogramCell>();
const validSpectrogramTiles = new WeakSet<SpectrogramTile>();
const validSpectrogramQueryResults = new WeakSet<SpectrogramQueryResult>();
const hasOwn = Object.prototype.hasOwnProperty;

function ceilDiv(num: number, den: number): number {
  return Math.floor((num + den - 1) / den);
}

function bitLengthPos(x: number): number {
  let bits = 0;
  let v = x;
  for (let i = 0; i < 32 && v > 0; i++) {
    v >>= 1;
    bits += 1;
  }
  return bits;
}

/** Validated, immutable configuration for `SpectrogramCache`. */
export class SpectrogramConfig {
  readonly sampleRateHz: number;
  readonly nFft: number;
  readonly hopLength: number;
  readonly window: WindowType;
  readonly tileFrames: number;
  readonly tileBins: number;
  readonly dbFloor: number;

  constructor(
    sampleRateHz = 48_000,
    nFft = 256,
    hopLength = 128,
    window: WindowType = WindowType.HANN,
    tileFrames = 64,
    tileBins = 64,
    dbFloor = -120.0,
  ) {
    this.sampleRateHz = validateSampleRate(sampleRateHz);
    const nf = validateSignedSafeInt("n_fft", nFft);
    const hop = validateSignedSafeInt("hop_length", hopLength);
    const tf = validateSignedSafeInt("tile_frames", tileFrames);
    const tb = validateSignedSafeInt("tile_bins", tileBins);

    if (nf === 0) {
      throw PeaksError.zeroDivision("SpectrogramConfig (n_fft == 0)");
    }
    if (hop === 0) {
      throw PeaksError.zeroDivision("SpectrogramConfig (hop_length == 0)");
    }
    if (tf === 0) {
      throw PeaksError.zeroDivision("SpectrogramConfig (tile_frames == 0)");
    }
    if (tb === 0) {
      throw PeaksError.zeroDivision("SpectrogramConfig (tile_bins == 0)");
    }
    if (nf < MIN_FFT_SIZE) {
      throw PeaksError.invalidParameter(
        "n_fft",
        `n_fft must be >= ${MIN_FFT_SIZE}`,
      );
    }
    if (nf > MAX_QUERY_BINS) {
      throw PeaksError.limitExceeded("MAX_QUERY_BINS", nf, MAX_QUERY_BINS);
    }
    if (hop < 0) {
      throw PeaksError.invalidParameter(
        "hop_length",
        "hop_length must be >= 1",
      );
    }
    if (hop > MAX_CHUNK_FRAMES) {
      throw PeaksError.limitExceeded("MAX_CHUNK_FRAMES", hop, MAX_CHUNK_FRAMES);
    }
    if (tf < 0) {
      throw PeaksError.invalidParameter(
        "tile_frames",
        "tile_frames must be >= 1",
      );
    }
    if (tf > MAX_CHUNK_FRAMES) {
      throw PeaksError.limitExceeded("MAX_CHUNK_FRAMES", tf, MAX_CHUNK_FRAMES);
    }
    if (tb < 0) {
      throw PeaksError.invalidParameter("tile_bins", "tile_bins must be >= 1");
    }
    if (tb > MAX_QUERY_BINS) {
      throw PeaksError.limitExceeded("MAX_QUERY_BINS", tb, MAX_QUERY_BINS);
    }

    const win = assertWindowType(window);
    const dbf = validateFiniteNumber("db_floor", dbFloor);
    if (dbf < MIN_DB_FLOOR || dbf > MAX_DB_FLOOR) {
      throw PeaksError.invalidParameter(
        "db_floor",
        `db_floor must be finite in [${MIN_DB_FLOOR}, ${MAX_DB_FLOOR}]`,
      );
    }

    checkedAllocCount(
      BigInt(tf) * BigInt(tb),
      SPECTROGRAM_CELL_BYTES,
      "single SpectrogramTile",
    );

    this.nFft = nf;
    this.hopLength = hop;
    this.window = win;
    this.tileFrames = tf;
    this.tileBins = tb;
    this.dbFloor = dbf;
    validConfigs.add(this);
    Object.freeze(this);
  }

  /** Construct and validate a `SpectrogramConfig`. */
  static new(
    sampleRateHz: number,
    nFft: number,
    hopLength: number,
    window: WindowType,
    tileFrames: number,
    tileBins: number,
    dbFloor: number,
  ): SpectrogramConfig {
    return new SpectrogramConfig(
      sampleRateHz,
      nFft,
      hopLength,
      window,
      tileFrames,
      tileBins,
      dbFloor,
    );
  }

  /** Construct the default `SpectrogramConfig`. */
  static default(): SpectrogramConfig {
    return new SpectrogramConfig();
  }

  /** Return number of non-negative frequency bins (`floor(nFft / 2) + 1`). */
  freqBins(): number {
    return Math.floor(this.nFft / 2) + 1;
  }

  /** Value equality against another `SpectrogramConfig`. */
  equals(other: unknown): boolean {
    if (!(other instanceof SpectrogramConfig) || !validConfigs.has(other)) {
      return false;
    }
    return (
      this.sampleRateHz === other.sampleRateHz &&
      this.nFft === other.nFft &&
      this.hopLength === other.hopLength &&
      this.window === other.window &&
      this.tileFrames === other.tileFrames &&
      this.tileBins === other.tileBins &&
      Object.is(this.dbFloor, other.dbFloor)
    );
  }
}

/** Validate `config` is a genuine `SpectrogramConfig` via `instanceof` + `WeakSet`. */
export function assertSpectrogramConfig(config: unknown): SpectrogramConfig {
  if (!(config instanceof SpectrogramConfig) || !validConfigs.has(config)) {
    throw PeaksError.invalidParameter(
      "config",
      `expected SpectrogramConfig, got ${safeFormatValue(config)}`,
    );
  }
  return config;
}

/** Immutable time-frequency summary cell stored in a tile or query grid. */
export class SpectrogramCell {
  readonly magMin: number;
  readonly magMax: number;
  readonly magRms: number;
  readonly dbMax: number;

  constructor(magMin: number, magMax: number, magRms: number, dbMax: number) {
    const rawMin = validateFiniteNumber("mag_min", magMin);
    const rawMax = validateFiniteNumber("mag_max", magMax);
    const rawRms = validateFiniteNumber("mag_rms", magRms);
    const rawDb = validateFiniteNumber("db_max", dbMax);
    if (rawMin < 0.0) {
      throw PeaksError.invalidParameter(
        "mag_min",
        `mag_min (${rawMin}) must be >= 0.0`,
      );
    }
    if (rawMin > rawMax) {
      throw PeaksError.invalidParameter(
        "mag_min",
        `mag_min (${rawMin}) must be <= mag_max (${rawMax})`,
      );
    }
    if (rawRms < 0.0) {
      throw PeaksError.invalidParameter(
        "mag_rms",
        `mag_rms (${rawRms}) must be >= 0.0`,
      );
    }
    if (rawDb < MIN_DB_FLOOR) {
      throw PeaksError.invalidParameter(
        "db_max",
        `db_max (${rawDb}) must be >= ${MIN_DB_FLOOR}`,
      );
    }
    this.magMin = flushFtzF32(rawMin);
    this.magMax = flushFtzF32(rawMax);
    this.magRms = flushFtzF32(rawRms);
    this.dbMax = flushFtzF32(rawDb);
    validSpectrogramCells.add(this);
    Object.freeze(this);
  }

  /** Value equality against another `SpectrogramCell`. */
  equals(other: unknown): boolean {
    if (
      !(this instanceof SpectrogramCell) ||
      !validSpectrogramCells.has(this) ||
      !(other instanceof SpectrogramCell) ||
      !validSpectrogramCells.has(other)
    ) {
      return false;
    }
    return (
      Object.is(this.magMin, other.magMin) &&
      Object.is(this.magMax, other.magMax) &&
      Object.is(this.magRms, other.magRms) &&
      Object.is(this.dbMax, other.dbMax)
    );
  }
}

/** Validate `value` is a genuine `SpectrogramCell` via `instanceof` + `WeakSet`. */
export function assertSpectrogramCell(value: unknown): SpectrogramCell {
  if (!(value instanceof SpectrogramCell) || !validSpectrogramCells.has(value)) {
    throw PeaksError.invalidParameter(
      "cell",
      `expected SpectrogramCell, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Single immutable 2D time-frequency tile at LOD `level`. */
export class SpectrogramTile {
  readonly level: number;
  readonly tileX: number;
  readonly tileY: number;
  readonly stride: number;
  readonly frameOffset: number;
  readonly binOffset: number;
  readonly width: number;
  readonly height: number;
  readonly cells: readonly SpectrogramCell[];

  constructor(
    level: number,
    tileX: number,
    tileY: number,
    stride: number,
    frameOffset: number,
    binOffset: number,
    width: number,
    height: number,
    cells: readonly SpectrogramCell[],
  ) {
    const lvl = validateNonNegSafeInt("level", level);
    if (lvl >= MAX_LEVELS) {
      throw PeaksError.limitExceeded("MAX_LEVELS", lvl + 1, MAX_LEVELS);
    }
    const tx = validateNonNegSafeInt("tile_x", tileX);
    const ty = validateNonNegSafeInt("tile_y", tileY);
    if (tx >= MAX_TILES || ty >= MAX_TILES) {
      throw PeaksError.limitExceeded(
        "MAX_TILES",
        Math.max(tx, ty) + 1,
        MAX_TILES,
      );
    }
    const st = validateNonNegSafeInt("stride", stride);
    if (st !== 1 << lvl) {
      throw PeaksError.invalidParameter(
        "stride",
        `stride ${st} must equal 2^${lvl}`,
      );
    }
    const foff = validateNonNegSafeInt("frame_offset", frameOffset);
    const boff = validateNonNegSafeInt("bin_offset", binOffset);
    if (boff > MAX_QUERY_BINS) {
      throw PeaksError.limitExceeded("MAX_QUERY_BINS", boff, MAX_QUERY_BINS);
    }
    const w = validateNonNegSafeInt("width", width);
    const h = validateNonNegSafeInt("height", height);
    if (w === 0 || h === 0) {
      throw PeaksError.zeroDivision("SpectrogramTile (width or height == 0)");
    }
    if (w > MAX_CHUNK_FRAMES) {
      throw PeaksError.limitExceeded("MAX_CHUNK_FRAMES", w, MAX_CHUNK_FRAMES);
    }
    if (h > MAX_QUERY_BINS) {
      throw PeaksError.limitExceeded("MAX_QUERY_BINS", h, MAX_QUERY_BINS);
    }

    const expectedCells = checkedAllocCount(
      BigInt(w) * BigInt(h),
      SPECTROGRAM_CELL_BYTES,
      "SpectrogramTile cells",
    );
    const rawCells = copyDenseArray(
      cells,
      "SpectrogramTile cells",
      expectedCells,
      "MAX_ALLOC_BYTES",
    );
    if (rawCells.length !== expectedCells) {
      throw PeaksError.invalidParameter(
        "cells",
        `expected ${expectedCells} cells (width * height), got ${rawCells.length}`,
      );
    }
    const validatedCells: SpectrogramCell[] = new Array(expectedCells);
    for (let i = 0; i < expectedCells; i++) {
      validatedCells[i] = assertSpectrogramCell(rawCells[i]);
    }

    this.level = lvl;
    this.tileX = tx;
    this.tileY = ty;
    this.stride = st;
    this.frameOffset = foff;
    this.binOffset = boff;
    this.width = w;
    this.height = h;
    this.cells = Object.freeze(validatedCells);
    validSpectrogramTiles.add(this);
    Object.freeze(this);
  }

  /** Lookup cell at local `(col, row)` within this tile, or `undefined` if out of bounds. */
  cell(col: number, row: number): SpectrogramCell | undefined {
    assertSpectrogramTile(this);
    const c = validateSignedSafeInt("col", col);
    const r = validateSignedSafeInt("row", row);
    if (c >= 0 && c < this.width && r >= 0 && r < this.height) {
      return this.cells[c * this.height + r];
    }
    return undefined;
  }

  /** Structural equality against another `SpectrogramTile`. */
  equals(other: unknown): boolean {
    if (
      !(this instanceof SpectrogramTile) ||
      !validSpectrogramTiles.has(this) ||
      !(other instanceof SpectrogramTile) ||
      !validSpectrogramTiles.has(other)
    ) {
      return false;
    }
    if (
      this.level !== other.level ||
      this.tileX !== other.tileX ||
      this.tileY !== other.tileY ||
      this.stride !== other.stride ||
      this.frameOffset !== other.frameOffset ||
      this.binOffset !== other.binOffset ||
      this.width !== other.width ||
      this.height !== other.height ||
      this.cells.length !== other.cells.length
    ) {
      return false;
    }
    for (let i = 0; i < this.cells.length; i++) {
      if (!this.cells[i].equals(other.cells[i])) {
        return false;
      }
    }
    return true;
  }
}

/** Validate `value` is a genuine `SpectrogramTile` via `instanceof` + `WeakSet`. */
export function assertSpectrogramTile(value: unknown): SpectrogramTile {
  if (!(value instanceof SpectrogramTile) || !validSpectrogramTiles.has(value)) {
    throw PeaksError.invalidParameter(
      "tile",
      `expected SpectrogramTile, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Immutable output returned by `SpectrogramCache.queryTiles`. */
export class SpectrogramQueryResult {
  readonly startFrame: number;
  readonly endFrame: number;
  readonly lowBin: number;
  readonly highBin: number;
  readonly mipLevel: number;
  readonly stride: number;
  readonly width: number;
  readonly height: number;
  readonly tiles: readonly SpectrogramTile[];
  readonly summary: readonly SpectrogramCell[];

  constructor(
    startFrame: number,
    endFrame: number,
    lowBin: number,
    highBin: number,
    mipLevel: number,
    stride: number,
    width: number,
    height: number,
    tiles: readonly SpectrogramTile[],
    summary: readonly SpectrogramCell[],
  ) {
    const [s, e] = validateFrameRangeU64(
      BigInt(validateNonNegSafeInt("start_frame", startFrame)),
      BigInt(validateNonNegSafeInt("end_frame", endFrame)),
      BigInt(MAX_SOURCE_FRAMES),
    );
    const lb = validateNonNegSafeInt("low_bin", lowBin);
    const hb = validateNonNegSafeInt("high_bin", highBin);
    if (lb >= hb) {
      throw PeaksError.invalidParameter(
        "low_bin",
        "low_bin must be strictly less than high_bin",
      );
    }
    if (hb > MAX_QUERY_BINS) {
      throw PeaksError.limitExceeded("MAX_QUERY_BINS", hb, MAX_QUERY_BINS);
    }
    const lvl = validateNonNegSafeInt("mip_level", mipLevel);
    if (lvl >= MAX_LEVELS) {
      throw PeaksError.limitExceeded("MAX_LEVELS", lvl + 1, MAX_LEVELS);
    }
    const st = validateNonNegSafeInt("stride", stride);
    if (st !== 1 << lvl) {
      throw PeaksError.invalidParameter(
        "stride",
        `stride ${st} must equal 2^${lvl}`,
      );
    }
    const w = validateNonNegSafeInt("width", width);
    const h = validateNonNegSafeInt("height", height);
    if (w > MAX_QUERY_BINS) {
      throw PeaksError.limitExceeded("MAX_QUERY_BINS", w, MAX_QUERY_BINS);
    }
    if (h > MAX_QUERY_BINS) {
      throw PeaksError.limitExceeded("MAX_QUERY_BINS", h, MAX_QUERY_BINS);
    }

    const rawTiles = copyDenseArray(tiles, "MAX_TILES", MAX_TILES, "MAX_TILES");
    const validatedTiles: SpectrogramTile[] = new Array(rawTiles.length);
    for (let i = 0; i < rawTiles.length; i++) {
      validatedTiles[i] = assertSpectrogramTile(rawTiles[i]);
    }

    const expectedSummary = checkedAllocCount(
      BigInt(w) * BigInt(h),
      SPECTROGRAM_CELL_BYTES,
      "SpectrogramQueryResult summary",
    );
    const rawSum = copyDenseArray(
      summary,
      "SpectrogramQueryResult summary",
      expectedSummary,
      "MAX_ALLOC_BYTES",
    );
    if (rawSum.length !== expectedSummary) {
      throw PeaksError.invalidParameter(
        "summary",
        `expected ${expectedSummary} summary cells, got ${rawSum.length}`,
      );
    }
    const validatedSummary: SpectrogramCell[] = new Array(expectedSummary);
    for (let i = 0; i < expectedSummary; i++) {
      validatedSummary[i] = assertSpectrogramCell(rawSum[i]);
    }

    this.startFrame = Number(s);
    this.endFrame = Number(e);
    this.lowBin = lb;
    this.highBin = hb;
    this.mipLevel = lvl;
    this.stride = st;
    this.width = w;
    this.height = h;
    this.tiles = Object.freeze(validatedTiles);
    this.summary = Object.freeze(validatedSummary);
    validSpectrogramQueryResults.add(this);
    Object.freeze(this);
  }

  /** Lookup summary cell at `(col, row)`, or `undefined` if out of bounds. */
  summaryCell(col: number, row: number): SpectrogramCell | undefined {
    assertSpectrogramQueryResult(this);
    const c = validateSignedSafeInt("col", col);
    const r = validateSignedSafeInt("row", row);
    if (c >= 0 && c < this.width && r >= 0 && r < this.height) {
      return this.summary[c * this.height + r];
    }
    return undefined;
  }
}

/** Validate `value` is a genuine `SpectrogramQueryResult` via `instanceof` + `WeakSet`. */
export function assertSpectrogramQueryResult(
  value: unknown,
): SpectrogramQueryResult {
  if (
    !(value instanceof SpectrogramQueryResult) ||
    !validSpectrogramQueryResults.has(value)
  ) {
    throw PeaksError.invalidParameter(
      "spectrogram_query_result",
      `expected SpectrogramQueryResult, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

class TileBuf {
  readonly level: number;
  readonly tileX: number;
  readonly tileY: number;
  readonly stride: number;
  readonly frameOffset: number;
  readonly binOffset: number;
  width: number;
  readonly height: number;
  readonly cells: SpectrogramCell[];

  constructor(
    level: number,
    tileX: number,
    tileY: number,
    stride: number,
    frameOffset: number,
    binOffset: number,
    width: number,
    height: number,
    cells: SpectrogramCell[],
  ) {
    this.level = level;
    this.tileX = tileX;
    this.tileY = tileY;
    this.stride = stride;
    this.frameOffset = frameOffset;
    this.binOffset = binOffset;
    this.width = width;
    this.height = height;
    this.cells = cells;
  }

  toPublic(): SpectrogramTile {
    return new SpectrogramTile(
      this.level,
      this.tileX,
      this.tileY,
      this.stride,
      this.frameOffset,
      this.binOffset,
      this.width,
      this.height,
      this.cells,
    );
  }

  clone(): TileBuf {
    return new TileBuf(
      this.level,
      this.tileX,
      this.tileY,
      this.stride,
      this.frameOffset,
      this.binOffset,
      this.width,
      this.height,
      this.cells.slice(),
    );
  }

  equals(other: TileBuf): boolean {
    if (
      this.level !== other.level ||
      this.tileX !== other.tileX ||
      this.tileY !== other.tileY ||
      this.stride !== other.stride ||
      this.frameOffset !== other.frameOffset ||
      this.binOffset !== other.binOffset ||
      this.width !== other.width ||
      this.height !== other.height ||
      this.cells.length !== other.cells.length
    ) {
      return false;
    }
    for (let i = 0; i < this.cells.length; i++) {
      if (!this.cells[i].equals(other.cells[i])) {
        return false;
      }
    }
    return true;
  }
}

function fftOpsPerFrame(nFft: number): number {
  if ((nFft & (nFft - 1)) === 0) {
    const log2N = Math.max(1, bitLengthPos(nFft) - 1);
    return nFft + nFft * log2N;
  }
  const minLen = Math.max(1, 2 * nFft - 1);
  const m = 1 << bitLengthPos(minLen - 1);
  const log2M = Math.max(1, bitLengthPos(m) - 1);
  return nFft + 3 * m * log2M + 2 * nFft;
}

function estimateStftAndTileWork(
  sampleLen: number,
  firstStft: number,
  lastStft: number,
  totalStftFrames: number,
  nFft: number,
  freqBins: number,
  numLevels: number,
): number {
  const dirtyFrames = Math.max(0, lastStft - firstStft);
  if (dirtyFrames === 0) {
    return sampleLen;
  }
  const perFrameFft = fftOpsPerFrame(nFft);
  let total =
    sampleLen + dirtyFrames * perFrameFft + dirtyFrames * freqBins * 2;
  let lo = firstStft;
  let hi = lastStft;
  let lvl = 1;
  const limitLvl = Math.max(1, numLevels);
  while (lvl < limitLvl && lo < totalStftFrames) {
    const loK = Math.floor(lo / 2);
    const hiK = Math.floor((hi + 1) / 2);
    const colsK = Math.max(0, hiK - loK);
    total += colsK * freqBins;
    lo = loK;
    hi = hiK;
    lvl += 1;
  }
  return total;
}

function computeTotalStftFrames(
  totalSource: number,
  nFft: number,
  hopLength: number,
): number {
  if (totalSource < nFft) {
    return 0;
  }
  return 1 + Math.floor((totalSource - nFft) / hopLength);
}

function computeTileLayout(
  totalSourceFrames: number,
  totalStftFrames: number,
  freqBins: number,
  tileFrames: number,
  tilesY: number,
): readonly [number[], number] {
  if (totalStftFrames === 0) {
    checkedAllocCount(
      totalSourceFrames,
      FLOAT32_BYTES,
      "SpectrogramCache sample buffer",
    );
    return [[], 0] as const;
  }

  const tilesXPerLevel: number[] = [];
  let totalTiles = 0n;
  let totalCells = 0n;
  const tilesYBig = BigInt(tilesY);

  for (let lvl = 0; lvl < MAX_LEVELS; lvl++) {
    const stride = 1 << lvl;
    const gridFrames = ceilDiv(totalStftFrames, stride);
    const tilesX = ceilDiv(gridFrames, tileFrames);
    const checked = validateTileBudgetU64(
      BigInt(tilesX),
      tilesYBig,
      totalTiles,
    );
    totalTiles = checked.tiles;
    tilesXPerLevel.push(tilesX);
    totalCells += BigInt(gridFrames) * BigInt(freqBins);
    if (gridFrames <= 1) {
      break;
    }
  }

  const cumulativeBytes =
    BigInt(totalSourceFrames) * BigInt(FLOAT32_BYTES) +
    totalCells * BigInt(SPECTROGRAM_CELL_BYTES);
  checkedAllocCount(cumulativeBytes, 1, "SpectrogramCache cumulative memory");
  const totalTilesNum = Number(totalTiles);
  if (totalTilesNum > MAX_TILES) {
    throw PeaksError.limitExceeded("MAX_TILES", totalTilesNum, MAX_TILES);
  }
  return [tilesXPerLevel, totalTilesNum] as const;
}

function colFrameCount(
  col: number,
  level: number,
  totalStftFrames: number,
): number {
  const stride = 1 << level;
  const start = col * stride;
  if (start >= totalStftFrames) {
    return 0;
  }
  return Math.min(totalStftFrames - start, stride);
}

function combineTwoCellsWeighted(
  a: SpectrogramCell,
  wA: number,
  b: SpectrogramCell,
  wB: number,
  dbFloor: number,
): SpectrogramCell {
  const magMin = Math.min(a.magMin, b.magMin);
  const magMax = Math.max(a.magMax, b.magMax);
  const dbMax = Math.max(a.dbMax, b.dbMax, dbFloor);
  const totalW = wA + wB;
  let rmsRaw: number;
  if (totalW === 0) {
    rmsRaw = 0.0;
  } else {
    const sumSq = a.magRms * a.magRms * wA + b.magRms * b.magRms * wB;
    rmsRaw = Math.sqrt(sumSq / totalW);
  }
  return new SpectrogramCell(magMin, magMax, rmsRaw, dbMax);
}

function computeStftCellsForRange(
  config: SpectrogramConfig,
  firstStft: number,
  lastStft: number,
  readSample: (idx: number) => number,
  budget: WorkBudget,
): SpectrogramCell[] {
  const nf = config.nFft;
  const hop = config.hopLength;
  const bins = config.freqBins();
  const totalFrames = lastStft - firstStft;
  checkedAllocCount(
    BigInt(totalFrames) * BigInt(bins),
    SPECTROGRAM_CELL_BYTES,
    "STFT dirty cells",
  );
  const cells: SpectrogramCell[] = [];

  const floatsPerFrame = bins * 2;
  const maxFramesByOut = Math.max(
    1,
    Math.floor(DSP_STFT_MAX_SAMPLES / floatsPerFrame),
  );
  const maxFramesByIn =
    nf <= DSP_STFT_MAX_SAMPLES
      ? Math.floor((DSP_STFT_MAX_SAMPLES - nf) / hop) + 1
      : 1;
  const batchCap = Math.max(
    1,
    Math.min(MAX_CHUNK_FRAMES, maxFramesByOut, maxFramesByIn),
  );

  const perFrameFftOps = fftOpsPerFrame(nf);
  let cur = firstStft;
  while (cur < lastStft) {
    const batchFrames = Math.min(lastStft - cur, batchCap);
    budget.charge(batchFrames * perFrameFftOps);

    const sigStart = cur * hop;
    const sigLen = (batchFrames - 1) * hop + nf;
    const sig = new Float64Array(sigLen);
    for (let i = 0; i < sigLen; i++) {
      sig[i] = readSample(sigStart + i);
    }

    const spec = stft(sig, nf, hop, config.window);
    const expected = batchFrames * bins * 2;
    if (spec.length !== expected) {
      throw PeaksError.stftFailure(
        `unexpected STFT output length ${spec.length} != ${expected}`,
      );
    }

    for (let m = 0; m < batchFrames; m++) {
      const frameOff = m * bins * 2;
      for (let k = 0; k < bins; k++) {
        budget.charge(1);
        const re = spec[frameOff + 2 * k];
        const im = spec[frameOff + 2 * k + 1];
        const magF64 = Math.hypot(re, im);
        if (!Number.isFinite(magF64)) {
          throw PeaksError.stftFailure("non-finite STFT magnitude");
        }
        const mag = flushFtzF32(magF64);
        const dbRaw = 20.0 * Math.log10(Math.max(magF64, 1.0e-12));
        const dbMax = flushFtzF32(Math.max(dbRaw, config.dbFloor));
        cells.push(new SpectrogramCell(mag, mag, mag, dbMax));
      }
    }
    cur += batchFrames;
  }
  return cells;
}

interface StagedTilePatch {
  readonly level: number;
  readonly colLo: number;
  readonly colHi: number;
  readonly gridFrames: number;
  readonly targetTx: number;
  readonly cells: SpectrogramCell[];
}

function stageDirtyTilePatches(
  existingLevels: readonly (readonly TileBuf[])[],
  targetTxPerLevel: readonly number[],
  tilesY: number,
  tileFrames: number,
  tileBins: number,
  totalStftFrames: number,
  freqBins: number,
  dbFloor: number,
  dirtyL0Start: number,
  dirtyL0End: number,
  l0Cells: SpectrogramCell[],
  budget: WorkBudget,
): StagedTilePatch[] {
  const numLevels = targetTxPerLevel.length;
  if (numLevels === 0) {
    return [];
  }

  budget.charge((dirtyL0End - dirtyL0Start) * freqBins);
  const staged: StagedTilePatch[] = [
    {
      level: 0,
      colLo: dirtyL0Start,
      colHi: dirtyL0End,
      gridFrames: totalStftFrames,
      targetTx: targetTxPerLevel[0],
      cells: l0Cells,
    },
  ];

  let loCol = dirtyL0Start;
  let hiCol = dirtyL0End;
  for (let lvl = 1; lvl < numLevels; lvl++) {
    const targetTx = targetTxPerLevel[lvl];
    const loK = Math.floor(loCol / 2);
    const hiK = Math.floor((hiCol + 1) / 2);
    const strideK = 1 << lvl;
    const gridFramesK = ceilDiv(totalStftFrames, strideK);
    const prevGridFrames = ceilDiv(totalStftFrames, 1 << (lvl - 1));

    const prevPatch = staged[lvl - 1];
    const prevColLo = prevPatch.colLo;
    const prevColHi = prevPatch.colHi;
    const prevCells = prevPatch.cells;
    const prevLevel = lvl - 1 < existingLevels.length ? existingLevels[lvl - 1] : [];

    const cellsK: SpectrogramCell[] = [];
    for (let colK = loK; colK < hiK; colK++) {
      const c0 = colK * 2;
      const c1 = c0 + 1 < prevGridFrames ? c0 + 1 : -1;
      const w0 = colFrameCount(c0, lvl - 1, totalStftFrames);
      const w1 = c1 >= 0 ? colFrameCount(c1, lvl - 1, totalStftFrames) : 0;
      const c0InPatch = c0 >= prevColLo && c0 < prevColHi;
      const c1InPatch = c1 >= 0 && c1 >= prevColLo && c1 < prevColHi;

      const c0Tx = Math.floor(c0 / tileFrames);
      const c0Lc = c0 % tileFrames;
      const c1Tx = c1 >= 0 ? Math.floor(c1 / tileFrames) : 0;
      const c1Lc = c1 >= 0 ? c1 % tileFrames : 0;

      for (let binIdx = 0; binIdx < freqBins; binIdx++) {
        budget.charge(1);
        let cell0: SpectrogramCell;
        if (c0InPatch) {
          cell0 = prevCells[(c0 - prevColLo) * freqBins + binIdx];
        } else {
          const ty = Math.floor(binIdx / tileBins);
          const lb = binIdx % tileBins;
          const t0 = prevLevel[c0Tx * tilesY + ty];
          cell0 = t0.cells[c0Lc * t0.height + lb];
        }

        let cell: SpectrogramCell;
        if (c1 >= 0) {
          let cell1: SpectrogramCell;
          if (c1InPatch) {
            cell1 = prevCells[(c1 - prevColLo) * freqBins + binIdx];
          } else {
            const ty = Math.floor(binIdx / tileBins);
            const lb = binIdx % tileBins;
            const t1 = prevLevel[c1Tx * tilesY + ty];
            cell1 = t1.cells[c1Lc * t1.height + lb];
          }
          cell = combineTwoCellsWeighted(cell0, w0, cell1, w1, dbFloor);
        } else {
          cell = cell0;
        }
        cellsK.push(cell);
      }
    }

    staged.push({
      level: lvl,
      colLo: loK,
      colHi: hiK,
      gridFrames: gridFramesK,
      targetTx,
      cells: cellsK,
    });
    loCol = loK;
    hiCol = hiK;
  }

  return staged;
}

function commitStagedTilePatches(
  levels: TileBuf[][],
  staged: readonly StagedTilePatch[],
  tilesY: number,
  tileFrames: number,
  tileBins: number,
  freqBins: number,
  dbFloor: number,
): void {
  const zeroCell = new SpectrogramCell(0.0, 0.0, 0.0, dbFloor);

  for (let sIdx = 0; sIdx < staged.length; sIdx++) {
    const { level: lvl, colLo, colHi, gridFrames, targetTx, cells: patchCells } =
      staged[sIdx];
    while (levels.length <= lvl) {
      levels.push([]);
    }
    const target = levels[lvl];
    const stride = 1 << lvl;
    const existingTx = Math.floor(target.length / Math.max(1, tilesY));

    if (existingTx > 0) {
      const tailTx = existingTx - 1;
      const newW = Math.min(gridFrames - tailTx * tileFrames, tileFrames);
      for (let ty = 0; ty < tilesY; ty++) {
        const tile = target[tailTx * tilesY + ty];
        if (tile.width !== newW) {
          const needed = newW * tile.height;
          const curLen = tile.cells.length;
          if (needed > curLen) {
            for (let k = curLen; k < needed; k++) {
              tile.cells.push(zeroCell);
            }
          } else if (needed < curLen) {
            tile.cells.length = needed;
          }
          tile.width = newW;
        }
      }
    }

    for (let tx = existingTx; tx < targetTx; tx++) {
      const colStart = tx * tileFrames;
      const width = Math.min(gridFrames - colStart, tileFrames);
      for (let ty = 0; ty < tilesY; ty++) {
        const binOffset = ty * tileBins;
        const height = Math.min(freqBins - binOffset, tileBins);
        const initCells = new Array<SpectrogramCell>(width * height);
        for (let i = 0; i < initCells.length; i++) {
          initCells[i] = zeroCell;
        }
        target.push(
          new TileBuf(
            lvl,
            tx,
            ty,
            stride,
            colStart * stride,
            binOffset,
            width,
            height,
            initCells,
          ),
        );
      }
    }

    for (let col = colLo; col < colHi; col++) {
      const tx = Math.floor(col / tileFrames);
      const localCol = col % tileFrames;
      const srcBase = (col - colLo) * freqBins;
      for (let ty = 0; ty < tilesY; ty++) {
        const tile = target[tx * tilesY + ty];
        const h = tile.height;
        const binOff = tile.binOffset;
        const dstOff = localCol * h;
        for (let r = 0; r < h; r++) {
          tile.cells[dstOff + r] = patchCells[srcBase + binOff + r];
        }
      }
    }
  }
}

function reduceLevelRegion(
  levelTiles: readonly TileBuf[],
  level: number,
  totalStftFrames: number,
  tilesY: number,
  tileFrames: number,
  tileBins: number,
  colStart: number,
  colEnd: number,
  binStart: number,
  binEnd: number,
  dbFloor: number,
  budget: WorkBudget,
): SpectrogramCell {
  let magMin = Number.POSITIVE_INFINITY;
  let magMax = Number.NEGATIVE_INFINITY;
  let dbMax = dbFloor;
  let sumSq = 0.0;
  let totalWeight = 0;

  for (let c = colStart; c < colEnd; c++) {
    const tx = Math.floor(c / tileFrames);
    const lc = c % tileFrames;
    const colWeight = colFrameCount(c, level, totalStftFrames);
    for (let b = binStart; b < binEnd; b++) {
      budget.charge(1);
      const ty = Math.floor(b / tileBins);
      const lb = b % tileBins;
      const tile = levelTiles[tx * tilesY + ty];
      const cell = tile.cells[lc * tile.height + lb];
      if (cell.magMin < magMin) magMin = cell.magMin;
      if (cell.magMax > magMax) magMax = cell.magMax;
      if (cell.dbMax > dbMax) dbMax = cell.dbMax;
      sumSq += cell.magRms * cell.magRms * colWeight;
      totalWeight += colWeight;
    }
  }

  if (totalWeight === 0) {
    throw PeaksError.zeroDivision("reduceLevelRegion (empty region)");
  }
  const magRms = flushFtzF32(Math.sqrt(sumSq / totalWeight));
  return new SpectrogramCell(magMin, magMax, magRms, dbMax);
}

/** Headless 2D STFT spectrogram LOD tile cache (`AUD07`). */
export class SpectrogramCache {
  readonly #config: SpectrogramConfig;
  readonly #freqBins: number;
  readonly #tilesY: number;
  #samples: number[];
  #totalStftFrames: number;
  #levels: TileBuf[][];
  #totalTiles: number;

  constructor(config: SpectrogramConfig) {
    const cfg = assertSpectrogramConfig(config);
    this.#config = cfg;
    this.#freqBins = cfg.freqBins();
    this.#tilesY = ceilDiv(this.#freqBins, cfg.tileBins);
    this.#samples = [];
    this.#totalStftFrames = 0;
    this.#levels = [];
    this.#totalTiles = 0;
    validCaches.add(this);
  }

  /** Construct an empty `SpectrogramCache`. */
  static new(config: SpectrogramConfig): SpectrogramCache {
    return new SpectrogramCache(config);
  }

  /** Construct a `SpectrogramCache` from a mono sample sequence. */
  static fromSamples(
    config: SpectrogramConfig,
    samples: SampleSequence,
  ): SpectrogramCache {
    return SpectrogramCache.fromSamplesWithBudget(
      config,
      samples,
      WorkBudget.defaultMax(),
    );
  }

  /** Construct a `SpectrogramCache` from a mono sample sequence charging `budget`. */
  static fromSamplesWithBudget(
    config: SpectrogramConfig,
    samples: SampleSequence,
    budget: WorkBudget,
  ): SpectrogramCache {
    const resolved = resolveWorkBudget(budget);
    const cache = new SpectrogramCache(config);
    cache.pushChunkWithBudget(samples, resolved);
    return cache;
  }

  /** Construct a `SpectrogramCache` from one channel of PCM16 audio. */
  static fromPcmAudio(
    config: SpectrogramConfig,
    pcm: PcmAudioLike,
    channel: number,
  ): SpectrogramCache {
    return SpectrogramCache.fromPcmAudioWithBudget(
      config,
      pcm,
      channel,
      WorkBudget.defaultMax(),
    );
  }

  /** Construct a `SpectrogramCache` from PCM16 charging `budget`. */
  static fromPcmAudioWithBudget(
    config: SpectrogramConfig,
    pcm: PcmAudioLike,
    channel: number,
    budget: WorkBudget,
  ): SpectrogramCache {
    const resolved = resolveWorkBudget(budget);
    const cache = new SpectrogramCache(config);
    const [chCount, pcmSr, samples, nSamples] = extractPcmHeader(pcm);
    if (Math.abs(pcmSr - cache.#config.sampleRateHz) > INTEGER_TOLERANCE) {
      throw PeaksError.invalidParameter(
        "sample_rate_hz",
        `PCM sample rate ${pcmSr} Hz does not match SpectrogramConfig sample_rate_hz ${cache.#config.sampleRateHz} Hz`,
      );
    }
    const chIdx = validateSignedSafeInt("channel", channel);
    if (chIdx < 0 || chIdx >= chCount) {
      throw PeaksError.outOfBounds("channel index exceeds PCM channel count");
    }
    if (nSamples === 0) {
      return cache;
    }
    if (nSamples % chCount !== 0) {
      throw PeaksError.pcmFailure(
        "PCM sample buffer length is not divisible by channel count",
      );
    }
    const total = nSamples / chCount;
    if (total > MAX_SOURCE_FRAMES) {
      throw PeaksError.limitExceeded(
        "MAX_SOURCE_FRAMES",
        total,
        MAX_SOURCE_FRAMES,
      );
    }

    const isArr = Array.isArray(samples);
    let offset = 0;
    while (offset < total) {
      const chunkFrames = Math.min(total - offset, MAX_CHUNK_FRAMES);
      const nextTotal = Number(
        validateChunkBoundsU64(
          BigInt(cache.#samples.length),
          BigInt(chunkFrames),
        ).frames,
      );
      const oldStft = cache.#totalStftFrames;
      const newStft = computeTotalStftFrames(
        nextTotal,
        cache.#config.nFft,
        cache.#config.hopLength,
      );
      const [tilesXPerLevel] = computeTileLayout(
        nextTotal,
        newStft,
        cache.#freqBins,
        cache.#config.tileFrames,
        cache.#tilesY,
      );
      const est = estimateStftAndTileWork(
        chunkFrames,
        oldStft,
        newStft,
        newStft,
        cache.#config.nFft,
        cache.#freqBins,
        tilesXPerLevel.length,
      );
      resolved.checkAvailable(est + chunkFrames);

      const chBuf = new Array<number>(chunkFrames);
      for (let f = 0; f < chunkFrames; f++) {
        const base = (offset + f) * chCount;
        if (isArr) {
          for (let c = 0; c < chCount; c++) {
            if (!hasOwn.call(samples, base + c)) {
              throw PeaksError.invalidParameter(
                "samples",
                `sparse array hole at index ${base + c}`,
              );
            }
          }
        }
        resolved.charge(1);
        const raw = isArr
          ? (samples as readonly unknown[])[base + chIdx]
          : (samples as Int32Array)[base + chIdx];
        chBuf[f] = pcm16ToF32(raw);
      }
      cache.pushChunkWithBudget(chBuf, resolved);
      offset += chunkFrames;
    }
    return cache;
  }

  /** Return active `SpectrogramConfig`. */
  config(): SpectrogramConfig {
    return this.#config;
  }

  /** Return number of frequency bins (`floor(nFft / 2) + 1`). */
  freqBins(): number {
    return this.#freqBins;
  }

  /** Return total source audio frames stored. */
  totalSourceFrames(): number {
    return this.#samples.length;
  }

  /** Return total strict-mode STFT frames currently cached. */
  totalStftFrames(): number {
    return this.#totalStftFrames;
  }

  /** Return number of active LOD levels (`<= MAX_LEVELS`). */
  numLevels(): number {
    return this.#levels.length;
  }

  /** Return total cached tiles across all LOD levels. */
  totalTiles(): number {
    return this.#totalTiles;
  }

  /** Return read-only frozen array of cached tiles at `level`. */
  levelTiles(level: number): readonly SpectrogramTile[] {
    const lvl = validateSignedSafeInt("level", level);
    if (lvl < 0 || lvl >= this.#levels.length) {
      throw PeaksError.outOfBounds("spectrogram LOD level out of bounds");
    }
    const src = this.#levels[lvl];
    const out: SpectrogramTile[] = new Array(src.length);
    for (let i = 0; i < src.length; i++) {
      out[i] = src[i].toPublic();
    }
    return Object.freeze(out);
  }

  /** Return an independent deep copy of this cache. */
  clone(): SpectrogramCache {
    const copy = new SpectrogramCache(this.#config);
    copy.#samples = this.#samples.slice();
    copy.#totalStftFrames = this.#totalStftFrames;
    copy.#totalTiles = this.#totalTiles;
    for (let lvl = 0; lvl < this.#levels.length; lvl++) {
      const srcLvl = this.#levels[lvl];
      const dstLvl: TileBuf[] = new Array(srcLvl.length);
      for (let i = 0; i < srcLvl.length; i++) {
        dstLvl[i] = srcLvl[i].clone();
      }
      copy.#levels.push(dstLvl);
    }
    return copy;
  }

  /** Structural equality comparison against another `SpectrogramCache`. */
  equals(other: unknown): boolean {
    if (!(other instanceof SpectrogramCache) || !validCaches.has(other)) {
      return false;
    }
    if (
      !this.#config.equals(other.#config) ||
      this.#freqBins !== other.#freqBins ||
      this.#tilesY !== other.#tilesY ||
      this.#totalStftFrames !== other.#totalStftFrames ||
      this.#totalTiles !== other.#totalTiles ||
      this.#samples.length !== other.#samples.length ||
      this.#levels.length !== other.#levels.length
    ) {
      return false;
    }
    for (let i = 0; i < this.#samples.length; i++) {
      if (!Object.is(this.#samples[i], other.#samples[i])) return false;
    }
    for (let lvl = 0; lvl < this.#levels.length; lvl++) {
      const a = this.#levels[lvl];
      const b = other.#levels[lvl];
      if (a.length !== b.length) return false;
      for (let i = 0; i < a.length; i++) {
        if (!a[i].equals(b[i])) return false;
      }
    }
    return true;
  }

  /** Append a chunk of f32 audio samples. */
  pushChunk(samples: SampleSequence): void {
    this.pushChunkWithBudget(samples, WorkBudget.defaultMax());
  }

  /** Append a chunk of f64 audio samples. */
  pushChunkF64(samples: SampleSequence): void {
    this.pushChunkF64WithBudget(samples, WorkBudget.defaultMax());
  }

  /** Append a chunk charging `budget` upfront and per inner loop. */
  pushChunkWithBudget(samples: SampleSequence, budget: WorkBudget): void {
    this.#pushChunkImpl(samples, budget, canonicalizeSampleF32);
  }

  /** Append an f64 chunk charging `budget` upfront and per inner loop. */
  pushChunkF64WithBudget(samples: SampleSequence, budget: WorkBudget): void {
    this.#pushChunkImpl(samples, budget, canonicalizeSampleF64ToF32);
  }

  #copyCanonicalizedSequence(
    seqHeader: SequenceHeader,
    budget: WorkBudget,
    canonFn: (field: string, x: unknown) => number,
  ): number[] {
    const n = seqHeader.length;
    const clean = new Array<number>(n);
    if (seqHeader.kind === "array") {
      const arr = seqHeader.rawArray!;
      for (let idx = 0; idx < n; idx++) {
        budget.charge(1);
        clean[idx] = canonFn(
          "sample",
          readDenseElement(arr, idx, "MAX_CHUNK_FRAMES"),
        );
      }
    } else {
      const view = seqHeader.typedView!;
      for (let idx = 0; idx < n; idx++) {
        budget.charge(1);
        clean[idx] = canonFn("sample", view[idx]);
      }
    }
    return clean;
  }

  #pushChunkImpl(
    samples: SampleSequence,
    budget: WorkBudget,
    canonFn: (field: string, x: unknown) => number,
  ): void {
    const resolved = resolveWorkBudget(budget);
    const seqHeader = validateSequenceHeader(
      samples,
      "MAX_CHUNK_FRAMES",
      MAX_CHUNK_FRAMES,
    );
    const nNew = seqHeader.length;
    const nextTotal = Number(
      validateChunkBoundsU64(BigInt(this.#samples.length), BigInt(nNew)).frames,
    );
    const oldStft = this.#totalStftFrames;
    const newStft = computeTotalStftFrames(
      nextTotal,
      this.#config.nFft,
      this.#config.hopLength,
    );
    const [tilesXPerLevel, totalTiles] = computeTileLayout(
      nextTotal,
      newStft,
      this.#freqBins,
      this.#config.tileFrames,
      this.#tilesY,
    );
    const totalWork = estimateStftAndTileWork(
      nNew,
      oldStft,
      newStft,
      newStft,
      this.#config.nFft,
      this.#freqBins,
      tilesXPerLevel.length,
    );
    resolved.checkAvailable(totalWork);

    const clean = this.#copyCanonicalizedSequence(seqHeader, resolved, canonFn);
    this.#applyPushClean(
      clean,
      oldStft,
      newStft,
      tilesXPerLevel,
      totalTiles,
      resolved,
    );
  }

  /** Incrementally recompute touched STFT frames and LOD tiles. */
  updateDirtyRange(startFrame: number, samples: SampleSequence): void {
    this.updateDirtyRangeWithBudget(
      startFrame,
      samples,
      WorkBudget.defaultMax(),
    );
  }

  /** Incrementally recompute touched STFT frames and LOD tiles with f64 samples. */
  updateDirtyRangeF64(startFrame: number, samples: SampleSequence): void {
    this.updateDirtyRangeF64WithBudget(
      startFrame,
      samples,
      WorkBudget.defaultMax(),
    );
  }

  /** Incrementally recompute dirty STFT frames/tiles charging `budget`. */
  updateDirtyRangeWithBudget(
    startFrame: number,
    samples: SampleSequence,
    budget: WorkBudget,
  ): void {
    this.#updateDirtyImpl(startFrame, samples, budget, canonicalizeSampleF32);
  }

  /** Incrementally recompute dirty frames/tiles with f64 & `budget`. */
  updateDirtyRangeF64WithBudget(
    startFrame: number,
    samples: SampleSequence,
    budget: WorkBudget,
  ): void {
    this.#updateDirtyImpl(
      startFrame,
      samples,
      budget,
      canonicalizeSampleF64ToF32,
    );
  }

  #updateDirtyImpl(
    startFrame: number,
    samples: SampleSequence,
    budget: WorkBudget,
    canonFn: (field: string, x: unknown) => number,
  ): void {
    const resolved = resolveWorkBudget(budget);
    const sBig = validateU64(
      "start_frame",
      BigInt(validateNonNegSafeInt("start_frame", startFrame)),
    );
    const sFrame = Number(sBig);
    const seqHeader = validateSequenceHeader(
      samples,
      "MAX_CHUNK_FRAMES",
      MAX_CHUNK_FRAMES,
    );
    const nDirty = seqHeader.length;
    const endFrame = this.#validateDirtyRange(sFrame, nDirty);
    const [firstBig, lastBig] = dirtyStftFrameBoundsU64(
      sBig,
      BigInt(endFrame),
      BigInt(this.#config.nFft),
      BigInt(this.#config.hopLength),
      BigInt(this.#totalStftFrames),
    );
    const firstStft = Number(firstBig);
    const lastStft = Number(lastBig);
    const totalWork = estimateStftAndTileWork(
      nDirty,
      firstStft,
      lastStft,
      this.#totalStftFrames,
      this.#config.nFft,
      this.#freqBins,
      this.#levels.length,
    );
    resolved.checkAvailable(totalWork);

    const clean = this.#copyCanonicalizedSequence(seqHeader, resolved, canonFn);
    this.#applyDirtyClean(
      sFrame,
      endFrame,
      firstStft,
      lastStft,
      clean,
      resolved,
    );
  }

  /** Query 2D spectrogram LOD tiles and a downsampled summary grid. */
  queryTiles(
    startFrame: number,
    endFrame: number,
    lowBin: number,
    highBin: number,
    maxWidth: number,
    maxHeight: number,
  ): SpectrogramQueryResult {
    return this.queryTilesWithBudget(
      startFrame,
      endFrame,
      lowBin,
      highBin,
      maxWidth,
      maxHeight,
      WorkBudget.defaultMax(),
    );
  }

  /** Query 2D spectrogram LOD tiles charging `budget`. */
  queryTilesWithBudget(
    startFrame: number,
    endFrame: number,
    lowBin: number,
    highBin: number,
    maxWidth: number,
    maxHeight: number,
    budget: WorkBudget,
  ): SpectrogramQueryResult {
    const resolved = resolveWorkBudget(budget);
    const mw = validateSignedSafeInt("max_width", maxWidth);
    const mh = validateSignedSafeInt("max_height", maxHeight);
    const lb = validateSignedSafeInt("low_bin", lowBin);
    const hb = validateSignedSafeInt("high_bin", highBin);

    if (mw < 0) {
      throw PeaksError.invalidParameter("max_width", "max_width must be >= 1");
    }
    if (mh < 0) {
      throw PeaksError.invalidParameter(
        "max_height",
        "max_height must be >= 1",
      );
    }
    if (mw === 0 || mh === 0) {
      throw PeaksError.zeroDivision("queryTiles (max_width or max_height == 0)");
    }
    if (mw > MAX_QUERY_BINS) {
      throw PeaksError.limitExceeded("MAX_QUERY_BINS", mw, MAX_QUERY_BINS);
    }
    if (mh > MAX_QUERY_BINS) {
      throw PeaksError.limitExceeded("MAX_QUERY_BINS", mh, MAX_QUERY_BINS);
    }
    if (lb < 0 || lb >= hb) {
      throw PeaksError.invalidParameter(
        "low_bin",
        "low_bin must satisfy 0 <= low_bin < high_bin",
      );
    }
    if (hb > this.#freqBins) {
      throw PeaksError.outOfBounds("high_bin exceeds freq_bins");
    }

    const [sBig, eBig] = validateFrameRangeU64(
      BigInt(validateNonNegSafeInt("start_frame", startFrame)),
      BigInt(validateNonNegSafeInt("end_frame", endFrame)),
      BigInt(this.#samples.length),
    );
    const s = Number(sBig);
    const e = Number(eBig);
    resolved.checkAvailable(1);

    if (this.#totalStftFrames === 0 || this.#levels.length === 0) {
      resolved.charge(1);
      return new SpectrogramQueryResult(s, e, lb, hb, 0, 1, 0, 0, [], []);
    }

    const [stftStartBig, stftEndBig] = dirtyStftFrameBoundsU64(
      sBig,
      eBig,
      BigInt(this.#config.nFft),
      BigInt(this.#config.hopLength),
      BigInt(this.#totalStftFrames),
    );
    const stftStart = Number(stftStartBig);
    const stftEnd = Number(stftEndBig);
    if (stftStart >= stftEnd) {
      resolved.charge(1);
      return new SpectrogramQueryResult(s, e, lb, hb, 0, 1, 0, 0, [], []);
    }

    const stftSpan = stftEnd - stftStart;
    const targetStride = Math.max(1, Math.floor(stftSpan / mw));
    const mip = selectMipLevelU64(
      BigInt(targetStride),
      BigInt(this.#levels.length),
    );
    const level = Number(mip.level);
    const stride = Number(mip.stride);

    const gridFramesL = ceilDiv(this.#totalStftFrames, stride);
    const colStart = Math.min(Math.floor(stftStart / stride), gridFramesL - 1);
    const colEnd = Math.min(
      Math.floor((stftEnd - 1) / stride) + 1,
      gridFramesL,
    );
    const colSpan = colEnd - colStart;
    const binSpan = hb - lb;

    const outW = Math.min(colSpan, mw);
    const outH = Math.min(binSpan, mh);

    const txLo = Math.floor(colStart / this.#config.tileFrames);
    const txHi = ceilDiv(colEnd, this.#config.tileFrames);
    const tyLo = Math.floor(lb / this.#config.tileBins);
    const tyHi = ceilDiv(hb, this.#config.tileBins);

    validateTileBudgetU64(BigInt(txHi - txLo), BigInt(tyHi - tyLo), 0n);

    const levelSlice = this.#levels[level];
    let clonedTileCells = 0;
    for (let tx = txLo; tx < txHi; tx++) {
      for (let ty = tyLo; ty < tyHi; ty++) {
        clonedTileCells += levelSlice[tx * this.#tilesY + ty].cells.length;
      }
    }

    const summaryCount = outW * outH;
    checkedAllocCount(
      BigInt(clonedTileCells) + BigInt(summaryCount),
      SPECTROGRAM_CELL_BYTES,
      "spectrogram query output",
    );
    const reductionCells = colSpan * binSpan;
    const minWork = clonedTileCells + summaryCount + reductionCells;
    resolved.checkAvailable(minWork);

    const tiles: SpectrogramTile[] = [];
    for (let tx = txLo; tx < txHi; tx++) {
      for (let ty = tyLo; ty < tyHi; ty++) {
        const tb = levelSlice[tx * this.#tilesY + ty];
        resolved.charge(tb.cells.length);
        tiles.push(tb.toPublic());
      }
    }

    const summary: SpectrogramCell[] = [];
    for (let ox = 0; ox < outW; ox++) {
      const c0 = colStart + Math.floor((ox * colSpan) / outW);
      const c1 = Math.max(
        c0 + 1,
        colStart + Math.floor(((ox + 1) * colSpan) / outW),
      );
      for (let oy = 0; oy < outH; oy++) {
        resolved.charge(1);
        const b0 = lb + Math.floor((oy * binSpan) / outH);
        const b1 = Math.max(
          b0 + 1,
          lb + Math.floor(((oy + 1) * binSpan) / outH),
        );
        summary.push(
          reduceLevelRegion(
            levelSlice,
            level,
            this.#totalStftFrames,
            this.#tilesY,
            this.#config.tileFrames,
            this.#config.tileBins,
            c0,
            c1,
            b0,
            b1,
            this.#config.dbFloor,
            resolved,
          ),
        );
      }
    }

    return new SpectrogramQueryResult(
      s,
      e,
      lb,
      hb,
      level,
      stride,
      outW,
      outH,
      tiles,
      summary,
    );
  }

  #validateDirtyRange(startFrame: number, length: number): number {
    if (length === 0) {
      throw PeaksError.invalidParameter(
        "samples",
        "dirty range length must be >= 1",
      );
    }
    if (length > MAX_CHUNK_FRAMES) {
      throw PeaksError.limitExceeded(
        "MAX_CHUNK_FRAMES",
        length,
        MAX_CHUNK_FRAMES,
      );
    }
    const endBig = BigInt(startFrame) + BigInt(length);
    validateFrameRangeU64(
      BigInt(startFrame),
      endBig,
      BigInt(this.#samples.length),
    );
    return Number(endBig);
  }

  #applyPushClean(
    clean: readonly number[],
    oldStft: number,
    newStft: number,
    tilesXPerLevel: readonly number[],
    totalTiles: number,
    budget: WorkBudget,
  ): void {
    if (newStft - oldStft === 0) {
      for (let i = 0; i < clean.length; i++) {
        this.#samples.push(clean[i]);
      }
      this.#totalStftFrames = newStft;
      this.#totalTiles = totalTiles;
      return;
    }

    const existingSamples = this.#samples;
    const existingLen = existingSamples.length;
    const readVirtual = (idx: number): number =>
      idx < existingLen ? existingSamples[idx] : clean[idx - existingLen];

    const newL0Cells = computeStftCellsForRange(
      this.#config,
      oldStft,
      newStft,
      readVirtual,
      budget,
    );
    const staged = stageDirtyTilePatches(
      this.#levels,
      tilesXPerLevel,
      this.#tilesY,
      this.#config.tileFrames,
      this.#config.tileBins,
      newStft,
      this.#freqBins,
      this.#config.dbFloor,
      oldStft,
      newStft,
      newL0Cells,
      budget,
    );

    for (let i = 0; i < clean.length; i++) {
      this.#samples.push(clean[i]);
    }
    this.#totalStftFrames = newStft;
    commitStagedTilePatches(
      this.#levels,
      staged,
      this.#tilesY,
      this.#config.tileFrames,
      this.#config.tileBins,
      this.#freqBins,
      this.#config.dbFloor,
    );
    this.#totalTiles = totalTiles;
  }

  #applyDirtyClean(
    startFrame: number,
    endFrame: number,
    firstStft: number,
    lastStft: number,
    clean: readonly number[],
    budget: WorkBudget,
  ): void {
    const dirtyStftCount = Math.max(0, lastStft - firstStft);
    if (dirtyStftCount === 0 || this.#levels.length === 0) {
      for (let i = 0; i < clean.length; i++) {
        this.#samples[startFrame + i] = clean[i];
      }
      return;
    }

    const existingSamples = this.#samples;
    const readVirtual = (idx: number): number =>
      idx >= startFrame && idx < endFrame
        ? clean[idx - startFrame]
        : existingSamples[idx];

    const dirtyL0Cells = computeStftCellsForRange(
      this.#config,
      firstStft,
      lastStft,
      readVirtual,
      budget,
    );
    const existingTxPerLevel: number[] = new Array(this.#levels.length);
    for (let i = 0; i < this.#levels.length; i++) {
      existingTxPerLevel[i] = Math.floor(
        this.#levels[i].length / Math.max(1, this.#tilesY),
      );
    }
    const staged = stageDirtyTilePatches(
      this.#levels,
      existingTxPerLevel,
      this.#tilesY,
      this.#config.tileFrames,
      this.#config.tileBins,
      this.#totalStftFrames,
      this.#freqBins,
      this.#config.dbFloor,
      firstStft,
      lastStft,
      dirtyL0Cells,
      budget,
    );

    for (let i = 0; i < clean.length; i++) {
      this.#samples[startFrame + i] = clean[i];
    }
    commitStagedTilePatches(
      this.#levels,
      staged,
      this.#tilesY,
      this.#config.tileFrames,
      this.#config.tileBins,
      this.#freqBins,
      this.#config.dbFloor,
    );
  }
}

/** Validate `cache` is a genuine `SpectrogramCache` via `instanceof` + `WeakSet`. */
export function assertSpectrogramCache(value: unknown): SpectrogramCache {
  if (!(value instanceof SpectrogramCache) || !validCaches.has(value)) {
    throw PeaksError.invalidParameter(
      "cache",
      `expected SpectrogramCache, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}
