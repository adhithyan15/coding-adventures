package dspdct

import (
	"math"
)

// DCT computes the forward 1-D Discrete Cosine Transform of a length-N real
// signal for any DctType (I-IV) and DctNorm (None or Ortho).
//
//   - DctTypeI requires N >= 2 (since the transform angles divide by N - 1).
//   - DctTypeII, DctTypeIII, and DctTypeIV accept any N >= 1.
func DCT(signal []float32, dctType DctType, norm DctNorm) ([]float32, error) {
	if err := validate1DInputs(signal, dctType, norm); err != nil {
		return nil, err
	}
	n := len(signal)
	var out []float32
	var err error
	switch dctType {
	case DctTypeI:
		out, err = dctIViaFFT(signal, n, norm)
	case DctTypeII:
		out, err = dctIIViaFFT(signal, n, norm)
	case DctTypeIII:
		out, err = dctIIIFull(signal, n, norm)
	case DctTypeIV:
		out, err = dctIVViaFFT(signal, n, norm)
	}
	if err != nil {
		return nil, err
	}
	if err := sanitizeSlice(out); err != nil {
		return nil, err
	}
	return out, nil
}

// IDCT computes the inverse 1-D Discrete Cosine Transform of a length-N real
// coefficient slice.
//
// Standard inverse pairings matching scipy.fft and rust/dsp-dct:
//   - DCT-II forward -> IDCT(..., DctTypeIII, norm)
//   - DCT-III forward -> IDCT(..., DctTypeII, norm) (under Ortho)
//   - DCT-I forward -> IDCT(..., DctTypeI, norm)
//   - DCT-IV forward -> IDCT(..., DctTypeIV, norm)
func IDCT(coeffs []float32, dctType DctType, norm DctNorm) ([]float32, error) {
	if err := validate1DInputs(coeffs, dctType, norm); err != nil {
		return nil, err
	}
	n := len(coeffs)
	var out []float32
	var err error
	switch dctType {
	case DctTypeI:
		out, err = idctI(coeffs, n, norm)
	case DctTypeII:
		out, err = dctIIViaFFT(coeffs, n, norm)
	case DctTypeIII:
		out, err = idctIII(coeffs, n, norm)
	case DctTypeIV:
		out, err = idctIV(coeffs, n, norm)
	}
	if err != nil {
		return nil, err
	}
	if err := sanitizeSlice(out); err != nil {
		return nil, err
	}
	return out, nil
}

func validate1DInputs(buf []float32, dctType DctType, norm DctNorm) error {
	if len(buf) == 0 {
		return errEmpty()
	}
	if len(buf) > MaxDCTLen || len(buf) > MaxSamples {
		return errInvalidf("input length %d exceeds MaxDCTLen (%d)", len(buf), MaxDCTLen)
	}
	if !dctType.Valid() {
		return errInvalidf("invalid DCT type %d; expected 1..4", dctType)
	}
	if !norm.Valid() {
		return errInvalidf("invalid DCT norm %d; expected 0 (none) or 1 (ortho)", norm)
	}
	if dctType == DctTypeI && len(buf) < 2 {
		return errInvalidf("DCT-I requires length >= 2; got %d", len(buf))
	}
	return validateFinite(buf)
}

// ---------------------------------------------------------------------------
// DCT-I via symmetric length-2(N-1) FFT
// ---------------------------------------------------------------------------

// dctIViaFFT computes DCT-I for N >= 2 in O(N log N) time.
//
// Unnormalized (scipy norm=None):
//
//	X[k] = x[0] + (-1)^k * x[N-1] + 2 * sum_{n=1..N-2} x[n] * cos(pi*n*k/(N-1))
//
// Orthonormal (scipy norm='ortho'):
//
//	X[k] = sqrt(2/(N-1)) * c_k * sum_{n=0..N-1} c_n * x[n] * cos(pi*n*k/(N-1))
//
// where c_j = 1/sqrt(2) at endpoints j in {0, N-1} and 1 otherwise.
// Under Ortho we pre-scale inputs by contractive factors <= 1.0 before the FFT
// so large finite inputs (e.g. 2e38) do not spuriously overflow.
func dctIViaFFT(signal []float32, n int, norm DctNorm) ([]float32, error) {
	m := 2 * (n - 1)
	if m > maxInternalFFTLen {
		return nil, errFFTf("DCT-I FFT length %d exceeds MaxDCTLen (%d)", m, maxInternalFFTLen)
	}
	if !isPowerOfTwo(m) {
		if _, err := checkBluesteinConvLen(m); err != nil {
			return nil, err
		}
	}

	packedLen, ok := checkedMul(m, 2)
	if !ok {
		return nil, errInvalid("DCT-I buffer length overflow")
	}
	packed := make([]float32, packedLen)

	if norm == DctNormOrtho {
		endScale := float32(1.0 / math.Sqrt(float64(n-1)))
		midScale := float32(1.0 / math.Sqrt(2.0*float64(n-1)))
		packed[0] = signal[0] * endScale
		packed[2*(n-1)] = signal[n-1] * endScale
		for i := 1; i < n-1; i++ {
			v := signal[i] * midScale
			packed[2*i] = v
			packed[2*(m-i)] = v
		}
	} else {
		packed[0] = signal[0]
		packed[2*(n-1)] = signal[n-1]
		for i := 1; i < n-1; i++ {
			v := signal[i]
			packed[2*i] = v
			packed[2*(m-i)] = v
		}
	}

	spec, err := fftComplex(packed, false)
	if err != nil {
		return nil, err
	}

	out := make([]float32, n)
	if norm == DctNormOrtho {
		invSqrt2 := float32(1.0 / math.Sqrt2)
		out[0] = spec[0] * invSqrt2
		out[n-1] = spec[2*(n-1)] * invSqrt2
		for k := 1; k < n-1; k++ {
			out[k] = spec[2*k]
		}
	} else {
		for k := 0; k < n; k++ {
			out[k] = spec[2*k]
		}
	}
	return out, nil
}

func idctI(coeffs []float32, n int, norm DctNorm) ([]float32, error) {
	if norm == DctNormOrtho {
		// Orthonormal DCT-I is symmetric and self-inverse.
		return dctIViaFFT(coeffs, n, DctNormOrtho)
	}
	out, err := dctIViaFFT(coeffs, n, DctNormNone)
	if err != nil {
		return nil, err
	}
	scale := float32(1.0 / float64(2*(n-1)))
	for i := range out {
		out[i] *= scale
	}
	return out, nil
}

// ---------------------------------------------------------------------------
// DCT-II via Makhoul reduction
// ---------------------------------------------------------------------------

// dctIIViaFFT computes DCT-II in O(N log N) time using Makhoul's pre-shuffle.
//
//  1. Pre-shuffle: y[m] = x[2m] (m < ceil(N/2)), y[N-1-m] = x[2m+1] (m < floor(N/2)).
//  2. Y = FFT(y) of length N.
//  3. X[k] = scale[k] * (Y_re[k]*cos(pi*k/(2N)) + Y_im[k]*sin(pi*k/(2N)))
//     where scale = (2, 2) for None and (1/sqrt(N), sqrt(2/N)) for Ortho.
func dctIIViaFFT(signal []float32, n int, norm DctNorm) ([]float32, error) {
	if !isPowerOfTwo(n) {
		if _, err := checkBluesteinConvLen(n); err != nil {
			return nil, err
		}
	}
	interleavedLen, ok := checkedMul(n, 2)
	if !ok {
		return nil, errInvalid("interleaved buffer length overflow")
	}

	halfEven := (n + 1) / 2
	halfOdd := n / 2
	packed := make([]float32, interleavedLen)
	for m := 0; m < halfEven; m++ {
		packed[2*m] = signal[2*m]
	}
	for m := 0; m < halfOdd; m++ {
		packed[2*(n-1-m)] = signal[2*m+1]
	}

	spectrum, err := fftComplex(packed, false)
	if err != nil {
		return nil, err
	}

	nF := float64(n)
	var s0, sk float32
	if norm == DctNormOrtho {
		s0 = float32(1.0 / math.Sqrt(nF))
		sk = float32(math.Sqrt(2.0 / nF))
	} else {
		s0 = 2.0
		sk = 2.0
	}

	twoN := 2.0 * nF
	out := make([]float32, n)
	for k := 0; k < n; k++ {
		theta := math.Pi * float64(k) / twoN
		sinT, cosT := math.Sincos(theta)
		yRe := spectrum[2*k]
		yIm := spectrum[2*k+1]
		scale := sk
		if k == 0 {
			scale = s0
		}
		out[k] = scale * (yRe*float32(cosT) + yIm*float32(sinT))
	}
	return out, nil
}

// ---------------------------------------------------------------------------
// DCT-III via inverse Makhoul reduction
// ---------------------------------------------------------------------------

// dctIIIViaFFT computes the unnormalized DCT-III sum in O(N log N) time:
//
//	X[k] = x[0] + 2 * sum_{n=1..N-1} x[n] * cos(pi*n*(2k+1)/(2N))
func dctIIIViaFFT(coeffs []float32, n int) ([]float32, error) {
	if n == 1 {
		return []float32{coeffs[0]}, nil
	}
	if !isPowerOfTwo(n) {
		if _, err := checkBluesteinConvLen(n); err != nil {
			return nil, err
		}
	}
	interleavedLen, ok := checkedMul(n, 2)
	if !ok {
		return nil, errInvalid("interleaved buffer length overflow")
	}

	interleaved := make([]float32, interleavedLen)
	interleaved[0] = coeffs[0]
	interleaved[1] = 0

	twoN := 2.0 * float64(n)
	for k := 1; k < n; k++ {
		theta := math.Pi * float64(k) / twoN
		sinT, cosT := math.Sincos(theta)
		cosF := float32(cosT)
		sinF := float32(sinT)
		reK := coeffs[k]
		imK := -coeffs[n-k]
		interleaved[2*k] = reK*cosF - imK*sinF
		interleaved[2*k+1] = reK*sinF + imK*cosF
	}

	y, err := fftComplex(interleaved, true)
	if err != nil {
		return nil, err
	}

	nF := float32(n)
	out := make([]float32, n)
	halfEven := (n + 1) / 2
	halfOdd := n / 2
	for m := 0; m < halfEven; m++ {
		out[2*m] = y[2*m] * nF
	}
	for m := 0; m < halfOdd; m++ {
		out[2*m+1] = y[2*(n-1-m)] * nF
	}
	return out, nil
}

func dctIIIFull(signal []float32, n int, norm DctNorm) ([]float32, error) {
	if norm == DctNormOrtho {
		// Orthonormal DCT-III is (C_II^ortho)^T: pre-scale x[0] by 1/sqrt(N)
		// and x[n>=1] by 1/sqrt(2N) before dctIIIViaFFT, matching
		// scipy.fft.dct(type=3, norm='ortho').
		return idctIII(signal, n, DctNormOrtho)
	}
	return dctIIIViaFFT(signal, n)
}

func idctIII(coeffs []float32, n int, norm DctNorm) ([]float32, error) {
	if norm == DctNormOrtho {
		nF := float64(n)
		s0 := float32(1.0 / math.Sqrt(nF))
		sk := float32(1.0 / math.Sqrt(2.0*nF))
		pre := make([]float32, n)
		pre[0] = coeffs[0] * s0
		for i := 1; i < n; i++ {
			pre[i] = coeffs[i] * sk
		}
		return dctIIIViaFFT(pre, n)
	}
	out, err := dctIIIViaFFT(coeffs, n)
	if err != nil {
		return nil, err
	}
	scale := float32(1.0 / (2.0 * float64(n)))
	for i := range out {
		out[i] *= scale
	}
	return out, nil
}

// ---------------------------------------------------------------------------
// DCT-IV via length-2N odd-frequency FFT
// ---------------------------------------------------------------------------

// dctIVViaFFT computes DCT-IV in O(N log N) time for all N >= 1:
//
//   - None:  X[k] = 2 * sum_{n=0..N-1} x[n] * cos(pi*(2k+1)*(2n+1)/(4N))
//   - Ortho: X[k] = sqrt(2/N) * sum_{n=0..N-1} x[n] * cos(pi*(2k+1)*(2n+1)/(4N))
//
// Reduction: pre-modulate u[n] = x[n] * exp(-i*pi*n/(2N)) (zero-padded to 2N),
// compute U = FFT_{2N}(u), then take scale * Re(U[k] * exp(-i*pi*(2k+1)/(4N))).
func dctIVViaFFT(signal []float32, n int, norm DctNorm) ([]float32, error) {
	if n == 1 {
		if norm == DctNormOrtho {
			// sqrt(2/1) * cos(pi/4) == 1.0 identically.
			return []float32{signal[0]}, nil
		}
		// 2 * cos(pi/4) == sqrt(2).
		return []float32{signal[0] * float32(math.Sqrt2)}, nil
	}

	m, ok := checkedMul(n, 2)
	if !ok || m > maxInternalFFTLen {
		return nil, errFFTf("DCT-IV FFT length exceeds MaxDCTLen (%d)", maxInternalFFTLen)
	}
	if !isPowerOfTwo(m) {
		if _, err := checkBluesteinConvLen(m); err != nil {
			return nil, err
		}
	}
	packedLen, ok := checkedMul(m, 2)
	if !ok {
		return nil, errInvalid("DCT-IV buffer length overflow")
	}

	nF := float64(n)
	preScale := float32(1.0)
	postScale := float32(2.0)
	if norm == DctNormOrtho {
		// Contractive pre-scale sqrt(2/N) <= 1.0 for N >= 2 avoids spurious
		// overflow on large finite inputs.
		preScale = float32(math.Sqrt(2.0 / nF))
		postScale = 1.0
	}

	twoN := 2.0 * nF
	packed := make([]float32, packedLen)
	for i := 0; i < n; i++ {
		theta := -math.Pi * float64(i) / twoN
		sinT, cosT := math.Sincos(theta)
		v := signal[i] * preScale
		packed[2*i] = v * float32(cosT)
		packed[2*i+1] = v * float32(sinT)
	}

	spec, err := fftComplex(packed, false)
	if err != nil {
		return nil, err
	}

	fourN := 4.0 * nF
	out := make([]float32, n)
	for k := 0; k < n; k++ {
		theta := -math.Pi * float64(2*k+1) / fourN
		sinT, cosT := math.Sincos(theta)
		uRe := spec[2*k]
		uIm := spec[2*k+1]
		// Re((uRe + i*uIm) * (cosT + i*sinT)) = uRe*cosT - uIm*sinT.
		out[k] = postScale * (uRe*float32(cosT) - uIm*float32(sinT))
	}
	return out, nil
}

func idctIV(coeffs []float32, n int, norm DctNorm) ([]float32, error) {
	if norm == DctNormOrtho {
		// Orthonormal DCT-IV is symmetric and self-inverse.
		return dctIVViaFFT(coeffs, n, DctNormOrtho)
	}
	out, err := dctIVViaFFT(coeffs, n, DctNormNone)
	if err != nil {
		return nil, err
	}
	scale := float32(1.0 / (2.0 * float64(n)))
	for i := range out {
		out[i] *= scale
	}
	return out, nil
}
