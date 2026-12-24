/**
 * Audio-to-MIDI / MPE transcription with self-contained iterative STFT
 * spectral flux, Haar DWT detail energy, YIN/HPS fundamental pitch tracking,
 * capped FFT caches, Nyquist validation, and upfront `WorkBudget` +
 * `MAX_ALLOC_BYTES` accounting (`AUD09`).
 *
 * ## Security Discipline
 *
 * - **Zero Recursion (CWE-674)**: Iterative radix-2 Cooley-Tukey FFT.
 * - **Streaming Spectral Flux & Capped Caches (CWE-400 / CWE-789)**: `detectOnsets`
 *   retains only `prevMags` and `currMags` (`O(nFft)`), never a full
 *   `numFrames x bins` spectrogram matrix, and module FFT tables only cache
 *   lengths `<= MAX_FFT_LEN = 32_768`.
 * - **Nyquist Validation (CWE-20 / CWE-369)**: `fMin` and `fMax` are checked
 *   against `(0, sampleRateHz / 2]`, rejecting `0`, negative, non-finite, or
 *   aliased frequencies upfront before work or allocation.
 */

import { WorkBudget, resolveWorkBudget } from "./budget.js";
import {
  DEFAULT_MPE_BEND_RANGE_SEMITONES,
  ELEMENT_BYTES_F64,
  ELEMENT_BYTES_NOTE,
  MAX_AUDIO_SAMPLES,
  MAX_EVENTS,
  MAX_MPE_BEND_RANGE_SEMITONES,
  MAX_TICK,
  MidiEditError,
  assertPlainRecord,
  canonicalizeF64,
  copyDenseArray,
  isRealFloat64Array,
  readDenseElement,
  readOwnProp,
  rustRound,
  safeFormatValue,
  validateBoolStrict,
  validateBpm,
  validateChannel,
  validateFiniteRange,
  validatePlainArrayLength,
  validatePositiveFinite,
  validatePpqn,
  validateSafeInt,
  validateSampleRate,
} from "./error.js";
import {
  MidiFile,
  PianoRollNote,
  assertMidiFile,
  assertPianoRollNote,
  notesToMidiFile,
} from "./note.js";
import { quantizeTickSwungChecked } from "./quantize.js";
import {
  DEFAULT_SA_HZ,
  ScaleSnapMode,
  TuningOutputMode,
  assertScaleSnapMode,
  snapNotesToScale,
} from "./scale_snap.js";

/** Standard equal-temperament A4 reference frequency in Hz (`440.0`). */
export const DEFAULT_A4_HZ = 440.0;

const PITCH_NAMES: readonly string[] = [
  "C",
  "C#",
  "D",
  "D#",
  "E",
  "F",
  "F#",
  "G",
  "G#",
  "A",
  "A#",
  "B",
];
const MAX_FFT_LEN = 32_768;
const MAX_ONSETS = 65_536;

interface TwiddleStage {
  readonly cosTbl: Float64Array;
  readonly sinTbl: Float64Array;
}

// Module-level FFT caches strictly bounded to lengths <= MAX_FFT_LEN (32,768).
const permCache = new Map<number, Int32Array>();
const twiddleCache = new Map<string, readonly TwiddleStage[]>();

/** Return read-only diagnostic bounds of the capped module FFT caches. */
export function getFftCacheStats(): {
  readonly permEntries: number;
  readonly twiddleEntries: number;
  readonly maxCachedLength: number;
} {
  let maxLen = 0;
  for (const k of permCache.keys()) {
    if (k > maxLen) maxLen = k;
  }
  return Object.freeze({
    permEntries: permCache.size,
    twiddleEntries: twiddleCache.size,
    maxCachedLength: maxLen,
  });
}

const validNotePitches = new WeakSet<NotePitch>();
const validAudioConfigs = new WeakSet<AudioTranscriptionConfig>();
const validTranscriptionResults = new WeakSet<TranscriptionResult>();
const validAnalysisFrames = new WeakSet<AnalysisFrame>();
const validFrameConfigs = new WeakSet<FrameTranscriptionConfig>();

/** Equal-tempered pitch result from `frequencyToNote`. */
export class NotePitch {
  readonly note: string;
  readonly midi: number;
  readonly cents: number;

  constructor(note: string, midi: number, cents: number) {
    if (typeof note !== "string" || note.length === 0) {
      throw MidiEditError.invalidParameter(
        "note",
        "note name must be a non-empty string",
      );
    }
    this.note = note;
    this.midi = validateSafeInt("midi", midi);
    this.cents = canonicalizeF64("cents", cents);
    validNotePitches.add(this);
    Object.freeze(this);
  }
}

function bitLength32(n: number): number {
  return n <= 0 ? 0 : 32 - Math.clz32(n);
}

function validateAudioSamples(
  samples: readonly number[] | Float64Array,
  budget: WorkBudget,
  allowEmpty: boolean,
): Float64Array {
  const isF64 = isRealFloat64Array(samples);
  const len = isF64
    ? samples.length
    : validatePlainArrayLength(
        samples,
        "samples",
        MAX_AUDIO_SAMPLES,
        "MAX_AUDIO_SAMPLES",
      );
  if (len > MAX_AUDIO_SAMPLES) {
    throw MidiEditError.limitExceeded(
      "MAX_AUDIO_SAMPLES",
      len,
      MAX_AUDIO_SAMPLES,
    );
  }
  if (!allowEmpty && len === 0) {
    throw MidiEditError.invalidParameter("samples", "samples must be non-empty");
  }
  if (len === 0) {
    return new Float64Array(0);
  }
  budget.reserveOutput(len, ELEMENT_BYTES_F64, len);
  const clean = new Float64Array(len);
  const arr = isF64 ? undefined : (samples as readonly unknown[]);
  for (let i = 0; i < len; i++) {
    const rawSample = isF64
      ? (samples as Float64Array)[i]
      : readDenseElement(arr!, i, "samples");
    const c = canonicalizeF64("samples", rawSample);
    if (Math.abs(c) > 1.0e6) {
      throw MidiEditError.outOfBounds("audio sample magnitude exceeds 1.0e6");
    }
    clean[i] = c;
  }
  return clean;
}

function rmsEnergyClean(samples: Float64Array, start = 0, end = samples.length): number {
  const n = end - start;
  if (n <= 0) {
    throw MidiEditError.invalidParameter("samples", "samples must be non-empty");
  }
  let sumSq = 0.0;
  for (let i = start; i < end; i++) {
    const s = samples[i];
    sumSq += s * s;
  }
  return Math.sqrt(sumSq / n);
}

/** Compute root-mean-square energy of a finite sample buffer. */
export function rmsEnergy(
  samples: readonly number[] | Float64Array,
  budget?: WorkBudget,
): number {
  const b = resolveWorkBudget(budget);
  const clean = validateAudioSamples(samples, b, false);
  return rmsEnergyClean(clean);
}

/** Convert positive frequency in Hz to nearest note name, MIDI index, and cents. */
export function frequencyToNote(
  hz: number,
  a4Hz: number = DEFAULT_A4_HZ,
): NotePitch {
  const validHz = validatePositiveFinite("hz", hz, 96_000.0);
  const validA4 = validatePositiveFinite("a4_hz", a4Hz, 10_000.0);
  const semisFromA4 = 12.0 * Math.log2(validHz / validA4);
  const exactMidi = 69.0 + semisFromA4;
  const nearestMidi = Math.floor(exactMidi + 0.5);
  const cents = (exactMidi - nearestMidi) * 100.0;
  const pitchClassIdx = ((nearestMidi % 12) + 12) % 12;
  const pitchClass = PITCH_NAMES[pitchClassIdx];
  const octave = Math.floor(nearestMidi / 12) - 1;
  const roundedCents = rustRound(cents * 100.0) / 100.0;
  return new NotePitch(`${pitchClass}${octave}`, nearestMidi, roundedCents);
}

function bitReversePerm(n: number): Int32Array {
  const bits = bitLength32(n) - 1;
  const perm = new Int32Array(n);
  for (let i = 0; i < n; i++) {
    let rev = 0;
    let x = i;
    for (let b = 0; b < bits; b++) {
      rev = (rev << 1) | (x & 1);
      x >>>= 1;
    }
    perm[i] = rev;
  }
  return perm;
}

function getPerm(n: number): Int32Array {
  if (n <= MAX_FFT_LEN) {
    const cached = permCache.get(n);
    if (cached !== undefined) {
      return cached;
    }
  }
  const perm = bitReversePerm(n);
  if (n <= MAX_FFT_LEN) {
    permCache.set(n, perm);
  }
  return perm;
}

function getTwiddles(n: number, inverse: boolean): readonly TwiddleStage[] {
  const key = `${n}:${inverse ? "1" : "0"}`;
  if (n <= MAX_FFT_LEN) {
    const cached = twiddleCache.get(key);
    if (cached !== undefined) {
      return cached;
    }
  }
  const sign = inverse ? 1.0 : -1.0;
  const stages: TwiddleStage[] = [];
  for (let size = 2; size <= n; size <<= 1) {
    const half = size >>> 1;
    const angleStep = sign * ((2.0 * Math.PI) / size);
    const cosTbl = new Float64Array(half);
    const sinTbl = new Float64Array(half);
    for (let k = 0; k < half; k++) {
      cosTbl[k] = Math.cos(angleStep * k);
      sinTbl[k] = Math.sin(angleStep * k);
    }
    stages.push({ cosTbl, sinTbl });
  }
  if (n <= MAX_FFT_LEN) {
    twiddleCache.set(key, stages);
  }
  return stages;
}

function fftInplace(re: Float64Array, im: Float64Array, inverse: boolean): void {
  const n = re.length;
  if (n <= 1) return;
  const perm = getPerm(n);
  for (let i = 0; i < n; i++) {
    const j = perm[i];
    if (i < j) {
      const tr = re[i];
      re[i] = re[j];
      re[j] = tr;
      const ti = im[i];
      im[i] = im[j];
      im[j] = ti;
    }
  }

  const stages = getTwiddles(n, inverse);
  let size = 2;
  for (let sIdx = 0; sIdx < stages.length; sIdx++) {
    const { cosTbl, sinTbl } = stages[sIdx];
    const half = size >>> 1;
    for (let start = 0; start < n; start += size) {
      for (let k = 0; k < half; k++) {
        const evenIdx = start + k;
        const oddIdx = evenIdx + half;
        const wRe = cosTbl[k];
        const wIm = sinTbl[k];
        const oRe = re[oddIdx];
        const oIm = im[oddIdx];
        const tRe = wRe * oRe - wIm * oIm;
        const tIm = wRe * oIm + wIm * oRe;
        const eRe = re[evenIdx];
        const eIm = im[evenIdx];
        re[evenIdx] = eRe + tRe;
        im[evenIdx] = eIm + tIm;
        re[oddIdx] = eRe - tRe;
        im[oddIdx] = eIm - tIm;
      }
    }
    size <<= 1;
  }

  if (inverse) {
    const invN = 1.0 / n;
    for (let i = 0; i < n; i++) {
      re[i] *= invN;
      im[i] *= invN;
    }
  }
}

function rfftMagnitudesInto(
  samples: Float64Array,
  offset: number,
  win: Float64Array,
  re: Float64Array,
  im: Float64Array,
  outMags: Float64Array,
): void {
  const n = win.length;
  for (let i = 0; i < n; i++) {
    re[i] = samples[offset + i] * win[i];
    im[i] = 0.0;
  }
  fftInplace(re, im, false);
  const bins = (n >>> 1) + 1;
  for (let k = 0; k < bins; k++) {
    outMags[k] = Math.hypot(re[k], im[k]);
  }
}

function buildHannWindow(n: number): Float64Array {
  if (n <= 0) return new Float64Array(0);
  if (n === 1) return new Float64Array([1.0]);
  const win = new Float64Array(n);
  const m = n - 1;
  const twoPi = 2.0 * Math.PI;
  for (let i = 0; i < n; i++) {
    win[i] = 0.5 * (1.0 - Math.cos((twoPi * i) / m));
  }
  return win;
}

function parabolicInterpolation(
  y0: number,
  y1: number,
  y2: number,
  peakX: number,
): number {
  const denom = 2.0 * (y0 - 2.0 * y1 + y2);
  if (Math.abs(denom) > 1.0e-12) {
    const delta = (y0 - y2) / denom;
    if (Math.abs(delta) < 1.0) {
      return peakX + delta;
    }
  }
  return peakX;
}

function haarDwtDetailLevel1(samples: Float64Array): Float64Array {
  const n = samples.length;
  if (n === 0) return new Float64Array(0);
  const outLen = Math.ceil(n / 2);
  const out = new Float64Array(outLen);
  const invSqrt2 = 1.0 / Math.SQRT2;
  let j = 0;
  for (let i = 0; i < n; i += 2) {
    const x0 = samples[i];
    const x1 = i + 1 < n ? samples[i + 1] : x0;
    out[j++] = (x0 - x1) * invSqrt2;
  }
  return out;
}

function validateFftLen(field: string, value: unknown): number {
  const nf = validateSafeInt(field, value);
  if (nf === 0) {
    throw MidiEditError.zeroDivision(field);
  }
  if (nf < 2) {
    throw MidiEditError.invalidParameter(field, `${field} must be >= 2`);
  }
  if (nf > MAX_FFT_LEN) {
    throw MidiEditError.limitExceeded("_MAX_FFT_LEN", nf, MAX_FFT_LEN);
  }
  if ((nf & (nf - 1)) !== 0) {
    throw MidiEditError.invalidParameter(
      field,
      `${field} (${nf}) must be a power of 2`,
    );
  }
  return nf;
}

function validateFreqBand(
  fMin: unknown,
  fMax: unknown,
  nyquist: number,
): readonly [number, number] {
  const lo = canonicalizeF64("f_min", fMin);
  if (lo === 0.0) {
    throw MidiEditError.zeroDivision("f_min");
  }
  if (lo < 0.0 || lo > nyquist) {
    throw MidiEditError.invalidParameter(
      "f_min",
      `f_min ${lo} out of (0.0, ${nyquist}]`,
    );
  }
  const hi = canonicalizeF64("f_max", fMax);
  if (hi === 0.0) {
    throw MidiEditError.zeroDivision("f_max");
  }
  if (hi <= lo || hi > nyquist) {
    throw MidiEditError.invalidParameter(
      "f_max",
      `f_max ${hi} must satisfy f_min (${lo}) < f_max <= ${nyquist}`,
    );
  }
  return [lo, hi] as const;
}

function detectOnsetsClean(
  samples: Float64Array,
  sr: number,
  hopLength: number,
  nFft: number,
  thresholdFactor: number,
  minDistanceSeconds: number,
): number[] {
  const n = samples.length;
  if (n === 0) return [];
  if (rmsEnergyClean(samples) < 1.0e-4) return [];
  if (n < nFft) return [0.0];

  const numFrames = 1 + Math.floor((n - nFft) / hopLength);
  if (numFrames <= 1) return [0.0];

  const win = buildHannWindow(nFft);
  const bins = (nFft >>> 1) + 1;
  const sf = new Float64Array(numFrames);
  const re = new Float64Array(nFft);
  const im = new Float64Array(nFft);
  let prevMags = new Float64Array(bins);
  let currMags = new Float64Array(bins);

  // Streaming spectral flux: retain only prevMags and currMags in O(nFft).
  rfftMagnitudesInto(samples, 0, win, re, im, prevMags);
  let maxSf = 0.0;
  for (let m = 1; m < numFrames; m++) {
    const off = m * hopLength;
    rfftMagnitudesInto(samples, off, win, re, im, currMags);
    let flux = 0.0;
    for (let k = 0; k < bins; k++) {
      const diff = currMags[k] - prevMags[k];
      if (diff > 0.0) {
        flux += diff;
      }
    }
    sf[m] = flux;
    if (flux > maxSf) {
      maxSf = flux;
    }
    const tmp = prevMags;
    prevMags = currMags;
    currMags = tmp;
  }
  if (maxSf > 0.0) {
    const invMaxSf = 1.0 / maxSf;
    for (let m = 0; m < numFrames; m++) {
      sf[m] *= invMaxSf;
    }
  }

  const cd = haarDwtDetailLevel1(samples);
  const weDiff = new Float64Array(numFrames);
  const dHop = Math.max(1, hopLength >>> 1);
  const nCd = cd.length;
  const rawWe = new Float64Array(numFrames);
  for (let m = 0; m < numFrames; m++) {
    const cStart = m * dHop;
    if (cStart < nCd) {
      const cEnd = Math.min(nCd, cStart + dHop);
      let eSum = 0.0;
      for (let idx = cStart; idx < cEnd; idx++) {
        const v = cd[idx];
        eSum += v * v;
      }
      rawWe[m] = eSum;
    }
  }
  let maxWe = 0.0;
  for (let m = 1; m < numFrames; m++) {
    const diff = rawWe[m] - rawWe[m - 1];
    if (diff > 0.0) {
      weDiff[m] = diff;
      if (diff > maxWe) maxWe = diff;
    }
  }
  if (maxWe > 0.0) {
    const invMaxWe = 1.0 / maxWe;
    for (let m = 0; m < numFrames; m++) {
      weDiff[m] *= invMaxWe;
    }
  }

  const novelty = new Float64Array(numFrames);
  for (let m = 0; m < numFrames; m++) {
    novelty[m] = 0.5 * sf[m] + 0.5 * weDiff[m];
  }

  const detectedFrames: number[] = [];
  if (rmsEnergyClean(samples, 0, Math.min(n, nFft)) > 0.02) {
    detectedFrames.push(0);
  }

  const minDistFrames = Math.max(
    1,
    rustRound((minDistanceSeconds * sr) / hopLength),
  );
  const windowHalf = 3;
  for (let m = 1; m < numFrames - 1; m++) {
    const val = novelty[m];
    if (val <= novelty[m - 1] || val < novelty[m + 1]) {
      continue;
    }
    const wStart = Math.max(0, m - windowHalf);
    const wEnd = Math.min(numFrames, m + windowHalf + 1);
    const wLen = wEnd - wStart;
    let sum = 0.0;
    for (let idx = wStart; idx < wEnd; idx++) {
      sum += novelty[idx];
    }
    const meanVal = sum / wLen;
    let varSum = 0.0;
    for (let idx = wStart; idx < wEnd; idx++) {
      const d = novelty[idx] - meanVal;
      varSum += d * d;
    }
    const stdVal = Math.sqrt(varSum / wLen);
    const threshold = meanVal + thresholdFactor * stdVal;
    const farEnough =
      detectedFrames.length === 0 ||
      m - detectedFrames[detectedFrames.length - 1] >= minDistFrames;
    if (val >= threshold && val > 0.15 && farEnough) {
      detectedFrames.push(m);
      if (detectedFrames.length > MAX_ONSETS) {
        throw MidiEditError.limitExceeded(
          "MAX_ONSETS",
          detectedFrames.length,
          MAX_ONSETS,
        );
      }
    }
  }

  if (detectedFrames.length === 0) {
    detectedFrames.push(0);
  }

  const out: number[] = new Array(detectedFrames.length);
  for (let i = 0; i < detectedFrames.length; i++) {
    out[i] = (detectedFrames[i] * hopLength) / sr;
  }
  return out;
}

/** Detect musical note onset timestamps (seconds) via streaming STFT flux + Haar DWT. */
export function detectOnsets(
  samples: readonly number[] | Float64Array,
  sampleRateHz: number,
  hopLength = 512,
  nFft = 1024,
  thresholdFactor = 1.5,
  minDistanceSeconds = 0.08,
  budget?: WorkBudget,
): number[] {
  const sr = validateSampleRate(sampleRateHz);
  const hop = validateSafeInt("hop_length", hopLength);
  if (hop === 0) {
    throw MidiEditError.zeroDivision("hop_length");
  }
  if (hop < 1) {
    throw MidiEditError.invalidParameter("hop_length", "must be >= 1");
  }
  if (hop > MAX_AUDIO_SAMPLES) {
    throw MidiEditError.limitExceeded(
      "MAX_AUDIO_SAMPLES",
      hop,
      MAX_AUDIO_SAMPLES,
    );
  }
  const nf = validateFftLen("n_fft", nFft);
  const tf = validatePositiveFinite("threshold_factor", thresholdFactor, 100.0);
  const mds = validatePositiveFinite(
    "min_distance_seconds",
    minDistanceSeconds,
    60.0,
  );
  const b = resolveWorkBudget(budget);
  const clean = validateAudioSamples(samples, b, true);
  const nClean = clean.length;
  if (nClean >= nf) {
    const numFrames = 1 + Math.floor((nClean - nf) / hop);
    if (numFrames > 1) {
      const stftWork = nClean * 4 + numFrames * nf * bitLength32(nf);
      const stftAlloc =
        (Math.floor(nClean / 2) + 1) * 8 +
        numFrames * 24 +
        (nf * 3 + ((nf >>> 1) + 1) * 2) * 8;
      b.checkAvailable(stftWork);
      b.checkAlloc(stftAlloc);
      b.charge(stftWork);
      b.chargeAlloc(stftAlloc);
    }
  }
  return detectOnsetsClean(clean, sr, hop, nf, tf, mds);
}

function yinDifferenceFft(
  samples: Float64Array,
  wSize: number,
  tauMax: number,
): Float64Array {
  const n = samples.length;
  const sq = new Float64Array(n + 1);
  let acc = 0.0;
  for (let i = 0; i < n; i++) {
    const x = samples[i];
    acc += x * x;
    sq[i + 1] = acc;
  }

  const needed = n + wSize;
  const fftLen = 1 << bitLength32(needed - 1);
  const aRe = new Float64Array(fftLen);
  const aIm = new Float64Array(fftLen);
  const bRe = new Float64Array(fftLen);
  const bIm = new Float64Array(fftLen);

  for (let k = 0; k < wSize; k++) {
    aRe[k] = samples[wSize - 1 - k];
  }
  for (let k = 0; k < n; k++) {
    bRe[k] = samples[k];
  }

  fftInplace(aRe, aIm, false);
  fftInplace(bRe, bIm, false);
  for (let k = 0; k < fftLen; k++) {
    const ar = aRe[k];
    const ai = aIm[k];
    const br = bRe[k];
    const bi = bIm[k];
    aRe[k] = ar * br - ai * bi;
    aIm[k] = ar * bi + ai * br;
  }
  fftInplace(aRe, aIm, true);

  const d = new Float64Array(tauMax + 1);
  const energy0 = sq[wSize];
  for (let tau = 1; tau <= tauMax; tau++) {
    const energyTau = sq[wSize + tau] - sq[tau];
    const cross = aRe[wSize - 1 + tau];
    const val = energy0 + energyTau - 2.0 * cross;
    d[tau] = val > 0.0 ? val : 0.0;
  }
  return d;
}

function yinPitchClean(
  samples: Float64Array,
  sr: number,
  fMin: number,
  fMax: number,
  threshold: number,
): number {
  const n = samples.length;
  if (n === 0 || rmsEnergyClean(samples) < 1.0e-4) {
    return 0.0;
  }
  const tauMin = Math.max(2, Math.floor(sr / fMax));
  const tauMax = Math.min(n >>> 1, Math.ceil(sr / fMin));
  if (tauMax <= tauMin) {
    return 0.0;
  }
  const wSize = n - tauMax;

  let d: Float64Array;
  if (tauMax * wSize <= 200_000) {
    d = new Float64Array(tauMax + 1);
    for (let tau = 1; tau <= tauMax; tau++) {
      let diffSum = 0.0;
      for (let j = 0; j < wSize; j++) {
        const diff = samples[j] - samples[j + tau];
        diffSum += diff * diff;
      }
      d[tau] = diffSum;
    }
  } else {
    d = yinDifferenceFft(samples, wSize, tauMax);
  }

  const dPrime = new Float64Array(tauMax + 1).fill(1.0);
  let runningSum = 0.0;
  for (let tau = 1; tau <= tauMax; tau++) {
    runningSum += d[tau];
    dPrime[tau] = runningSum > 0.0 ? d[tau] / (runningSum / tau) : 1.0;
  }

  let bestTau: number | undefined;
  for (let tau = tauMin; tau <= tauMax; tau++) {
    if (dPrime[tau] < threshold) {
      let t = tau;
      while (t < tauMax && dPrime[t + 1] < dPrime[t]) {
        t++;
      }
      bestTau = t;
      break;
    }
  }

  let chosenTau: number;
  if (bestTau === undefined) {
    let minVal = Number.POSITIVE_INFINITY;
    let minTau = tauMin;
    for (let tau = tauMin; tau <= tauMax; tau++) {
      if (dPrime[tau] < minVal) {
        minVal = dPrime[tau];
        minTau = tau;
      }
    }
    if (minVal > 0.85) {
      return 0.0;
    }
    chosenTau = minTau;
  } else {
    chosenTau = bestTau;
  }

  let refinedTau: number;
  if (tauMin < chosenTau && chosenTau < tauMax) {
    refinedTau = parabolicInterpolation(
      dPrime[chosenTau - 1],
      dPrime[chosenTau],
      dPrime[chosenTau + 1],
      chosenTau,
    );
  } else {
    refinedTau = chosenTau;
  }

  if (refinedTau <= 0.0) return 0.0;
  const pitch = sr / refinedTau;
  if (pitch >= fMin && pitch <= fMax) {
    return pitch;
  }
  return 0.0;
}

function chargeYinBudget(
  b: WorkBudget,
  nClean: number,
  sr: number,
  fmin: number,
  fmax: number,
): void {
  if (nClean <= 0) return;
  const tauMin = Math.max(2, Math.floor(sr / fmax));
  const tauMax = Math.min(nClean >>> 1, Math.ceil(sr / fmin));
  if (tauMax <= tauMin) return;
  const wSize = nClean - tauMax;
  let yinWork: number;
  let yinAlloc: number;
  if (tauMax * wSize <= 200_000) {
    yinWork = tauMax * wSize;
    yinAlloc = (tauMax + 1) * 16;
  } else {
    const fftLen = 1 << bitLength32(nClean + wSize - 1);
    yinWork = 3 * fftLen * bitLength32(fftLen) + nClean + tauMax;
    yinAlloc = (4 * fftLen + nClean + 1 + 2 * (tauMax + 1)) * 8;
  }
  b.checkAvailable(yinWork);
  b.checkAlloc(yinAlloc);
  b.charge(yinWork);
  b.chargeAlloc(yinAlloc);
}

function chargeHpsBudget(
  b: WorkBudget,
  nClean: number,
  numHarmonics: number,
  nFft?: number,
): void {
  if (nClean <= 0) return;
  const fftLen =
    nFft === undefined
      ? Math.min(
          8_192,
          Math.max(1_024, nClean <= 1 ? 1 : 1 << bitLength32(nClean - 1)),
        )
      : nFft;
  const hpsWork = fftLen * bitLength32(fftLen) + ((fftLen >>> 1) + 1) * numHarmonics;
  const hpsAlloc = fftLen * 32;
  b.checkAvailable(hpsWork);
  b.checkAlloc(hpsAlloc);
  b.charge(hpsWork);
  b.chargeAlloc(hpsAlloc);
}

/** Estimate fundamental pitch (Hz) using strictly iterative YIN. */
export function yinPitch(
  samples: readonly number[] | Float64Array,
  sampleRateHz: number,
  fMin = 40.0,
  fMax = 2_000.0,
  threshold = 0.15,
  budget?: WorkBudget,
): number {
  const sr = validateSampleRate(sampleRateHz);
  const [fmin, fmax] = validateFreqBand(fMin, fMax, sr / 2.0);
  const thr = validateFiniteRange("threshold", threshold, 0.0, 1.0);
  if (thr <= 0.0 || thr >= 1.0) {
    throw MidiEditError.invalidParameter(
      "threshold",
      `threshold ${thr} must lie in (0.0, 1.0)`,
    );
  }
  const b = resolveWorkBudget(budget);
  const clean = validateAudioSamples(samples, b, true);
  chargeYinBudget(b, clean.length, sr, fmin, fmax);
  return yinPitchClean(clean, sr, fmin, fmax, thr);
}

function hpsPitchClean(
  samples: Float64Array,
  sr: number,
  numHarmonics: number,
  fMin: number,
  fMax: number,
  nFft?: number,
): number {
  const n = samples.length;
  if (n === 0 || rmsEnergyClean(samples) < 1.0e-4) {
    return 0.0;
  }
  let fftLen: number;
  if (nFft === undefined) {
    const p2 = n <= 1 ? 1 : 1 << bitLength32(n - 1);
    fftLen = Math.min(8_192, Math.max(1_024, p2));
  } else {
    fftLen = nFft;
  }

  const takeLen = Math.min(n, fftLen);
  const win = buildHannWindow(takeLen);
  const re = new Float64Array(fftLen);
  const im = new Float64Array(fftLen);
  for (let i = 0; i < takeLen; i++) {
    re[i] = samples[i] * win[i];
  }
  fftInplace(re, im, false);
  const kBins = (fftLen >>> 1) + 1;
  const mags = new Float64Array(kBins);
  for (let k = 0; k < kBins; k++) {
    mags[k] = Math.hypot(re[k], im[k]);
  }

  const freqStep = sr / fftLen;
  const kMin = Math.max(1, Math.floor(fMin / freqStep));
  const kMax = Math.min(
    Math.floor(kBins / numHarmonics),
    Math.ceil(fMax / freqStep),
  );
  if (kMax <= kMin) {
    return 0.0;
  }

  let bestK = kMin;
  let maxHps = Number.NEGATIVE_INFINITY;
  const hpsScores = new Float64Array(kMax + 2);
  for (let k = kMin; k <= kMax; k++) {
    let logProd = 0.0;
    for (let h = 1; h <= numHarmonics; h++) {
      const kh = k * h;
      if (kh < kBins) {
        logProd += Math.log(mags[kh] + 1.0e-9);
      }
    }
    hpsScores[k] = logProd;
    if (logProd > maxHps) {
      maxHps = logProd;
      bestK = k;
    }
  }

  let refinedK: number;
  if (kMin < bestK && bestK < kMax) {
    refinedK = parabolicInterpolation(
      hpsScores[bestK - 1],
      maxHps,
      hpsScores[bestK + 1],
      bestK,
    );
  } else {
    refinedK = bestK;
  }

  const pitch = refinedK * freqStep;
  if (pitch >= fMin && pitch <= fMax) {
    return pitch;
  }
  return 0.0;
}

/** Estimate fundamental pitch (Hz) via Harmonic Product Spectrum. */
export function hpsPitch(
  samples: readonly number[] | Float64Array,
  sampleRateHz: number,
  numHarmonics = 5,
  fMin = 40.0,
  fMax = 2_000.0,
  nFft?: number,
  budget?: WorkBudget,
): number {
  const sr = validateSampleRate(sampleRateHz);
  const nh = validateSafeInt("num_harmonics", numHarmonics);
  if (nh === 0) {
    throw MidiEditError.zeroDivision("num_harmonics");
  }
  if (nh < 1 || nh > 64) {
    throw MidiEditError.invalidParameter(
      "num_harmonics",
      `num_harmonics ${nh} out of 1..=64`,
    );
  }
  const [fmin, fmax] = validateFreqBand(fMin, fMax, sr / 2.0);
  const nf = nFft === undefined ? undefined : validateFftLen("n_fft", nFft);
  const b = resolveWorkBudget(budget);
  const clean = validateAudioSamples(samples, b, true);
  chargeHpsBudget(b, clean.length, nh, nf);
  return hpsPitchClean(clean, sr, nh, fmin, fmax, nf);
}

/** Options accepted by `AudioTranscriptionConfig`. */
export interface AudioTranscriptionConfigOptions {
  readonly bpm?: number;
  readonly ppqn?: number;
  readonly channel?: number;
  readonly quantizeGridTicks?: number;
  readonly quantizeStrength?: number;
  readonly useMpe?: boolean;
  readonly mpeBendRangeSemitones?: number;
  readonly scaleSnap?: ScaleSnapMode;
  readonly onsetThresholdFactor?: number;
  readonly minOnsetDistanceSeconds?: number;
  readonly a4Hz?: number;
}

/** Configuration for `transcribeAudioToNotes`. */
export class AudioTranscriptionConfig {
  readonly bpm: number;
  readonly ppqn: number;
  readonly channel: number;
  readonly quantizeGridTicks?: number;
  readonly quantizeStrength: number;
  readonly useMpe: boolean;
  readonly mpeBendRangeSemitones: number;
  readonly scaleSnap?: ScaleSnapMode;
  readonly onsetThresholdFactor: number;
  readonly minOnsetDistanceSeconds: number;
  readonly a4Hz: number;

  constructor(options: AudioTranscriptionConfigOptions = {}) {
    const rec = assertPlainRecord(options, "config");
    const bpmRaw = readOwnProp(rec, "bpm");
    const ppqnRaw = readOwnProp(rec, "ppqn");
    const chRaw = readOwnProp(rec, "channel");
    const qGridRaw = readOwnProp(rec, "quantizeGridTicks");
    const qStrRaw = readOwnProp(rec, "quantizeStrength");
    const mpeRaw = readOwnProp(rec, "useMpe");
    const mbrRaw = readOwnProp(rec, "mpeBendRangeSemitones");
    const snapRaw = readOwnProp(rec, "scaleSnap");
    const otfRaw = readOwnProp(rec, "onsetThresholdFactor");
    const modsRaw = readOwnProp(rec, "minOnsetDistanceSeconds");
    const a4Raw = readOwnProp(rec, "a4Hz");

    const b = validateBpm(bpmRaw === undefined ? 120.0 : bpmRaw);
    const p = validatePpqn(ppqnRaw === undefined ? 480 : ppqnRaw);
    const ch = validateChannel(chRaw === undefined ? 0 : chRaw);
    let qGrid: number | undefined;
    if (qGridRaw !== undefined) {
      const g = validateSafeInt("quantize_grid_ticks", qGridRaw);
      if (g < 0) {
        throw MidiEditError.invalidParameter(
          "quantize_grid_ticks",
          "must be >= 0",
        );
      }
      if (g === 0) {
        throw MidiEditError.zeroDivision("quantize_grid_ticks");
      }
      qGrid = g;
    }
    const qs = validateFiniteRange(
      "quantize_strength",
      qStrRaw === undefined ? 1.0 : qStrRaw,
      0.0,
      1.0,
    );
    const um = validateBoolStrict(
      "use_mpe",
      mpeRaw === undefined ? true : mpeRaw,
    );
    const mbr = validateSafeInt(
      "mpe_bend_range_semitones",
      mbrRaw === undefined ? DEFAULT_MPE_BEND_RANGE_SEMITONES : mbrRaw,
    );
    if (mbr < 1 || mbr > MAX_MPE_BEND_RANGE_SEMITONES) {
      throw MidiEditError.invalidParameter(
        "mpe_bend_range_semitones",
        `mpe_bend_range_semitones ${mbr} out of 1..=${MAX_MPE_BEND_RANGE_SEMITONES}`,
      );
    }
    const ss = snapRaw === undefined ? undefined : assertScaleSnapMode(snapRaw);
    const otf = validatePositiveFinite(
      "onset_threshold_factor",
      otfRaw === undefined ? 1.5 : otfRaw,
      10.0,
    );
    const mods = validatePositiveFinite(
      "min_onset_distance_seconds",
      modsRaw === undefined ? 0.08 : modsRaw,
      10.0,
    );
    const a4 = validateFiniteRange(
      "a4_hz",
      a4Raw === undefined ? DEFAULT_A4_HZ : a4Raw,
      100.0,
      2_000.0,
    );

    this.bpm = b;
    this.ppqn = p;
    this.channel = ch;
    this.quantizeGridTicks = qGrid;
    this.quantizeStrength = qs;
    this.useMpe = um;
    this.mpeBendRangeSemitones = mbr;
    this.scaleSnap = ss;
    this.onsetThresholdFactor = otf;
    this.minOnsetDistanceSeconds = mods;
    this.a4Hz = a4;
    validAudioConfigs.add(this);
    Object.freeze(this);
  }

  static default(): AudioTranscriptionConfig {
    return new AudioTranscriptionConfig();
  }

  validate(): AudioTranscriptionConfig {
    return new AudioTranscriptionConfig({
      bpm: this.bpm,
      ppqn: this.ppqn,
      channel: this.channel,
      quantizeGridTicks: this.quantizeGridTicks,
      quantizeStrength: this.quantizeStrength,
      useMpe: this.useMpe,
      mpeBendRangeSemitones: this.mpeBendRangeSemitones,
      scaleSnap: this.scaleSnap,
      onsetThresholdFactor: this.onsetThresholdFactor,
      minOnsetDistanceSeconds: this.minOnsetDistanceSeconds,
      a4Hz: this.a4Hz,
    });
  }
}

export function assertAudioTranscriptionConfig(
  value: unknown,
): AudioTranscriptionConfig {
  if (
    !(value instanceof AudioTranscriptionConfig) ||
    !validAudioConfigs.has(value)
  ) {
    throw MidiEditError.invalidParameter(
      "config",
      `expected AudioTranscriptionConfig, got ${safeFormatValue(value)}`,
    );
  }
  return value.validate();
}

/** Output of `transcribeAudioToNotes`. */
export class TranscriptionResult {
  readonly notes: readonly PianoRollNote[];
  readonly midiFile: MidiFile;

  constructor(notes: readonly PianoRollNote[], midiFile: MidiFile) {
    const rawNotes = copyDenseArray(notes, "notes", MAX_EVENTS, "MAX_EVENTS");
    const validated: PianoRollNote[] = new Array(rawNotes.length);
    for (let i = 0; i < rawNotes.length; i++) {
      validated[i] = assertPianoRollNote(rawNotes[i]);
    }
    this.notes = Object.freeze(validated);
    this.midiFile = assertMidiFile(midiFile);
    validTranscriptionResults.add(this);
    Object.freeze(this);
  }
}

/** Transcribe a finite mono audio buffer into `PianoRollNote[]` and an SMF `MidiFile`. */
export function transcribeAudioToNotes(
  samples: readonly number[] | Float64Array,
  sampleRateHz: number,
  config?: AudioTranscriptionConfig,
  budget?: WorkBudget,
): TranscriptionResult {
  const cfg =
    config === undefined
      ? AudioTranscriptionConfig.default()
      : assertAudioTranscriptionConfig(config);
  const sr = validateSampleRate(sampleRateHz);
  const b = resolveWorkBudget(budget);
  const clean = validateAudioSamples(samples, b, false);
  const nSamples = clean.length;

  b.checkAvailable(nSamples);
  b.charge(nSamples);
  const overallRms = rmsEnergyClean(clean);
  let notes: PianoRollNote[] = [];

  if (overallRms >= 1.0e-4) {
    const numFrames =
      nSamples < 1024 ? 1 : 1 + Math.floor((nSamples - 1024) / 512);
    const stftAlloc = nSamples * 12 + numFrames * (513 * 16 + 64);
    const stftWork = nSamples * 4 + numFrames * 10_240;
    b.checkAvailable(stftWork);
    b.checkAlloc(stftAlloc);
    b.charge(stftWork);
    b.chargeAlloc(stftAlloc);

    let onsets = detectOnsetsClean(
      clean,
      sr,
      512,
      1024,
      cfg.onsetThresholdFactor,
      cfg.minOnsetDistanceSeconds,
    );
    if (onsets.length === 0) {
      onsets = [0.0];
    }

    const totalDurSec = nSamples / sr;
    const tps = (cfg.bpm * cfg.ppqn) / 60.0;
    const strengthMilli = Math.max(
      0,
      Math.min(1000, rustRound(cfg.quantizeStrength * 1000.0)),
    );
    const maxWin = Math.max(4_096, Math.min(16_384, Math.ceil((3.0 * sr) / 40.0)));

    const maxNotes = Math.min(onsets.length, MAX_EVENTS);
    b.reserveOutput(maxNotes, ELEMENT_BYTES_NOTE, maxNotes);

    for (let idx = 0; idx < onsets.length; idx++) {
      if (notes.length >= MAX_EVENTS) {
        break;
      }
      const tStart = onsets[idx];
      const tNext = idx + 1 < onsets.length ? onsets[idx + 1] : totalDurSec;
      const sStart = Math.min(nSamples, Math.max(0, rustRound(tStart * sr)));
      const sEnd = Math.min(nSamples, Math.max(0, rustRound(tNext * sr)));
      if (sEnd - sStart < 64) {
        continue;
      }

      const segLen = sEnd - sStart;
      const skip = Math.min(segLen >>> 2, Math.trunc(0.015 * sr));
      const stableStart = segLen > skip + 32 ? sStart + skip : sStart;
      const stableLen = sEnd - stableStart;

      const pitchLen = Math.min(stableLen, maxWin);
      const pitchSlice = clean.subarray(stableStart, stableStart + pitchLen);
      const fMin = 40.0;
      const fMax = Math.min(2000.0, sr * 0.5);
      if (fMax <= fMin) {
        continue;
      }
      chargeYinBudget(b, pitchLen, sr, fMin, fMax);

      let pitchHz = yinPitchClean(pitchSlice, sr, fMin, fMax, 0.15);
      if (pitchHz <= 0.0) {
        chargeHpsBudget(b, pitchLen, 5, undefined);
        pitchHz = hpsPitchClean(pitchSlice, sr, 5, fMin, fMax, undefined);
      }
      if (pitchHz <= 0.0) {
        continue;
      }

      const notePitch = frequencyToNote(pitchHz, cfg.a4Hz);
      if (notePitch.midi < 0 || notePitch.midi > 127) {
        continue;
      }

      const rawStart = Math.max(0, rustRound(tStart * tps));
      const startTick =
        cfg.quantizeGridTicks !== undefined
          ? quantizeTickSwungChecked(
              rawStart,
              cfg.quantizeGridTicks,
              strengthMilli,
              0,
            )
          : Math.min(rawStart, MAX_TICK - 1);

      const segDurTicks = Math.max(
        1,
        Math.min(
          MAX_TICK - startTick,
          Math.max(1, rustRound((tNext - tStart) * tps)),
        ),
      );

      b.checkAvailable(stableLen);
      b.charge(stableLen);
      const segRms = rmsEnergyClean(clean, stableStart, sEnd);
      const vel = Math.max(1, Math.min(127, rustRound(segRms * 200.0)));
      const bendCents = cfg.useMpe
        ? Math.max(-50.0, Math.min(50.0, notePitch.cents))
        : 0.0;

      notes.push(
        PianoRollNote.withMpe(
          startTick,
          segDurTicks,
          cfg.channel,
          notePitch.midi,
          vel,
          bendCents,
          64,
          0,
        ),
      );
    }
  }

  if (cfg.scaleSnap !== undefined && notes.length > 0) {
    const tuning = cfg.useMpe
      ? TuningOutputMode.mpeShrutiMicrotonal(
          DEFAULT_SA_HZ,
          cfg.mpeBendRangeSemitones,
        )
      : TuningOutputMode.TwelveTetMidi;
    notes = snapNotesToScale(notes, cfg.scaleSnap, tuning, b);
  }

  const mpeOpt = cfg.useMpe ? cfg.mpeBendRangeSemitones : undefined;
  const midiFile = notesToMidiFile(notes, cfg.ppqn, cfg.bpm, mpeOpt, b);
  return new TranscriptionResult(notes, midiFile);
}

/** Pre-extracted audio analysis frame for deterministic transcription. */
export class AnalysisFrame {
  readonly timeSeconds: number;
  readonly isOnset: boolean;
  readonly pitchHz: number;
  readonly rmsAmplitude: number;

  constructor(
    timeSeconds: number,
    isOnset: boolean,
    pitchHz: number,
    rmsAmplitude: number,
  ) {
    this.timeSeconds = validateFiniteRange(
      "time_seconds",
      timeSeconds,
      0.0,
      86_400.0,
    );
    this.isOnset = validateBoolStrict("is_onset", isOnset);
    this.pitchHz = validateFiniteRange("pitch_hz", pitchHz, 0.0, 96_000.0);
    this.rmsAmplitude = validateFiniteRange(
      "rms_amplitude",
      rmsAmplitude,
      0.0,
      1.0,
    );
    validAnalysisFrames.add(this);
    Object.freeze(this);
  }
}

export function assertAnalysisFrame(value: unknown): AnalysisFrame {
  if (!(value instanceof AnalysisFrame) || !validAnalysisFrames.has(value)) {
    throw MidiEditError.invalidParameter(
      "frame",
      `expected AnalysisFrame, got ${safeFormatValue(value)}`,
    );
  }
  return new AnalysisFrame(
    value.timeSeconds,
    value.isOnset,
    value.pitchHz,
    value.rmsAmplitude,
  );
}

/** Options accepted by `FrameTranscriptionConfig`. */
export interface FrameTranscriptionConfigOptions {
  readonly bpm?: number;
  readonly ppqn?: number;
  readonly channel?: number;
  readonly useMpe?: boolean;
  readonly a4Hz?: number;
  readonly minRmsThreshold?: number;
}

/** Configuration for `transcribeFramesToNotes`. */
export class FrameTranscriptionConfig {
  readonly bpm: number;
  readonly ppqn: number;
  readonly channel: number;
  readonly useMpe: boolean;
  readonly a4Hz: number;
  readonly minRmsThreshold: number;

  constructor(options: FrameTranscriptionConfigOptions = {}) {
    const rec = assertPlainRecord(options, "config");
    const bpmRaw = readOwnProp(rec, "bpm");
    const ppqnRaw = readOwnProp(rec, "ppqn");
    const chRaw = readOwnProp(rec, "channel");
    const mpeRaw = readOwnProp(rec, "useMpe");
    const a4Raw = readOwnProp(rec, "a4Hz");
    const mrRaw = readOwnProp(rec, "minRmsThreshold");

    this.bpm = validateBpm(bpmRaw === undefined ? 120.0 : bpmRaw);
    this.ppqn = validatePpqn(ppqnRaw === undefined ? 480 : ppqnRaw);
    this.channel = validateChannel(chRaw === undefined ? 0 : chRaw);
    this.useMpe = validateBoolStrict(
      "use_mpe",
      mpeRaw === undefined ? true : mpeRaw,
    );
    this.a4Hz = validateFiniteRange(
      "a4_hz",
      a4Raw === undefined ? DEFAULT_A4_HZ : a4Raw,
      100.0,
      2_000.0,
    );
    this.minRmsThreshold = validateFiniteRange(
      "min_rms_threshold",
      mrRaw === undefined ? 0.01 : mrRaw,
      0.0,
      1.0,
    );
    validFrameConfigs.add(this);
    Object.freeze(this);
  }

  static default(): FrameTranscriptionConfig {
    return new FrameTranscriptionConfig();
  }
}

export function assertFrameTranscriptionConfig(
  value: unknown,
): FrameTranscriptionConfig {
  if (
    !(value instanceof FrameTranscriptionConfig) ||
    !validFrameConfigs.has(value)
  ) {
    throw MidiEditError.invalidParameter(
      "config",
      `expected FrameTranscriptionConfig, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Convert pre-extracted `AnalysisFrame[]` into `PianoRollNote[]`. */
export function transcribeFramesToNotes(
  frames: readonly AnalysisFrame[],
  config?: FrameTranscriptionConfig,
  budget?: WorkBudget,
): PianoRollNote[] {
  const cfg =
    config === undefined
      ? FrameTranscriptionConfig.default()
      : assertFrameTranscriptionConfig(config);
  const b = resolveWorkBudget(budget);
  const n = validatePlainArrayLength(frames, "frames", MAX_EVENTS, "MAX_EVENTS");
  b.checkAvailable(n);
  b.checkAllocItems(n, ELEMENT_BYTES_NOTE);

  let prevTime = -1.0;
  const validFrames: AnalysisFrame[] = new Array(n);
  const framesArr = frames as readonly unknown[];
  for (let idx = 0; idx < n; idx++) {
    b.charge(1);
    const fr = assertAnalysisFrame(readDenseElement(framesArr, idx, "frames"));
    if (idx > 0 && fr.timeSeconds < prevTime) {
      throw MidiEditError.invalidParameter(
        "time_seconds",
        `frame timestamps must be non-decreasing at index ${idx}`,
      );
    }
    prevTime = fr.timeSeconds;
    validFrames[idx] = fr;
  }

  const tps = (cfg.bpm * cfg.ppqn) / 60.0;
  b.reserveOutput(validFrames.length, ELEMENT_BYTES_NOTE, validFrames.length);
  const out: PianoRollNote[] = [];

  let idx = 0;
  const nFrames = validFrames.length;
  while (idx < nFrames) {
    const fr = validFrames[idx];
    if (
      (!fr.isOnset && idx > 0) ||
      fr.pitchHz <= 0.0 ||
      fr.rmsAmplitude < cfg.minRmsThreshold
    ) {
      idx += 1;
      continue;
    }
    let endIdx = idx + 1;
    while (
      endIdx < nFrames &&
      !validFrames[endIdx].isOnset &&
      validFrames[endIdx].rmsAmplitude >= cfg.minRmsThreshold
    ) {
      endIdx += 1;
    }
    const tEnd =
      endIdx < nFrames
        ? validFrames[endIdx].timeSeconds
        : validFrames[endIdx - 1].timeSeconds + 0.1;
    const np = frequencyToNote(fr.pitchHz, cfg.a4Hz);
    if (np.midi >= 0 && np.midi <= 127) {
      const startTick = Math.min(
        MAX_TICK - 1,
        Math.max(0, rustRound(fr.timeSeconds * tps)),
      );
      const durRaw = Math.max(
        1,
        rustRound(Math.max(0.01, tEnd - fr.timeSeconds) * tps),
      );
      const durTicks = Math.max(1, Math.min(MAX_TICK - startTick, durRaw));
      const vel = Math.max(1, Math.min(127, rustRound(fr.rmsAmplitude * 127.0)));
      const bend = cfg.useMpe ? Math.max(-50.0, Math.min(50.0, np.cents)) : 0.0;
      out.push(
        PianoRollNote.withMpe(
          startTick,
          durTicks,
          cfg.channel,
          np.midi,
          vel,
          bend,
          64,
          0,
        ),
      );
    }
    idx = endIdx;
  }

  return out;
}
