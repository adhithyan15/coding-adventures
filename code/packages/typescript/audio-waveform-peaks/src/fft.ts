/**
 * Self-contained pure-TypeScript STFT, radix-2 FFT, Bluestein FFT, and windows
 * (`AUD07`).
 *
 * ## Literate Spectral Design
 *
 * Provides deterministic, zero-dependency, zero-recursion (**CWE-674**)
 * spectral analysis matching `dsp-fft` and `dsp-stft`:
 *
 * - Analysis windows: `WindowType.RECTANGULAR`, `HAMMING`, `HANN`, and
 *   `BLACKMAN` using symmetric sampling across `[0, nFft - 1]`.
 * - Power-of-two lengths use iterative decimation-in-time Cooley-Tukey radix-2
 *   over typed `Float64Array` buffers.
 * - Non-power-of-two lengths use Bluestein's chirp-z convolution mapped onto
 *   power-of-two length `M = nextPow2(2 * N - 1)`.
 * - Strict-mode STFT framing: `numFrames = 1 + floor((len(signal) - nFft) / hop)`.
 * - Optional `WorkBudget` charging per stage / frame (**CWE-400 / CWE-407**).
 */

import { WorkBudget, assertWorkBudget } from "./budget.js";
import {
  PeaksError,
  SampleSequence,
  SequenceHeader,
  readDenseElement,
  safeFormatValue,
  validateSequenceHeader,
  validateSignedSafeInt,
} from "./error.js";

/** Maximum supported FFT/Bluestein convolution length (`2^20 = 1,048,576`). */
export const DSP_STFT_MAX_FFT_LEN = 1 << 20;

/** Maximum STFT input or output float buffer length (`2^24 = 16,777,216`). */
export const DSP_STFT_MAX_SAMPLES = 1 << 24;

/** Maximum STFT frames produced by a single `stft` call (`2^20 = 1,048,576`). */
export const DSP_STFT_MAX_FRAMES = 1 << 20;

/** Analysis window shapes for STFT processing matching `dsp_stft`. */
export enum WindowType {
  RECTANGULAR = "rectangular",
  HAMMING = "hamming",
  HANN = "hann",
  BLACKMAN = "blackman",
}

/** Validate that `window` is a known `WindowType` member. */
export function assertWindowType(window: unknown): WindowType {
  if (
    window !== WindowType.RECTANGULAR &&
    window !== WindowType.HAMMING &&
    window !== WindowType.HANN &&
    window !== WindowType.BLACKMAN
  ) {
    throw PeaksError.invalidParameter(
      "window",
      `expected WindowType, got ${safeFormatValue(window)}`,
    );
  }
  return window;
}

/** Build a symmetric analysis window of length `nFft`. */
export function buildWindow(
  window: WindowType,
  nFft: number,
  budget?: WorkBudget,
): Float64Array {
  const winType = assertWindowType(window);
  const nf = validateSignedSafeInt("n_fft", nFft);
  const checkedBudget = budget === undefined ? undefined : assertWorkBudget(budget);
  if (nf <= 0) {
    throw PeaksError.zeroDivision("buildWindow (n_fft == 0)");
  }
  if (nf > DSP_STFT_MAX_FFT_LEN) {
    throw PeaksError.limitExceeded(
      "DSP_STFT_MAX_FFT_LEN",
      nf,
      DSP_STFT_MAX_FFT_LEN,
    );
  }
  if (checkedBudget !== undefined) {
    checkedBudget.checkAvailable(nf);
  }
  if (nf === 1) {
    if (checkedBudget !== undefined) {
      checkedBudget.charge(1);
    }
    const single = new Float64Array(1);
    single[0] = 1.0;
    return single;
  }

  const out = new Float64Array(nf);
  if (winType === WindowType.RECTANGULAR) {
    for (let n = 0; n < nf; n++) {
      if (checkedBudget !== undefined) {
        checkedBudget.charge(1);
      }
      out[n] = 1.0;
    }
    return out;
  }

  const m = nf - 1;
  if (winType === WindowType.HAMMING) {
    const factor = (2.0 * Math.PI) / m;
    for (let n = 0; n < nf; n++) {
      if (checkedBudget !== undefined) {
        checkedBudget.charge(1);
      }
      out[n] = Math.max(0.0, 0.54 - 0.46 * Math.cos(factor * n));
    }
    return out;
  }
  if (winType === WindowType.HANN) {
    const factor = (2.0 * Math.PI) / m;
    for (let n = 0; n < nf; n++) {
      if (checkedBudget !== undefined) {
        checkedBudget.charge(1);
      }
      out[n] = Math.max(0.0, 0.5 * (1.0 - Math.cos(factor * n)));
    }
    return out;
  }

  const factor2 = (2.0 * Math.PI) / m;
  const factor4 = (4.0 * Math.PI) / m;
  for (let n = 0; n < nf; n++) {
    if (checkedBudget !== undefined) {
      checkedBudget.charge(1);
    }
    out[n] = Math.max(
      0.0,
      0.42 - 0.5 * Math.cos(factor2 * n) + 0.08 * Math.cos(factor4 * n),
    );
  }
  return out;
}

function bitLengthPos(n: number): number {
  let bits = 0;
  let x = n;
  for (let i = 0; i < 32 && x > 1; i++) {
    x >>= 1;
    bits += 1;
  }
  return bits;
}

function bitReversePerm(n: number): Int32Array {
  const bits = bitLengthPos(n);
  const perm = new Int32Array(n);
  for (let i = 0; i < n; i++) {
    let rev = 0;
    let x = i;
    for (let b = 0; b < bits; b++) {
      rev = (rev << 1) | (x & 1);
      x >>= 1;
    }
    perm[i] = rev;
  }
  return perm;
}

interface Radix2Stage {
  readonly size: number;
  readonly wrList: Float64Array;
  readonly wiList: Float64Array;
}

function buildRadix2Twiddles(n: number, inverse: boolean): Radix2Stage[] {
  const sign = inverse ? 1.0 : -1.0;
  const stages: Radix2Stage[] = [];
  for (let size = 2; size <= n; size <<= 1) {
    const half = size >> 1;
    const angleStep = sign * ((2.0 * Math.PI) / size);
    const wrList = new Float64Array(half);
    const wiList = new Float64Array(half);
    for (let k = 0; k < half; k++) {
      const angle = angleStep * k;
      wrList[k] = Math.cos(angle);
      wiList[k] = Math.sin(angle);
    }
    stages.push({ size, wrList, wiList });
  }
  return stages;
}

function radix2Inplace(
  re: Float64Array,
  im: Float64Array,
  inverse: boolean,
  perm?: Int32Array,
  stages?: readonly Radix2Stage[],
  budget?: WorkBudget,
): void {
  const n = re.length;
  if (n <= 1) {
    return;
  }
  const p = perm ?? bitReversePerm(n);
  for (let i = 0; i < n; i++) {
    const j = p[i];
    if (i < j) {
      const tmpRe = re[i];
      re[i] = re[j];
      re[j] = tmpRe;
      const tmpIm = im[i];
      im[i] = im[j];
      im[j] = tmpIm;
    }
  }

  const twStages = stages ?? buildRadix2Twiddles(n, inverse);
  for (let sIdx = 0; sIdx < twStages.length; sIdx++) {
    const { size, wrList, wiList } = twStages[sIdx];
    const half = size >> 1;
    if (budget !== undefined) {
      budget.charge(n);
    }
    for (let start = 0; start < n; start += size) {
      for (let k = 0; k < half; k++) {
        const evenIdx = start + k;
        const oddIdx = evenIdx + half;
        const wr = wrList[k];
        const wi = wiList[k];
        const oRe = re[oddIdx];
        const oIm = im[oddIdx];
        const tRe = wr * oRe - wi * oIm;
        const tIm = wr * oIm + wi * oRe;
        const eRe = re[evenIdx];
        const eIm = im[evenIdx];
        re[evenIdx] = eRe + tRe;
        im[evenIdx] = eIm + tIm;
        re[oddIdx] = eRe - tRe;
        im[oddIdx] = eIm - tIm;
      }
    }
  }

  if (inverse) {
    const invN = 1.0 / n;
    for (let i = 0; i < n; i++) {
      re[i] *= invN;
      im[i] *= invN;
    }
  }
}

function nextPowerOfTwo(x: number): number {
  if (x <= 1) {
    return 1;
  }
  let p = 1;
  for (let i = 0; i < 30 && p < x; i++) {
    p <<= 1;
  }
  return p;
}

interface BluesteinTables {
  readonly m: number;
  readonly chirpRe: Float64Array;
  readonly chirpIm: Float64Array;
  readonly bRe: Float64Array;
  readonly bIm: Float64Array;
  readonly perm: Int32Array;
  readonly fwdStages: readonly Radix2Stage[];
  readonly invStages: readonly Radix2Stage[];
}

function prepareBluesteinTables(n: number): BluesteinTables {
  const convLen = 2 * n - 1;
  const m = nextPowerOfTwo(convLen);
  if (m > DSP_STFT_MAX_FFT_LEN) {
    throw PeaksError.stftFailure(
      `Bluestein convolution length ${m} exceeds MAX_FFT_LEN (${DSP_STFT_MAX_FFT_LEN})`,
    );
  }

  const chirpRe = new Float64Array(n);
  const chirpIm = new Float64Array(n);
  const twoN = 2 * n;
  for (let k = 0; k < n; k++) {
    const rem = Number((BigInt(k) * BigInt(k)) % BigInt(twoN));
    const angle = (-Math.PI * rem) / n;
    chirpRe[k] = Math.cos(angle);
    chirpIm[k] = Math.sin(angle);
  }

  const bRe = new Float64Array(m);
  const bIm = new Float64Array(m);
  for (let k = 0; k < n; k++) {
    bRe[k] = chirpRe[k];
    bIm[k] = -chirpIm[k];
  }
  for (let k = 1; k < n; k++) {
    const idx = m - k;
    bRe[idx] = chirpRe[k];
    bIm[idx] = -chirpIm[k];
  }

  const perm = bitReversePerm(m);
  const fwdStages = buildRadix2Twiddles(m, false);
  const invStages = buildRadix2Twiddles(m, true);
  radix2Inplace(bRe, bIm, false, perm, fwdStages);
  return {
    m,
    chirpRe,
    chirpIm,
    bRe,
    bIm,
    perm,
    fwdStages,
    invStages,
  };
}

function bluesteinRealForward(
  frame: Float64Array,
  tables: BluesteinTables,
  budget?: WorkBudget,
): readonly [Float64Array, Float64Array] {
  const n = frame.length;
  const { m, chirpRe, chirpIm, bRe, bIm, perm, fwdStages, invStages } = tables;
  const aRe = new Float64Array(m);
  const aIm = new Float64Array(m);
  for (let k = 0; k < n; k++) {
    const x = frame[k];
    aRe[k] = x * chirpRe[k];
    aIm[k] = x * chirpIm[k];
  }

  radix2Inplace(aRe, aIm, false, perm, fwdStages, budget);
  const cRe = new Float64Array(m);
  const cIm = new Float64Array(m);
  for (let k = 0; k < m; k++) {
    const ar = aRe[k];
    const ai = aIm[k];
    const br = bRe[k];
    const bi = bIm[k];
    cRe[k] = ar * br - ai * bi;
    cIm[k] = ar * bi + ai * br;
  }
  radix2Inplace(cRe, cIm, true, perm, invStages, budget);

  const bins = (n >> 1) + 1;
  const outRe = new Float64Array(bins);
  const outIm = new Float64Array(bins);
  for (let k = 0; k < bins; k++) {
    const cr = chirpRe[k];
    const ci = chirpIm[k];
    const vr = cRe[k];
    const vi = cIm[k];
    outRe[k] = cr * vr - ci * vi;
    outIm[k] = cr * vi + ci * vr;
  }
  return [outRe, outIm] as const;
}

function validateStftSequenceHeader(
  signal: unknown,
  field: string,
  maxLen: number,
): SequenceHeader {
  try {
    return validateSequenceHeader(signal, field, maxLen);
  } catch (err) {
    if (err instanceof PeaksError) {
      throw PeaksError.stftFailure(err.message);
    }
    throw err;
  }
}

function copyFiniteFloat64Sequence(
  header: SequenceHeader,
  field: string,
  badValueMessage: string,
): Float64Array {
  const n = header.length;
  const buf = new Float64Array(n);
  if (header.kind === "array") {
    const arr = header.rawArray!;
    for (let i = 0; i < n; i++) {
      let raw: unknown;
      try {
        raw = readDenseElement(arr, i, field);
      } catch (err) {
        if (err instanceof PeaksError) {
          throw PeaksError.stftFailure(err.message);
        }
        throw err;
      }
      if (typeof raw !== "number" || !Number.isFinite(raw)) {
        throw PeaksError.stftFailure(badValueMessage);
      }
      buf[i] = raw;
    }
    return buf;
  }
  const view = header.typedView!;
  for (let i = 0; i < n; i++) {
    const raw = view[i];
    if (!Number.isFinite(raw)) {
      throw PeaksError.stftFailure(badValueMessage);
    }
    buf[i] = raw;
  }
  return buf;
}

/**
 * Compute forward real-input FFT returning `2 * (floor(N / 2) + 1)` packed
 * `[re[0], im[0], ...]` values. Supports both power-of-two and arbitrary
 * positive lengths via Bluestein's algorithm.
 */
export function rfftScalar(
  signal: SampleSequence,
  budget?: WorkBudget,
): Float64Array {
  const checkedBudget = budget === undefined ? undefined : assertWorkBudget(budget);
  const header = validateStftSequenceHeader(
    signal,
    "DSP_STFT_MAX_FFT_LEN",
    DSP_STFT_MAX_FFT_LEN,
  );
  const n = header.length;
  if (n === 0) {
    throw PeaksError.stftFailure("rfft input must be at least 1 sample");
  }

  const isPow2 = (n & (n - 1)) === 0;
  let minWork: number;
  if (n === 1) {
    minWork = 1;
  } else if (isPow2) {
    minWork = n * bitLengthPos(n);
  } else {
    const m = nextPowerOfTwo(2 * n - 1);
    if (m > DSP_STFT_MAX_FFT_LEN) {
      throw PeaksError.stftFailure(
        `Bluestein convolution length ${m} exceeds MAX_FFT_LEN (${DSP_STFT_MAX_FFT_LEN})`,
      );
    }
    minWork = 2 * m * bitLengthPos(m);
  }
  if (checkedBudget !== undefined) {
    checkedBudget.checkAvailable(minWork);
  }

  const buf = copyFiniteFloat64Sequence(
    header,
    "DSP_STFT_MAX_FFT_LEN",
    "rfft input contains non-numeric or non-finite value",
  );

  const bins = (n >> 1) + 1;
  if (n === 1) {
    if (checkedBudget !== undefined) {
      checkedBudget.charge(1);
    }
    const out = new Float64Array(2);
    out[0] = buf[0];
    out[1] = 0.0;
    return out;
  }

  if (isPow2) {
    const re = buf;
    const im = new Float64Array(n);
    radix2Inplace(re, im, false, undefined, undefined, checkedBudget);
    const out = new Float64Array(bins * 2);
    for (let k = 0; k < bins; k++) {
      if (!Number.isFinite(re[k]) || !Number.isFinite(im[k])) {
        throw PeaksError.stftFailure("FFT output overflowed to non-finite float");
      }
      out[2 * k] = re[k];
      out[2 * k + 1] = im[k];
    }
    return out;
  }

  const tables = prepareBluesteinTables(n);
  const [outRe, outIm] = bluesteinRealForward(buf, tables, checkedBudget);
  const out = new Float64Array(bins * 2);
  for (let k = 0; k < bins; k++) {
    if (!Number.isFinite(outRe[k]) || !Number.isFinite(outIm[k])) {
      throw PeaksError.stftFailure("Bluestein FFT output overflowed to non-finite float");
    }
    out[2 * k] = outRe[k];
    out[2 * k + 1] = outIm[k];
  }
  return out;
}

/**
 * Compute strict-mode STFT returning `numFrames * (floor(nFft / 2) + 1) * 2`
 * packed complex values.
 */
export function stft(
  signal: SampleSequence,
  nFft: number,
  hopLength: number,
  window: WindowType,
  budget?: WorkBudget,
): Float64Array {
  const checkedBudget = budget === undefined ? undefined : assertWorkBudget(budget);
  const winType = assertWindowType(window);
  const nf = validateSignedSafeInt("n_fft", nFft);
  const hop = validateSignedSafeInt("hop_length", hopLength);
  if (nf <= 0) {
    throw PeaksError.zeroDivision("stft (n_fft == 0)");
  }
  if (hop <= 0) {
    throw PeaksError.zeroDivision("stft (hop_length == 0)");
  }

  const header = validateStftSequenceHeader(
    signal,
    "DSP_STFT_MAX_SAMPLES",
    DSP_STFT_MAX_SAMPLES,
  );

  const n = header.length;
  if (n === 0) {
    throw PeaksError.stftFailure("STFT signal must be non-empty");
  }
  if (nf > DSP_STFT_MAX_FFT_LEN) {
    throw PeaksError.stftFailure(
      `n_fft ${nf} exceeds MAX_FFT_LEN ${DSP_STFT_MAX_FFT_LEN}`,
    );
  }
  if (n < nf) {
    throw PeaksError.stftFailure(
      `signal length ${n} < n_fft ${nf} (strict-mode framing)`,
    );
  }

  const numFrames = 1 + Math.floor((n - nf) / hop);
  if (numFrames > DSP_STFT_MAX_FRAMES) {
    throw PeaksError.stftFailure(
      `num_frames ${numFrames} exceeds MAX_FRAMES ${DSP_STFT_MAX_FRAMES}`,
    );
  }
  const bins = (nf >> 1) + 1;
  const outLen = numFrames * bins * 2;
  if (outLen > DSP_STFT_MAX_SAMPLES) {
    throw PeaksError.stftFailure(
      `output length ${outLen} exceeds MAX_SAMPLES ${DSP_STFT_MAX_SAMPLES}`,
    );
  }

  const isPow2 = (nf & (nf - 1)) === 0;
  let perFrameWork: number;
  if (nf === 1) {
    perFrameWork = 0;
  } else if (isPow2) {
    perFrameWork = nf === 2 ? 2 : nf * bitLengthPos(nf);
  } else {
    const m = nextPowerOfTwo(2 * nf - 1);
    if (m > DSP_STFT_MAX_FFT_LEN) {
      throw PeaksError.stftFailure(
        `Bluestein convolution length ${m} exceeds MAX_FFT_LEN (${DSP_STFT_MAX_FFT_LEN})`,
      );
    }
    perFrameWork = 2 * m * bitLengthPos(m);
  }
  const minWork = nf + numFrames * perFrameWork;
  if (checkedBudget !== undefined) {
    checkedBudget.checkAvailable(minWork);
  }

  const cleanSig = copyFiniteFloat64Sequence(
    header,
    "DSP_STFT_MAX_SAMPLES",
    "signal contains non-numeric or non-finite value",
  );

  const win = buildWindow(winType, nf, checkedBudget);
  const out = new Float64Array(outLen);

  // Fast closed-form path for N = 2 (radix-2 butterfly of size 2)
  if (nf === 2) {
    const w0 = win[0];
    const w1 = win[1];
    for (let m = 0; m < numFrames; m++) {
      if (checkedBudget !== undefined) {
        checkedBudget.charge(2);
      }
      const baseIn = m * hop;
      const x0 = cleanSig[baseIn] * w0;
      const x1 = cleanSig[baseIn + 1] * w1;
      const dc = x0 + x1;
      const nyq = x0 - x1;
      if (!Number.isFinite(dc) || !Number.isFinite(nyq)) {
        throw PeaksError.stftFailure("per-frame FFT output overflowed to non-finite float");
      }
      const baseOut = m * 4;
      out[baseOut] = dc;
      out[baseOut + 2] = nyq;
    }
    return out;
  }

  if (isPow2) {
    const perm = bitReversePerm(nf);
    const stages = buildRadix2Twiddles(nf, false);
    const re = new Float64Array(nf);
    const im = new Float64Array(nf);
    for (let m = 0; m < numFrames; m++) {
      const baseIn = m * hop;
      for (let k = 0; k < nf; k++) {
        re[k] = cleanSig[baseIn + k] * win[k];
        im[k] = 0.0;
      }
      radix2Inplace(re, im, false, perm, stages, checkedBudget);
      const baseOut = m * bins * 2;
      for (let k = 0; k < bins; k++) {
        const rk = re[k];
        const ik = im[k];
        if (!Number.isFinite(rk) || !Number.isFinite(ik)) {
          throw PeaksError.stftFailure("per-frame FFT output overflowed to non-finite float");
        }
        out[baseOut + 2 * k] = rk;
        out[baseOut + 2 * k + 1] = ik;
      }
    }
    return out;
  }

  const tables = prepareBluesteinTables(nf);
  const windowed = new Float64Array(nf);
  for (let m = 0; m < numFrames; m++) {
    const baseIn = m * hop;
    for (let k = 0; k < nf; k++) {
      windowed[k] = cleanSig[baseIn + k] * win[k];
    }
    const [outRe, outIm] = bluesteinRealForward(windowed, tables, checkedBudget);
    const baseOut = m * bins * 2;
    for (let k = 0; k < bins; k++) {
      const rk = outRe[k];
      const ik = outIm[k];
      if (!Number.isFinite(rk) || !Number.isFinite(ik)) {
        throw PeaksError.stftFailure("per-frame FFT output overflowed to non-finite float");
      }
      out[baseOut + 2 * k] = rk;
      out[baseOut + 2 * k + 1] = ik;
    }
  }
  return out;
}
