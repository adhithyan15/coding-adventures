/**
 * Audio Region Finders & Truncate Silence (`AUD04 §2`).
 *
 * Implements deterministic, zero-recursion, `WorkBudget`-checked audio analysis
 * and silence-truncation utilities:
 *
 * - `findSilence` / `findSound`: Multi-channel and mono level-threshold region
 *   finders (`thresholdDb`, `minDurationMs`). `findSound` bridges sub-threshold
 *   zero crossings strictly shorter than `min(10 ms, minFrames)`.
 * - `findClipping`: Contiguous same-sign peak clipping detector
 *   (`threshold in [0.1, 1.0]`, `minRun >= 1`).
 * - `phaseCorrelation`: Stereo `L`/`R` centered Pearson correlation bounded to
 *   `[-1.0, +1.0]` with `SUBNORMAL_THRESHOLD` zero-energy guard.
 * - `findOnsets`: Self-contained STFT spectral-flux + Haar detail novelty
 *   onset detector.
 * - `truncateSilence`: Truncates or compresses silent regions while enforcing
 *   `outputFrames <= MAX_OUTPUT_FRAMES` with optional raised-cosine tapers.
 */

import {
  MAX_CHANNELS,
  MAX_CLIP_THRESHOLD,
  MAX_CROSSFADE_MS,
  MAX_DB_THRESHOLD,
  MAX_FFT_SIZE,
  MAX_FINDER_REGIONS,
  MAX_INPUT_FRAMES,
  MAX_MIN_DURATION_MS,
  MAX_OUTPUT_FRAMES,
  MAX_SAMPLE_AMPLITUDE,
  MIN_CHANNELS,
  MIN_CLIP_THRESHOLD,
  MIN_DB_THRESHOLD,
  MIN_FFT_SIZE,
  SUBNORMAL_THRESHOLD,
  SpectralEditorError,
  WorkBudget,
  assertPlainRecord,
  assertWorkBudget,
  dbToLinear,
  finishOutputSample,
  flushDenormalUnchecked,
  neumaierAdd,
  readOwnProp,
  validateAudioBlockWithBudget,
  validateFiniteRange,
  validateMonoSamplesWithBudget,
  validatePositiveNonzero,
  validateSampleRate,
  validateSignedSafeInt,
} from "./error.js";
import { rfftScalar } from "./fft.js";

const validAudioRegions = new WeakSet<AudioRegion>();
const validClipRegions = new WeakSet<ClipRegion>();
const validOnsetConfigs = new WeakSet<OnsetConfig>();
const validTruncateConfigs = new WeakSet<TruncateSilenceConfig>();

export interface AudioRegionInit {
  readonly startFrame: number;
  readonly endFrame: number;
  readonly peakAmplitude: number;
  readonly rmsDb: number;
}

/** Detected time region in sample frames (`[startFrame, endFrame)`). */
export class AudioRegion {
  readonly startFrame: number;
  readonly endFrame: number;
  readonly peakAmplitude: number;
  readonly rmsDb: number;

  constructor(
    startFrameOrInit: number | AudioRegionInit,
    endFrame?: number,
    peakAmplitude?: number,
    rmsDb?: number,
  ) {
    let sfRaw: unknown;
    let efRaw: unknown;
    let peakRaw: unknown;
    let rmsRaw: unknown;

    if (typeof startFrameOrInit === "object" && startFrameOrInit !== null) {
      const rec = assertPlainRecord(
        startFrameOrInit,
        "region",
        "must be an AudioRegion",
        (v) => validAudioRegions.has(v as AudioRegion),
      );
      sfRaw = readOwnProp(rec, "startFrame");
      efRaw = readOwnProp(rec, "endFrame");
      peakRaw = readOwnProp(rec, "peakAmplitude");
      rmsRaw = readOwnProp(rec, "rmsDb");
    } else {
      sfRaw = startFrameOrInit;
      efRaw = endFrame;
      peakRaw = peakAmplitude;
      rmsRaw = rmsDb;
    }

    const sf = validateSignedSafeInt("start_frame", sfRaw);
    const ef = validateSignedSafeInt("end_frame", efRaw);
    if (sf < 0 || sf > ef) {
      throw SpectralEditorError.invalidParameter(
        "end_frame",
        `start_frame (${sf}) must be >= 0 and <= end_frame (${ef})`,
      );
    }
    const peak = validateFiniteRange(
      "peak_amplitude",
      peakRaw,
      0.0,
      MAX_SAMPLE_AMPLITUDE,
    );
    const rms = validateFiniteRange("rms_db", rmsRaw, -200.0, 200.0);

    this.startFrame = sf;
    this.endFrame = ef;
    this.peakAmplitude = peak;
    this.rmsDb = rms;
    Object.freeze(this);
    validAudioRegions.add(this);
  }

  /** Length of the region in sample frames. */
  lenFrames(): number {
    return Math.max(0, this.endFrame - this.startFrame);
  }

  /** Duration of the region in milliseconds at `sampleRateHz`. */
  durationMs(sampleRateHz: number): number {
    if (typeof sampleRateHz !== "number") {
      throw SpectralEditorError.invalidParameter(
        "sample_rate_hz",
        `must be a number, got ${typeof sampleRateHz}`,
      );
    }
    if (!Number.isFinite(sampleRateHz) || sampleRateHz <= 0.0) {
      return 0.0;
    }
    return (this.lenFrames() * 1_000.0) / sampleRateHz;
  }
}

export interface ClipRegionInit {
  readonly channel: number;
  readonly startFrame: number;
  readonly endFrame: number;
  readonly polarity: number;
  readonly peakAmplitude: number;
}

/** Detected contiguous same-sign clipped sample region (`AUD04 §2`). */
export class ClipRegion {
  readonly channel: number;
  readonly startFrame: number;
  readonly endFrame: number;
  readonly polarity: number;
  readonly peakAmplitude: number;

  constructor(
    channelOrInit: number | ClipRegionInit,
    startFrame?: number,
    endFrame?: number,
    polarity?: number,
    peakAmplitude?: number,
  ) {
    let chRaw: unknown;
    let sfRaw: unknown;
    let efRaw: unknown;
    let polRaw: unknown;
    let peakRaw: unknown;

    if (typeof channelOrInit === "object" && channelOrInit !== null) {
      const rec = assertPlainRecord(
        channelOrInit,
        "clip_region",
        "must be a ClipRegion",
        (v) => validClipRegions.has(v as ClipRegion),
      );
      chRaw = readOwnProp(rec, "channel");
      sfRaw = readOwnProp(rec, "startFrame");
      efRaw = readOwnProp(rec, "endFrame");
      polRaw = readOwnProp(rec, "polarity");
      peakRaw = readOwnProp(rec, "peakAmplitude");
    } else {
      chRaw = channelOrInit;
      sfRaw = startFrame;
      efRaw = endFrame;
      polRaw = polarity;
      peakRaw = peakAmplitude;
    }

    const ch = validateSignedSafeInt("channel", chRaw);
    if (ch < 0 || ch >= MAX_CHANNELS) {
      throw SpectralEditorError.invalidParameter(
        "channel",
        `channel ${ch} out of [0, ${MAX_CHANNELS - 1}]`,
      );
    }
    const sf = validateSignedSafeInt("start_frame", sfRaw);
    const ef = validateSignedSafeInt("end_frame", efRaw);
    if (sf < 0 || sf >= ef) {
      throw SpectralEditorError.invalidParameter(
        "end_frame",
        `start_frame (${sf}) must be >= 0 and < end_frame (${ef})`,
      );
    }
    const pol = validateSignedSafeInt("polarity", polRaw);
    if (pol !== -1 && pol !== 1) {
      throw SpectralEditorError.invalidParameter(
        "polarity",
        `polarity must be -1 or 1, got ${pol}`,
      );
    }
    const peak = validateFiniteRange(
      "peak_amplitude",
      peakRaw,
      0.0,
      MAX_SAMPLE_AMPLITUDE,
    );

    this.channel = ch;
    this.startFrame = sf;
    this.endFrame = ef;
    this.polarity = pol;
    this.peakAmplitude = peak;
    Object.freeze(this);
    validClipRegions.add(this);
  }
}

export interface OnsetConfigInit {
  readonly fftSize?: number;
  readonly hopSize?: number;
  readonly thresholdFactor?: number;
  readonly minDistanceMs?: number;
}

/** Validated immutable configuration for `findOnsets`. */
export class OnsetConfig {
  readonly fftSize: number;
  readonly hopSize: number;
  readonly thresholdFactor: number;
  readonly minDistanceMs: number;

  constructor(init: OnsetConfigInit = {}) {
    const rec = assertPlainRecord(
      init,
      "config",
      "must be an OnsetConfig",
      (v) => validOnsetConfigs.has(v as OnsetConfig),
    );
    const rawFft = readOwnProp(rec, "fftSize");
    const rawHop = readOwnProp(rec, "hopSize");
    const rawTf = readOwnProp(rec, "thresholdFactor");
    const rawMd = readOwnProp(rec, "minDistanceMs");

    const nf = validateSignedSafeInt(
      "fft_size",
      rawFft === undefined ? 1_024 : rawFft,
    );
    if (nf < 0) {
      throw SpectralEditorError.invalidParameter("fft_size", "must be >= 64");
    }
    if (nf === 0) {
      throw SpectralEditorError.zeroDimension("fft_size");
    }
    if (nf < MIN_FFT_SIZE) {
      throw SpectralEditorError.invalidParameter(
        "fft_size",
        `${nf} < MIN_FFT_SIZE (${MIN_FFT_SIZE})`,
      );
    }
    if (nf > MAX_FFT_SIZE) {
      throw SpectralEditorError.limitExceeded("MAX_FFT_SIZE", nf, MAX_FFT_SIZE);
    }
    if ((nf & (nf - 1)) !== 0) {
      throw SpectralEditorError.invalidParameter(
        "fft_size",
        `fft_size ${nf} must be a power of two`,
      );
    }

    const hop = validateSignedSafeInt(
      "hop_size",
      rawHop === undefined ? 512 : rawHop,
    );
    if (hop < 0) {
      throw SpectralEditorError.invalidParameter("hop_size", "must be > 0");
    }
    if (hop === 0) {
      throw SpectralEditorError.zeroDimension("hop_size");
    }
    const minHop = Math.max(1, nf >> 3);
    if (hop < minHop || hop > nf) {
      throw SpectralEditorError.invalidParameter(
        "hop_size",
        `hop_size ${hop} must be in [${minHop}, ${nf}] for fft_size ${nf}`,
      );
    }

    const thresholdFactor = validatePositiveNonzero(
      "threshold_factor",
      rawTf === undefined ? 1.5 : rawTf,
      1.0e-6,
      10.0,
    );
    const minDistanceMs = validatePositiveNonzero(
      "min_distance_ms",
      rawMd === undefined ? 80.0 : rawMd,
      1.0e-3,
      10_000.0,
    );

    this.fftSize = nf;
    this.hopSize = hop;
    this.thresholdFactor = thresholdFactor;
    this.minDistanceMs = minDistanceMs;
    Object.freeze(this);
    validOnsetConfigs.add(this);
  }
}

export interface TruncateSilenceConfigInit {
  readonly sampleRateHz?: number;
  readonly thresholdDb?: number;
  readonly minSilenceMs?: number;
  readonly maxRetainedSilenceMs?: number;
  readonly compressionRatio?: number | null;
  readonly crossfadeMs?: number;
}

/** Validated immutable configuration for `truncateSilence`. */
export class TruncateSilenceConfig {
  readonly sampleRateHz: number;
  readonly thresholdDb: number;
  readonly minSilenceMs: number;
  readonly maxRetainedSilenceMs: number;
  readonly compressionRatio: number | null;
  readonly crossfadeMs: number;

  constructor(init: TruncateSilenceConfigInit = {}) {
    const rec = assertPlainRecord(
      init,
      "config",
      "must be a TruncateSilenceConfig",
      (v) => validTruncateConfigs.has(v as TruncateSilenceConfig),
    );
    const rawSr = readOwnProp(rec, "sampleRateHz");
    const rawThresh = readOwnProp(rec, "thresholdDb");
    const rawMinSil = readOwnProp(rec, "minSilenceMs");
    const rawRet = readOwnProp(rec, "maxRetainedSilenceMs");
    const rawRatio = readOwnProp(rec, "compressionRatio");
    const rawXf = readOwnProp(rec, "crossfadeMs");

    this.sampleRateHz = validateSampleRate(rawSr === undefined ? 48_000.0 : rawSr);
    this.thresholdDb = validateFiniteRange(
      "threshold_db",
      rawThresh === undefined ? -40.0 : rawThresh,
      MIN_DB_THRESHOLD,
      MAX_DB_THRESHOLD,
    );
    this.minSilenceMs = validatePositiveNonzero(
      "min_silence_ms",
      rawMinSil === undefined ? 200.0 : rawMinSil,
      1.0e-3,
      MAX_MIN_DURATION_MS,
    );
    this.maxRetainedSilenceMs = validateFiniteRange(
      "max_retained_silence_ms",
      rawRet === undefined ? 50.0 : rawRet,
      0.0,
      MAX_MIN_DURATION_MS,
    );
    this.compressionRatio =
      rawRatio === undefined || rawRatio === null
        ? null
        : validatePositiveNonzero("compression_ratio", rawRatio, 1.0, 100.0);
    this.crossfadeMs = validateFiniteRange(
      "crossfade_ms",
      rawXf === undefined ? 5.0 : rawXf,
      0.0,
      MAX_CROSSFADE_MS,
    );
    Object.freeze(this);
    validTruncateConfigs.add(this);
  }
}

function durationMsToMinFrames(ms: number, sampleRateHz: number): number {
  if (ms <= 0.0) return 1;
  return Math.max(1, Math.trunc(Math.ceil(ms * 0.001 * sampleRateHz)));
}

function summarizeRegion(
  channels: readonly Float64Array[],
  startFrame: number,
  endFrame: number,
): AudioRegion {
  const nCh = channels.length;
  const length = endFrame - startFrame;
  let sqSum = 0.0;
  let comp = 0.0;
  let peak = 0.0;
  for (const ch of channels) {
    for (let i = startFrame; i < endFrame; i++) {
      const x = ch[i];
      const ax = Math.abs(x);
      if (ax > peak) peak = ax;
      [sqSum, comp] = neumaierAdd(sqSum, comp, x * x);
    }
  }
  const meanSq = Math.max(0.0, sqSum + comp) / Math.max(1.0, nCh * length);
  const rms = Math.sqrt(meanSq);
  const rmsDb =
    rms <= 1.0e-6
      ? -120.0
      : Math.max(-120.0, Math.min(120.0, 20.0 * Math.log10(rms)));
  return new AudioRegion(
    startFrame,
    endFrame,
    flushDenormalUnchecked(peak),
    flushDenormalUnchecked(rmsDb),
  );
}

function frameLevelAcrossChannels(
  channels: readonly Float64Array[],
  idx: number,
): number {
  let sqSum = 0.0;
  for (const ch of channels) {
    const v = ch[idx];
    sqSum += v * v;
  }
  return Math.sqrt(sqSum / channels.length);
}

function appendRegionChecked(regions: AudioRegion[], region: AudioRegion): void {
  if (regions.length >= MAX_FINDER_REGIONS) {
    throw SpectralEditorError.limitExceeded(
      "MAX_FINDER_REGIONS",
      regions.length + 1,
      MAX_FINDER_REGIONS,
    );
  }
  regions.push(region);
}

function findSilenceValidated(
  cleanBlock: readonly Float64Array[],
  frames: number,
  sr: number,
  threshDb: number,
  minMs: number,
  budget: WorkBudget,
): AudioRegion[] {
  const threshLin = dbToLinear(threshDb);
  const minFrames = durationMsToMinFrames(minMs, sr);
  const regions: AudioRegion[] = [];
  let runStart: number | null = null;

  budget.charge(frames);
  for (let i = 0; i < frames; i++) {
    const level = frameLevelAcrossChannels(cleanBlock, i);
    if (level <= threshLin) {
      if (runStart === null) {
        runStart = i;
      }
    } else if (runStart !== null) {
      if (i - runStart >= minFrames) {
        appendRegionChecked(regions, summarizeRegion(cleanBlock, runStart, i));
      }
      runStart = null;
    }
  }
  if (runStart !== null && frames - runStart >= minFrames) {
    appendRegionChecked(regions, summarizeRegion(cleanBlock, runStart, frames));
  }
  return regions;
}

/** Detect contiguous silent regions (`level <= thresholdDb`). */
export function findSilence(
  channels: readonly (Float64Array | readonly number[])[],
  sampleRateHz: number,
  thresholdDb: number,
  minDurationMs: number,
): AudioRegion[] {
  return findSilenceWithBudget(
    channels,
    sampleRateHz,
    thresholdDb,
    minDurationMs,
    new WorkBudget(),
  );
}

/** Mono convenience wrapper for `findSilence`. */
export function findSilenceMono(
  samples: Float64Array | readonly number[],
  sampleRateHz: number,
  thresholdDb: number,
  minDurationMs: number,
): AudioRegion[] {
  return findSilence([samples], sampleRateHz, thresholdDb, minDurationMs);
}

/** `findSilence` with an explicit `WorkBudget`. */
export function findSilenceWithBudget(
  channels: readonly (Float64Array | readonly number[])[],
  sampleRateHz: number,
  thresholdDb: number,
  minDurationMs: number,
  budget: WorkBudget,
): AudioRegion[] {
  assertWorkBudget(budget);
  const sr = validateSampleRate(sampleRateHz);
  const threshDb = validateFiniteRange(
    "threshold_db",
    thresholdDb,
    MIN_DB_THRESHOLD,
    MAX_DB_THRESHOLD,
  );
  const minMs = validateFiniteRange(
    "min_duration_ms",
    minDurationMs,
    0.0,
    MAX_MIN_DURATION_MS,
  );
  const { channels: cleanBlock, frames } = validateAudioBlockWithBudget(
    channels,
    MIN_CHANNELS,
    MAX_CHANNELS,
    budget,
  );
  return findSilenceValidated(cleanBlock, frames, sr, threshDb, minMs, budget);
}

/** Detect contiguous active sound regions (`level > thresholdDb`). */
export function findSound(
  channels: readonly (Float64Array | readonly number[])[],
  sampleRateHz: number,
  thresholdDb: number,
  minDurationMs: number,
): AudioRegion[] {
  return findSoundWithBudget(
    channels,
    sampleRateHz,
    thresholdDb,
    minDurationMs,
    new WorkBudget(),
  );
}

/** Mono convenience wrapper for `findSound`. */
export function findSoundMono(
  samples: Float64Array | readonly number[],
  sampleRateHz: number,
  thresholdDb: number,
  minDurationMs: number,
): AudioRegion[] {
  return findSound([samples], sampleRateHz, thresholdDb, minDurationMs);
}

/** `findSound` with an explicit `WorkBudget`. */
export function findSoundWithBudget(
  channels: readonly (Float64Array | readonly number[])[],
  sampleRateHz: number,
  thresholdDb: number,
  minDurationMs: number,
  budget: WorkBudget,
): AudioRegion[] {
  assertWorkBudget(budget);
  const sr = validateSampleRate(sampleRateHz);
  const threshDb = validateFiniteRange(
    "threshold_db",
    thresholdDb,
    MIN_DB_THRESHOLD,
    MAX_DB_THRESHOLD,
  );
  const minMs = validateFiniteRange(
    "min_duration_ms",
    minDurationMs,
    0.0,
    MAX_MIN_DURATION_MS,
  );
  const { channels: cleanBlock, frames } = validateAudioBlockWithBudget(
    channels,
    MIN_CHANNELS,
    MAX_CHANNELS,
    budget,
  );

  const threshLin = dbToLinear(threshDb);
  const minFrames = durationMsToMinFrames(minMs, sr);
  const bridgeCap = Math.max(
    1,
    Math.min(Math.max(1, minFrames), Math.trunc(Math.round(0.01 * sr))),
  );

  const rawRuns: Array<[number, number]> = [];
  let runStart: number | null = null;

  budget.charge(frames);
  for (let i = 0; i < frames; i++) {
    const level = frameLevelAcrossChannels(cleanBlock, i);
    if (level > threshLin) {
      if (runStart === null) {
        runStart = i;
      }
    } else if (runStart !== null) {
      if (rawRuns.length > 0 && runStart - rawRuns[rawRuns.length - 1][1] < bridgeCap) {
        rawRuns[rawRuns.length - 1][1] = i;
      } else {
        rawRuns.push([runStart, i]);
      }
      runStart = null;
    }
  }
  if (runStart !== null) {
    if (rawRuns.length > 0 && runStart - rawRuns[rawRuns.length - 1][1] < bridgeCap) {
      rawRuns[rawRuns.length - 1][1] = frames;
    } else {
      rawRuns.push([runStart, frames]);
    }
  }

  const regions: AudioRegion[] = [];
  budget.charge(rawRuns.length);
  for (const [s, e] of rawRuns) {
    if (e - s >= minFrames) {
      appendRegionChecked(regions, summarizeRegion(cleanBlock, s, e));
    }
  }
  return regions;
}

/** Detect contiguous same-sign clipped runs (`|x| >= threshold`). */
export function findClipping(
  channels: readonly (Float64Array | readonly number[])[],
  threshold: number,
  minRun: number,
): ClipRegion[] {
  return findClippingWithBudget(channels, threshold, minRun, new WorkBudget());
}

/** Mono convenience wrapper for `findClipping`. */
export function findClippingMono(
  samples: Float64Array | readonly number[],
  threshold: number,
  minRun: number,
): ClipRegion[] {
  return findClipping([samples], threshold, minRun);
}

/** `findClipping` with an explicit `WorkBudget`. */
export function findClippingWithBudget(
  channels: readonly (Float64Array | readonly number[])[],
  threshold: number,
  minRun: number,
  budget: WorkBudget,
): ClipRegion[] {
  assertWorkBudget(budget);
  const thresh = validateFiniteRange(
    "threshold",
    threshold,
    MIN_CLIP_THRESHOLD,
    MAX_CLIP_THRESHOLD,
  );
  const mr = validateSignedSafeInt("min_run", minRun);
  if (mr < 0) {
    throw SpectralEditorError.invalidParameter("min_run", "must be >= 1");
  }
  if (mr === 0) {
    throw SpectralEditorError.zeroDimension("min_run");
  }
  if (mr > MAX_INPUT_FRAMES) {
    throw SpectralEditorError.limitExceeded(
      "MAX_INPUT_FRAMES",
      mr,
      MAX_INPUT_FRAMES,
    );
  }
  const { channels: cleanBlock, frames } = validateAudioBlockWithBudget(
    channels,
    MIN_CHANNELS,
    MAX_CHANNELS,
    budget,
  );

  const regions: ClipRegion[] = [];
  for (let chIdx = 0; chIdx < cleanBlock.length; chIdx++) {
    const ch = cleanBlock[chIdx];
    budget.charge(frames);
    let i = 0;
    while (i < frames) {
      const x = ch[i];
      const ax = Math.abs(x);
      if (ax >= thresh) {
        const pol = x >= 0.0 ? 1 : -1;
        const start = i;
        let peak = ax;
        i += 1;
        while (i < frames) {
          const y = ch[i];
          const yPol = y >= 0.0 ? 1 : -1;
          const ay = Math.abs(y);
          if (ay >= thresh && yPol === pol) {
            if (ay > peak) peak = ay;
            i += 1;
          } else {
            break;
          }
        }
        if (i - start >= mr) {
          if (regions.length >= MAX_FINDER_REGIONS) {
            throw SpectralEditorError.limitExceeded(
              "MAX_FINDER_REGIONS",
              regions.length + 1,
              MAX_FINDER_REGIONS,
            );
          }
          regions.push(
            new ClipRegion(
              chIdx,
              start,
              i,
              pol,
              flushDenormalUnchecked(peak),
            ),
          );
        }
      } else {
        i += 1;
      }
    }
  }
  return regions;
}

/** Compute centered stereo `L`/`R` Pearson correlation in `[-1.0, +1.0]`. */
export function phaseCorrelation(
  left: Float64Array | readonly number[],
  right: Float64Array | readonly number[],
): number {
  return phaseCorrelationWithBudget(left, right, new WorkBudget());
}

/** `phaseCorrelation` with an explicit `WorkBudget`. */
export function phaseCorrelationWithBudget(
  left: Float64Array | readonly number[],
  right: Float64Array | readonly number[],
  budget: WorkBudget,
): number {
  assertWorkBudget(budget);
  const { channels: cleanBlock, frames } = validateAudioBlockWithBudget(
    [left, right],
    2,
    2,
    budget,
  );
  const lCh = cleanBlock[0];
  const rCh = cleanBlock[1];

  budget.charge(frames * 2);
  let sumL = 0.0;
  let compL = 0.0;
  let sumR = 0.0;
  let compR = 0.0;
  for (let i = 0; i < frames; i++) {
    [sumL, compL] = neumaierAdd(sumL, compL, lCh[i]);
    [sumR, compR] = neumaierAdd(sumR, compR, rCh[i]);
  }
  const meanL = (sumL + compL) / frames;
  const meanR = (sumR + compR) / frames;

  let cov = 0.0;
  let compCov = 0.0;
  let varL = 0.0;
  let compVl = 0.0;
  let varR = 0.0;
  let compVr = 0.0;
  for (let i = 0; i < frames; i++) {
    const dl = lCh[i] - meanL;
    const dr = rCh[i] - meanR;
    [cov, compCov] = neumaierAdd(cov, compCov, dl * dr);
    [varL, compVl] = neumaierAdd(varL, compVl, dl * dl);
    [varR, compVr] = neumaierAdd(varR, compVr, dr * dr);
  }

  const ssL = Math.max(0.0, varL + compVl);
  const ssR = Math.max(0.0, varR + compVr);
  if (ssL <= SUBNORMAL_THRESHOLD || ssR <= SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  const denom = Math.sqrt(ssL * ssR);
  if (!Number.isFinite(denom) || denom <= SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  const corr = Math.max(-1.0, Math.min(1.0, (cov + compCov) / denom));
  if (!Number.isFinite(corr)) {
    throw SpectralEditorError.nonFiniteOutput();
  }
  return flushDenormalUnchecked(corr);
}

function rmsEnergy(samples: Float64Array, len: number): number {
  if (len <= 0) return 0.0;
  let total = 0.0;
  let comp = 0.0;
  for (let i = 0; i < len; i++) {
    const x = samples[i];
    [total, comp] = neumaierAdd(total, comp, x * x);
  }
  return Math.sqrt(Math.max(0.0, total + comp) / len);
}

function detectOnsetsInternal(
  samples: Float64Array,
  sr: number,
  hopLength: number,
  nFft: number,
  thresholdFactor: number,
  minDistSec: number,
  includeHaar: boolean,
  budget: WorkBudget,
): number[] {
  const n = samples.length;
  budget.charge(n);
  if (rmsEnergy(samples, n) < 1.0e-4) {
    return [];
  }
  if (n < nFft) {
    return [0];
  }
  const numFrames = 1 + Math.floor((n - nFft) / hopLength);
  if (numFrames <= 1) {
    return [0];
  }

  const bins = (nFft >> 1) + 1;
  const mDen = nFft - 1;
  const hannWin = new Float64Array(nFft);
  for (let i = 0; i < nFft; i++) {
    hannWin[i] = 0.5 * (1.0 - Math.cos((2.0 * Math.PI * i) / mDen));
  }
  const frameBuf = new Float64Array(nFft);
  const mags: Float64Array[] = [];

  for (let m = 0; m < numFrames; m++) {
    budget.charge(nFft + bins);
    const sLo = m * hopLength;
    for (let j = 0; j < nFft; j++) {
      frameBuf[j] = samples[sLo + j] * hannWin[j];
    }
    const spec = rfftScalar(frameBuf, budget);
    const row = new Float64Array(bins);
    for (let k = 0; k < bins; k++) {
      row[k] = Math.hypot(spec[2 * k], spec[2 * k + 1]);
    }
    mags.push(row);
  }

  const sf = new Float64Array(numFrames);
  let maxSf = 0.0;
  for (let m = 1; m < numFrames; m++) {
    const prev = mags[m - 1];
    const curr = mags[m];
    let flux = 0.0;
    for (let k = 0; k < bins; k++) {
      const diff = curr[k] - prev[k];
      if (diff > 0.0) flux += diff;
    }
    sf[m] = flux;
    if (flux > maxSf) maxSf = flux;
  }
  if (maxSf > 0.0) {
    for (let m = 0; m < numFrames; m++) {
      sf[m] /= maxSf;
    }
  }

  let novelty = sf;
  const detected: number[] = [];

  if (includeHaar && n >= 2) {
    const nPairs = n >> 1;
    budget.charge(nPairs + numFrames);
    const invSqrt2 = 1.0 / Math.sqrt(2.0);
    const cd = new Float64Array(nPairs);
    for (let i = 0; i < nPairs; i++) {
      cd[i] = (samples[2 * i] - samples[2 * i + 1]) * invSqrt2;
    }
    const dHop = Math.max(1, hopLength >> 1);
    const rawWe = new Float64Array(numFrames);
    for (let m = 0; m < numFrames; m++) {
      const cStart = m * dHop;
      const cEnd = Math.min(nPairs, cStart + dHop);
      if (cStart < nPairs) {
        let eSum = 0.0;
        for (let idx = cStart; idx < cEnd; idx++) {
          const v = cd[idx];
          eSum += v * v;
        }
        rawWe[m] = eSum;
      }
    }
    const weDiff = new Float64Array(numFrames);
    let maxWe = 0.0;
    for (let m = 1; m < numFrames; m++) {
      const diff = rawWe[m] - rawWe[m - 1];
      if (diff > 0.0) {
        weDiff[m] = diff;
        if (diff > maxWe) maxWe = diff;
      }
    }
    if (maxWe > 0.0) {
      for (let m = 0; m < numFrames; m++) {
        weDiff[m] /= maxWe;
      }
    }
    novelty = new Float64Array(numFrames);
    for (let m = 0; m < numFrames; m++) {
      novelty[m] = 0.5 * sf[m] + 0.5 * weDiff[m];
    }
    if (rmsEnergy(samples, Math.min(n, nFft)) > 0.02) {
      detected.push(0);
    }
  }

  const minDistFrames = Math.max(1, Math.trunc(Math.round((minDistSec * sr) / hopLength)));
  const windowHalf = 3;
  budget.charge(numFrames);
  for (let m = 1; m < numFrames - 1; m++) {
    const val = novelty[m];
    if (val <= novelty[m - 1] || val < novelty[m + 1]) continue;
    const wLo = Math.max(0, m - windowHalf);
    const wHi = Math.min(numFrames, m + windowHalf + 1);
    const wLen = wHi - wLo;
    let sum = 0.0;
    for (let j = wLo; j < wHi; j++) sum += novelty[j];
    const mean = sum / wLen;
    let sq = 0.0;
    for (let j = wLo; j < wHi; j++) {
      const d = novelty[j] - mean;
      sq += d * d;
    }
    const thresh = mean + thresholdFactor * Math.sqrt(sq / wLen);
    const farEnough =
      detected.length === 0 || m - detected[detected.length - 1] >= minDistFrames;
    if (val >= thresh && val > 0.15 && farEnough) {
      detected.push(m);
    }
  }

  if (detected.length === 0) {
    detected.push(0);
  }
  const out: number[] = [];
  for (const m of detected) {
    out.push(m * hopLength);
  }
  return out;
}

/** Detect musical/transient onset regions using STFT spectral flux. */
export function findOnsets(
  samples: Float64Array | readonly number[],
  sampleRateHz: number,
  config?: OnsetConfig | OnsetConfigInit | null,
): AudioRegion[] {
  return findOnsetsWithBudget(samples, sampleRateHz, config, new WorkBudget());
}

/** Convenience wrapper for `findOnsets` with default `OnsetConfig`. */
export function findOnsetsSimple(
  samples: Float64Array | readonly number[],
  sampleRateHz: number,
): AudioRegion[] {
  return findOnsets(samples, sampleRateHz, new OnsetConfig());
}

/** `findOnsets` with an explicit `WorkBudget`. */
export function findOnsetsWithBudget(
  samples: Float64Array | readonly number[],
  sampleRateHz: number,
  config: OnsetConfig | OnsetConfigInit | null | undefined,
  budget: WorkBudget,
): AudioRegion[] {
  assertWorkBudget(budget);
  const cfg =
    config === undefined || config === null
      ? new OnsetConfig()
      : config instanceof OnsetConfig && validOnsetConfigs.has(config)
        ? config
        : new OnsetConfig(config);
  const sr = validateSampleRate(sampleRateHz);
  const clean = validateMonoSamplesWithBudget(samples, "samples", budget);
  const n = clean.length;

  const nf = cfg.fftSize;
  const hop = cfg.hopSize;
  let log2Nf = 0;
  let tmp = nf;
  while (tmp > 1) {
    tmp >>= 1;
    log2Nf += 1;
  }
  const estFrames = n >= nf ? 1 + Math.floor((n - nf) / hop) : 1;
  const fftWork = estFrames * nf * Math.max(1, log2Nf);
  budget.charge(fftWork);

  const includeHaar = sr <= 192_000.0;
  const onsetIndices = detectOnsetsInternal(
    clean,
    sr,
    hop,
    nf,
    cfg.thresholdFactor,
    cfg.minDistanceMs * 0.001,
    includeHaar,
    budget,
  );

  const regions: AudioRegion[] = [];
  budget.charge(onsetIndices.length);
  const block = [clean];
  for (let idx = 0; idx < onsetIndices.length; idx++) {
    const start = onsetIndices[idx];
    if (start >= n) continue;
    const nextStart =
      idx + 1 < onsetIndices.length ? Math.min(onsetIndices[idx + 1], n) : n;
    const end = Math.min(Math.max(nextStart, start + 1), n);
    if (start < end) {
      appendRegionChecked(regions, summarizeRegion(block, start, end));
    }
  }
  return regions;
}

/** Truncate or compress long silent regions across multi-channel audio. */
export function truncateSilence(
  channels: readonly (Float64Array | readonly number[])[],
  config?: TruncateSilenceConfig | TruncateSilenceConfigInit | null,
): Float64Array[] {
  return truncateSilenceWithBudget(channels, config, new WorkBudget());
}

/** Mono convenience wrapper for `truncateSilence`. */
export function truncateSilenceMono(
  samples: Float64Array | readonly number[],
  config?: TruncateSilenceConfig | TruncateSilenceConfigInit | null,
): Float64Array {
  const out = truncateSilence([samples], config);
  return out.length > 0 ? out[0] : new Float64Array(0);
}

/** `truncateSilence` with an explicit `WorkBudget`. */
export function truncateSilenceWithBudget(
  channels: readonly (Float64Array | readonly number[])[],
  config: TruncateSilenceConfig | TruncateSilenceConfigInit | null | undefined,
  budget: WorkBudget,
): Float64Array[] {
  assertWorkBudget(budget);
  const cfg =
    config === undefined || config === null
      ? new TruncateSilenceConfig()
      : config instanceof TruncateSilenceConfig && validTruncateConfigs.has(config)
        ? config
        : new TruncateSilenceConfig(config);

  const { channels: cleanBlock, frames } = validateAudioBlockWithBudget(
    channels,
    MIN_CHANNELS,
    MAX_CHANNELS,
    budget,
  );
  const nCh = cleanBlock.length;

  const silentRegions = findSilenceValidated(
    cleanBlock,
    frames,
    cfg.sampleRateHz,
    cfg.thresholdDb,
    cfg.minSilenceMs,
    budget,
  );

  const retainedFrames = Math.trunc(
    Math.round(cfg.maxRetainedSilenceMs * 0.001 * cfg.sampleRateHz),
  );
  const xfFrames = Math.trunc(Math.round(cfg.crossfadeMs * 0.001 * cfg.sampleRateHz));

  const keptSpans: Array<[number, number]> = [];
  let cursor = 0;
  let outFrames = 0;

  for (const region of silentRegions) {
    if (region.startFrame > cursor) {
      outFrames += region.startFrame - cursor;
      keptSpans.push([cursor, region.startFrame]);
    }
    const regLen = region.lenFrames();
    let keep =
      cfg.compressionRatio !== null
        ? Math.trunc(Math.max(retainedFrames, Math.round(regLen / cfg.compressionRatio)))
        : retainedFrames;
    keep = Math.min(keep, regLen);

    if (keep > 0) {
      const head = keep >> 1;
      const tail = keep - head;
      if (head > 0) {
        outFrames += head;
        keptSpans.push([region.startFrame, region.startFrame + head]);
      }
      if (tail > 0) {
        outFrames += tail;
        keptSpans.push([region.endFrame - tail, region.endFrame]);
      }
    }
    cursor = region.endFrame;
  }

  if (cursor < frames) {
    outFrames += frames - cursor;
    keptSpans.push([cursor, frames]);
  }

  if (outFrames > MAX_OUTPUT_FRAMES) {
    throw SpectralEditorError.limitExceeded(
      "MAX_OUTPUT_FRAMES",
      outFrames,
      MAX_OUTPUT_FRAMES,
    );
  }

  const merged: Array<[number, number]> = [];
  for (const [s, e] of keptSpans) {
    if (s >= e) continue;
    if (merged.length > 0 && merged[merged.length - 1][1] === s) {
      merged[merged.length - 1][1] = e;
    } else {
      merged.push([s, e]);
    }
  }

  budget.charge(nCh * outFrames);
  const out: Float64Array[] = [];
  for (let c = 0; c < nCh; c++) {
    out.push(new Float64Array(outFrames));
  }

  const numSpans = merged.length;
  let writePos = 0;
  for (let spanIdx = 0; spanIdx < numSpans; spanIdx++) {
    const [s, e] = merged[spanIdx];
    const spanLen = e - s;
    const taperIn =
      spanIdx > 0 && xfFrames > 0 ? Math.min(xfFrames, spanLen >> 1) : 0;
    const taperOut =
      spanIdx + 1 < numSpans && xfFrames > 0
        ? Math.min(xfFrames, spanLen >> 1)
        : 0;

    for (let cIdx = 0; cIdx < nCh; cIdx++) {
      const ch = cleanBlock[cIdx];
      const dst = out[cIdx];
      for (let offset = 0; offset < spanLen; offset++) {
        let sample = ch[s + offset];
        if (taperIn > 0 && offset < taperIn) {
          const t = (offset + 0.5) / taperIn;
          sample *= 0.5 * (1.0 - Math.cos(Math.PI * t));
        }
        if (taperOut > 0 && offset >= spanLen - taperOut) {
          const dist = spanLen - 1 - offset;
          const t = (dist + 0.5) / taperOut;
          sample *= 0.5 * (1.0 - Math.cos(Math.PI * t));
        }
        dst[writePos + offset] = finishOutputSample(sample);
      }
    }
    writePos += spanLen;
  }

  return out;
}
