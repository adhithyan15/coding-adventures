/**
 * Self-contained iterative radix-2 real-input FFT/IFFT for
 * `@coding-adventures/audio-spectral-editor` (`AUD04`).
 *
 * Uses bit-reversal permutation and iterative Cooley-Tukey butterfly stages
 * over `Float64Array` buffers with zero recursion (**CWE-674**) and explicit
 * `WorkBudget` charging per butterfly stage (**CWE-400 / CWE-407**).
 */

import {
  MAX_FFT_SIZE,
  SpectralEditorError,
  WorkBudget,
  assertWorkBudget,
  validateSequenceBounds,
  validateSignedSafeInt,
} from "./error.js";

const hasOwn = Object.prototype.hasOwnProperty;

function bitLength(n: number): number {
  let bits = 0;
  let x = n;
  while (x > 1) {
    x >>= 1;
    bits += 1;
  }
  return bits;
}

function bitReversePerm(n: number): Int32Array {
  const bits = bitLength(n);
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

function radix2Inplace(
  re: Float64Array,
  im: Float64Array,
  inverse: boolean,
  budget?: WorkBudget,
): void {
  const n = re.length;
  if (n <= 1) return;

  const perm = bitReversePerm(n);
  for (let i = 0; i < n; i++) {
    const j = perm[i];
    if (i < j) {
      const tmpRe = re[i];
      re[i] = re[j];
      re[j] = tmpRe;
      const tmpIm = im[i];
      im[i] = im[j];
      im[j] = tmpIm;
    }
  }

  const sign = inverse ? 1.0 : -1.0;
  for (let size = 2; size <= n; size <<= 1) {
    const half = size >> 1;
    const angleStep = sign * ((2.0 * Math.PI) / size);
    const wStepRe = Math.cos(angleStep);
    const wStepIm = Math.sin(angleStep);
    if (budget !== undefined) {
      budget.charge(n);
    }
    for (let start = 0; start < n; start += size) {
      let wRe = 1.0;
      let wIm = 0.0;
      for (let k = 0; k < half; k++) {
        const evenIdx = start + k;
        const oddIdx = evenIdx + half;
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
        const nextWRe = wRe * wStepRe - wIm * wStepIm;
        wIm = wRe * wStepIm + wIm * wStepRe;
        wRe = nextWRe;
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

/**
 * Compute forward real-input FFT returning a `Float64Array` of length
 * `2 * (N / 2 + 1)` packed as `[re[0], im[0], ..., re[N/2], im[N/2]]`.
 */
export function rfftScalar(
  signal: Float64Array | readonly number[],
  budget?: WorkBudget,
): Float64Array {
  const checkedBudget = budget === undefined ? undefined : assertWorkBudget(budget);
  const seq = validateSequenceBounds(signal, "signal", MAX_FFT_SIZE, "MAX_FFT_SIZE");
  const n = seq.length;
  if (n < 2 || n > MAX_FFT_SIZE || (n & (n - 1)) !== 0) {
    throw SpectralEditorError.invalidParameter(
      "fft_size",
      `rfft length ${n} must be a power of two in [2, ${MAX_FFT_SIZE}]`,
    );
  }
  const re = new Float64Array(n);
  const im = new Float64Array(n);
  for (let i = 0; i < n; i++) {
    if (!(seq instanceof Float64Array) && !hasOwn.call(seq, i)) {
      throw SpectralEditorError.shapeMismatch(`signal sparse array hole at index ${i}`);
    }
    const v = seq[i];
    if (typeof v !== "number" || !Number.isFinite(v)) {
      throw SpectralEditorError.nonFiniteInput("signal");
    }
    re[i] = v;
  }
  radix2Inplace(re, im, false, checkedBudget);
  const bins = (n >> 1) + 1;
  const out = new Float64Array(bins * 2);
  for (let k = 0; k < bins; k++) {
    out[2 * k] = re[k];
    out[2 * k + 1] = im[k];
  }
  return out;
}

/**
 * Compute inverse real-input FFT from `2 * (N / 2 + 1)` half-spectrum bins,
 * restoring conjugate symmetry and scaling by `1 / N`.
 */
export function irfftScalar(
  halfSpectrum: Float64Array | readonly number[],
  outputLength: number,
  budget?: WorkBudget,
): Float64Array {
  const checkedBudget = budget === undefined ? undefined : assertWorkBudget(budget);
  const n = validateSignedSafeInt("output_length", outputLength);
  if (n < 2 || n > MAX_FFT_SIZE || (n & (n - 1)) !== 0) {
    throw SpectralEditorError.invalidParameter(
      "fft_size",
      `irfft length ${n} must be a power of two in [2, ${MAX_FFT_SIZE}]`,
    );
  }
  const bins = (n >> 1) + 1;
  const expectedLen = bins * 2;
  const seq = validateSequenceBounds(
    halfSpectrum,
    "half_spectrum",
    expectedLen,
    "MAX_FFT_SIZE",
  );
  if (seq.length !== expectedLen) {
    throw SpectralEditorError.shapeMismatch(
      `irfft half_spectrum length ${seq.length} !== ${expectedLen}`,
    );
  }
  const re = new Float64Array(n);
  const im = new Float64Array(n);
  for (let k = 0; k < bins; k++) {
    const idxRe = 2 * k;
    const idxIm = idxRe + 1;
    if (!(seq instanceof Float64Array) && (!hasOwn.call(seq, idxRe) || !hasOwn.call(seq, idxIm))) {
      throw SpectralEditorError.shapeMismatch(`half_spectrum sparse hole at bin ${k}`);
    }
    const rk = seq[idxRe];
    const ik = seq[idxIm];
    if (
      typeof rk !== "number" ||
      typeof ik !== "number" ||
      !Number.isFinite(rk) ||
      !Number.isFinite(ik)
    ) {
      throw SpectralEditorError.nonFiniteOutput();
    }
    re[k] = rk;
    im[k] = ik;
  }
  for (let k = 1; k < n >> 1; k++) {
    const dst = n - k;
    re[dst] = re[k];
    im[dst] = -im[k];
  }
  radix2Inplace(re, im, true, checkedBudget);
  return re;
}
