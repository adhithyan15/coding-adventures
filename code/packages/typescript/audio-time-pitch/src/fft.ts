/**
 * @module fft
 *
 * Self-contained iterative radix-2 real-input FFT/IFFT on `Float64Array`
 * (zero external dependencies, zero recursion per **CWE-674**).
 *
 * Uses Cooley-Tukey decimation-in-time with conjugate-symmetric half-spectrum
 * layout `[re_0, im_0, ..., re_{N/2}, im_{N/2}]` matching `dsp-fft` and the
 * Python `AUD02` sibling implementation, charging `WorkBudget` per butterfly pass.
 */

import {
  MAX_FRAME_SIZE,
  TimePitchError,
  WorkBudget,
  assertAudioSequence,
  assertWorkBudget,
} from "./error.js";

/**
 * In-place iterative Cooley-Tukey radix-2 complex FFT/IFFT on power-of-two
 * `Float64Array` buffers `re` and `im`.
 */
function radix2Inplace(
  re: Float64Array,
  im: Float64Array,
  inverse: boolean,
  budget?: WorkBudget,
): void {
  const n = re.length;
  if (n <= 1) {
    return;
  }

  // Iterative bit-reversal permutation (`O(N)` swaps, `O(1)` auxiliary space).
  let j = 0;
  for (let i = 1; i < n; i++) {
    let bit = n >> 1;
    while ((j & bit) !== 0) {
      j ^= bit;
      bit >>= 1;
    }
    j ^= bit;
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
  let size = 2;
  while (size <= n) {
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

/**
 * Compute forward real-input FFT returning `2 * (N / 2 + 1)` interleaved
 * `(re, im)` floats in a `Float64Array`.
 */
export function rfftScalar(
  signal: Float64Array | readonly number[],
  budget?: WorkBudget,
): Float64Array {
  if (budget !== undefined) {
    assertWorkBudget(budget);
  }
  const seq = assertAudioSequence(signal, 1);
  const n = seq.length;
  if (n < 2 || n > MAX_FRAME_SIZE || (n & (n - 1)) !== 0) {
    throw TimePitchError.dspBackendError(
      `rfft length ${n} must be power of two in [2, ${MAX_FRAME_SIZE}]`,
    );
  }
  const bins = (n >> 1) + 1;
  if (budget !== undefined) {
    budget.charge(n);
  }
  const re = new Float64Array(n);
  const im = new Float64Array(n);
  const isArr = Array.isArray(seq);
  for (let i = 0; i < n; i++) {
    if (isArr && !Object.prototype.hasOwnProperty.call(seq, i)) {
      throw TimePitchError.dspBackendError("non-finite rfft input");
    }
    const x = seq[i];
    if (typeof x !== "number" || !Number.isFinite(x)) {
      throw TimePitchError.dspBackendError("non-finite rfft input");
    }
    re[i] = x;
  }
  radix2Inplace(re, im, false, budget);
  const out = new Float64Array(bins * 2);
  for (let k = 0; k < bins; k++) {
    out[2 * k] = re[k];
    out[2 * k + 1] = im[k];
  }
  return out;
}

/**
 * Compute inverse real-input FFT from a `2 * (N / 2 + 1)` half-spectrum,
 * returning `outputLength` real samples in a `Float64Array`.
 */
export function irfftScalar(
  halfSpectrum: Float64Array | readonly number[],
  outputLength: number,
  budget?: WorkBudget,
): Float64Array {
  if (budget !== undefined) {
    assertWorkBudget(budget);
  }
  const seq = assertAudioSequence(halfSpectrum, 1);
  const n = outputLength;
  if (
    typeof n !== "number" ||
    !Number.isSafeInteger(n) ||
    n < 2 ||
    n > MAX_FRAME_SIZE ||
    (n & (n - 1)) !== 0
  ) {
    throw TimePitchError.dspBackendError(
      `irfft length ${String(n)} must be power of two in [2, ${MAX_FRAME_SIZE}]`,
    );
  }
  const bins = (n >> 1) + 1;
  if (seq.length !== bins * 2) {
    throw TimePitchError.dspBackendError(
      `irfft halfSpectrum length ${seq.length} != ${bins * 2}`,
    );
  }
  if (budget !== undefined) {
    budget.charge(n);
  }
  const re = new Float64Array(n);
  const im = new Float64Array(n);
  const isArr = Array.isArray(seq);
  for (let k = 0; k < bins; k++) {
    const even = 2 * k;
    const odd = even + 1;
    if (
      isArr &&
      (!Object.prototype.hasOwnProperty.call(seq, even) ||
        !Object.prototype.hasOwnProperty.call(seq, odd))
    ) {
      throw TimePitchError.dspBackendError("non-finite irfft input");
    }
    const rk = seq[even];
    const ik = seq[odd];
    if (
      typeof rk !== "number" ||
      typeof ik !== "number" ||
      !Number.isFinite(rk) ||
      !Number.isFinite(ik)
    ) {
      throw TimePitchError.dspBackendError("non-finite irfft input");
    }
    re[k] = rk;
    im[k] = ik;
  }
  const half = n >> 1;
  for (let k = 1; k < half; k++) {
    const dst = n - k;
    re[dst] = re[k];
    im[dst] = -im[k];
  }
  radix2Inplace(re, im, true, budget);
  return re;
}
