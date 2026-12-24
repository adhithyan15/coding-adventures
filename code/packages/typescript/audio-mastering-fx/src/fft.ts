/**
 * Self-contained iterative radix-2 real-input FFT / IFFT on `Float64Array`
 * (`AUD05`).
 *
 * ## Literate Design
 *
 * All spectral processing (`MatchEq`, `LinearPhaseEq`, `ConvolutionReverb`)
 * uses this self-contained iterative Cooley-Tukey radix-2 butterfly transform
 * so `@coding-adventures/audio-mastering-fx` has zero runtime dependencies and
 * zero recursion (**CWE-674**):
 *
 * 1. **Bit-Reversal Permutation**: Iteratively reverses the `log2(N)` index
 *    bits in-place before running the butterfly sweep.
 * 2. **Iterative Butterfly Stages**: Sweeps `size = 2, 4, ..., N`, charging
 *    `WorkBudget` with `N` units per stage (**CWE-400**).
 * 3. **Real-Input Packing**: `rfftScalar` returns `[re[0], im[0], ..., re[N/2], im[N/2]]`
 *    of length `2 * (N / 2 + 1)`. `irfftScalar` reconstructs conjugate symmetry
 *    `X[N - k] = conj(X[k])` for `1 <= k < N / 2`, runs the inverse butterfly,
 *    and scales by `1 / N`.
 */

import {
  MAX_FFT_SIZE,
  MasteringError,
  ReadonlyAudioChannel,
  WorkBudget,
  assertWorkBudget,
  isPlainArray,
  isRealFloat64Array,
  safeFormatValue,
  validateFinite,
  validateSignedSafeInt,
} from "./error.js";

const hasOwn = Object.prototype.hasOwnProperty;

/** Compute `log2(n)` for a positive power-of-two integer `n < 2**31`. */
export function bitLengthPowerOfTwo(n: number): number {
  const val = validateSignedSafeInt("n", n);
  if (val < 1 || val >= 0x8000_0000) {
    throw MasteringError.outOfRange(
      "n",
      `must be a positive power of two < 2**31, got ${val}`,
    );
  }
  if ((val & (val - 1)) !== 0) {
    throw MasteringError.outOfRange(
      "n",
      `must be a power of two, got ${val}`,
    );
  }
  let bits = 0;
  let x = val;
  while (x > 1) {
    x = x / 2;
    bits += 1;
  }
  return bits;
}

function bitReversePerm(n: number): Int32Array {
  const bits = bitLengthPowerOfTwo(n);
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

function validateReadonlyFftSeq(
  seq: unknown,
  field: string,
): Float64Array | readonly number[] {
  if (isRealFloat64Array(seq)) {
    return seq;
  }
  if (isPlainArray(seq)) {
    return seq as readonly number[];
  }
  throw MasteringError.shapeMismatch(
    `${field} must be a Float64Array or Array, got ${safeFormatValue(seq)}`,
  );
}

/**
 * Compute forward real-input radix-2 FFT returning `2 * (N / 2 + 1)` floats
 * packed as `[re0, im0, re1, im1, ...]` in a `Float64Array`.
 */
export function rfftScalar(
  signal: ReadonlyAudioChannel,
  budget?: WorkBudget,
): Float64Array {
  const checkedBudget =
    budget === undefined ? undefined : assertWorkBudget(budget);
  const seq = validateReadonlyFftSeq(signal, "signal");
  const n = seq.length;
  if (n < 2 || n > MAX_FFT_SIZE || (n & (n - 1)) !== 0) {
    throw MasteringError.outOfRange(
      "fft_size",
      `rfft length ${n} must be power of two in [2, ${MAX_FFT_SIZE}]`,
    );
  }
  if (checkedBudget !== undefined) {
    const logN = bitLengthPowerOfTwo(n);
    const totalNeeded = n + n * logN;
    if (totalNeeded > checkedBudget.remaining()) {
      checkedBudget.failExhausted(totalNeeded);
    }
    checkedBudget.charge(n);
  }
  const re = new Float64Array(n);
  const im = new Float64Array(n);
  if (isRealFloat64Array(seq)) {
    for (let i = 0; i < n; i++) {
      re[i] = validateFinite("signal", seq[i]);
    }
  } else {
    for (let i = 0; i < n; i++) {
      if (!hasOwn.call(seq, i)) {
        throw MasteringError.nonFiniteInput("signal");
      }
      re[i] = validateFinite("signal", seq[i]);
    }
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
 * Compute inverse real-input radix-2 FFT from `2 * (N / 2 + 1)` packed
 * half-spectrum coefficients, returning a `Float64Array` of length `outputLength`.
 */
export function irfftScalar(
  halfSpectrum: ReadonlyAudioChannel,
  outputLength: number,
  budget?: WorkBudget,
): Float64Array {
  const checkedBudget =
    budget === undefined ? undefined : assertWorkBudget(budget);
  const n = validateSignedSafeInt("outputLength", outputLength);
  if (n < 2 || n > MAX_FFT_SIZE || (n & (n - 1)) !== 0) {
    throw MasteringError.outOfRange(
      "fft_size",
      `irfft length ${n} must be power of two in [2, ${MAX_FFT_SIZE}]`,
    );
  }
  const seq = validateReadonlyFftSeq(halfSpectrum, "halfSpectrum");
  const bins = (n >> 1) + 1;
  if (seq.length !== bins * 2) {
    throw MasteringError.shapeMismatch(
      `irfft halfSpectrum length ${seq.length} != ${bins * 2}`,
    );
  }
  if (checkedBudget !== undefined) {
    const logN = bitLengthPowerOfTwo(n);
    const totalNeeded = bins * 2 + n * logN;
    if (totalNeeded > checkedBudget.remaining()) {
      checkedBudget.failExhausted(totalNeeded);
    }
    checkedBudget.charge(bins * 2);
  }
  const re = new Float64Array(n);
  const im = new Float64Array(n);
  const realF64 = isRealFloat64Array(seq);
  for (let k = 0; k < bins; k++) {
    const idxRe = 2 * k;
    const idxIm = idxRe + 1;
    if (!realF64 && (!hasOwn.call(seq, idxRe) || !hasOwn.call(seq, idxIm))) {
      throw MasteringError.nonFiniteInput("halfSpectrum");
    }
    re[k] = validateFinite("halfSpectrum", seq[idxRe]);
    im[k] = validateFinite("halfSpectrum", seq[idxIm]);
  }
  const half = n >> 1;
  for (let k = 1; k < half; k++) {
    const dst = n - k;
    re[dst] = re[k];
    im[dst] = -im[k];
  }
  radix2Inplace(re, im, true, checkedBudget);
  return re;
}
