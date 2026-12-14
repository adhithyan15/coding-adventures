package dspstft

import (
	"math"
	"math/bits"
)

// isPowerOfTwo reports whether n is a positive power of two.
func isPowerOfTwo(n int) bool {
	return n > 0 && (n&(n-1)) == 0
}

// fftScalar computes an in-place-style iterative decimation-in-time radix-2
// FFT (forward if forward == true, inverse with 1/N backward scaling otherwise)
// over an interleaved [re, im, ...] float32 slice of length 2*N where N is a
// power of two.
func fftScalar(interleaved []float32, forward bool) ([]float32, error) {
	if len(interleaved)%2 != 0 {
		return nil, newStftError(ErrKindFFT, "interleaved FFT buffer must have even length")
	}
	if len(interleaved) > MaxSamples {
		return nil, newStftError(ErrKindFFT, "interleaved FFT buffer exceeds MaxSamples")
	}
	n := len(interleaved) / 2
	if n == 0 || !isPowerOfTwo(n) {
		return nil, newStftError(ErrKindFFT, "radix-2 FFT length must be a positive power of two")
	}
	if n > MaxFFTLen {
		return nil, newStftError(ErrKindFFT, "FFT length exceeds MaxFFTLen")
	}
	for _, x := range interleaved {
		if !isFinite32(x) {
			return nil, newStftError(ErrKindFFT, "FFT input contains non-finite float")
		}
	}

	buf := make([]float32, len(interleaved))
	copy(buf, interleaved)

	// Bit-reversal permutation.
	logN := bits.TrailingZeros(uint(n))
	for i := 0; i < n; i++ {
		j := int(bits.Reverse(uint(i)) >> (bits.UintSize - logN))
		if j > i {
			buf[2*i], buf[2*j] = buf[2*j], buf[2*i]
			buf[2*i+1], buf[2*j+1] = buf[2*j+1], buf[2*i+1]
		}
	}

	// Iterative Cooley-Tukey butterfly stages.
	sign := float64(-1.0)
	if !forward {
		sign = 1.0
	}
	for full := 2; full <= n; full <<= 1 {
		half := full >> 1
		stepAngle := sign * 2.0 * math.Pi / float64(full)
		for blockStart := 0; blockStart < n; blockStart += full {
			for j := 0; j < half; j++ {
				sinT, cosT := math.Sincos(stepAngle * float64(j))
				wRe := float32(cosT)
				wIm := float32(sinT)

				xIdx := 2 * (blockStart + j)
				yIdx := 2 * (blockStart + j + half)
				xRe, xIm := buf[xIdx], buf[xIdx+1]
				yRe, yIm := buf[yIdx], buf[yIdx+1]

				tRe := wRe*yRe - wIm*yIm
				tIm := wRe*yIm + wIm*yRe

				buf[xIdx] = xRe + tRe
				buf[xIdx+1] = xIm + tIm
				buf[yIdx] = xRe - tRe
				buf[yIdx+1] = xIm - tIm
			}
		}
	}

	if !forward {
		invN := float32(1.0) / float32(n)
		for i := range buf {
			buf[i] *= invN
		}
	}
	for i, x := range buf {
		if !isFinite32(x) {
			return nil, newStftError(ErrKindFFT, "FFT output overflowed to non-finite float")
		}
		buf[i] = sanitizeFloat32(x)
	}
	return buf, nil
}

// checkBluesteinConvLen computes M = next_pow2(2*N - 1) and checks it against
// MaxFFTLen without overflow.
func checkBluesteinConvLen(n int) (int, error) {
	if n <= 0 || n > MaxFFTLen {
		return 0, newStftError(ErrKindFFT, "FFT length out of bounds")
	}
	convLen := 2*n - 1
	var m int
	if convLen <= 1 {
		m = 1
	} else {
		shift := bits.Len(uint(convLen - 1))
		if shift >= bits.UintSize-1 {
			return 0, newStftError(ErrKindFFT, "Bluestein convolution length overflows int")
		}
		m = 1 << shift
	}
	if m > MaxFFTLen {
		return 0, newStftError(ErrKindFFT, "Bluestein convolution length exceeds MaxFFTLen")
	}
	return m, nil
}

// bluesteinScalar computes the length-N DFT (or backward-normalized IDFT) for
// any positive N >= 1 by reducing the DFT to a length-M circular convolution
// via the chirp-z identity.
func bluesteinScalar(interleaved []float32, forward bool) ([]float32, error) {
	if len(interleaved)%2 != 0 {
		return nil, newStftError(ErrKindFFT, "interleaved FFT buffer must have even length")
	}
	if len(interleaved) > MaxSamples {
		return nil, newStftError(ErrKindFFT, "interleaved FFT buffer exceeds MaxSamples")
	}
	n := len(interleaved) / 2
	if n == 0 || n > MaxFFTLen {
		return nil, newStftError(ErrKindFFT, "FFT length out of bounds")
	}
	for _, x := range interleaved {
		if !isFinite32(x) {
			return nil, newStftError(ErrKindFFT, "FFT input contains non-finite float")
		}
	}
	if n == 1 {
		return []float32{sanitizeFloat32(interleaved[0]), sanitizeFloat32(interleaved[1])}, nil
	}

	m, err := checkBluesteinConvLen(n)
	if err != nil {
		return nil, err
	}

	sign := float64(-1.0)
	if !forward {
		sign = 1.0
	}

	// Build chirp[k] = exp(sign * i * pi * (k^2 mod 2N) / N).
	chirp := make([]float32, 2*n)
	twoN := uint64(2) * uint64(n)
	for k := 0; k < n; k++ {
		kSq := uint64(k) * uint64(k)
		residue := float64(kSq % twoN)
		theta := sign * math.Pi * residue / float64(n)
		sinT, cosT := math.Sincos(theta)
		chirp[2*k] = float32(cosT)
		chirp[2*k+1] = float32(sinT)
	}

	bufLen, ok := checkedMul(2, m)
	if !ok || bufLen > MaxSamples {
		return nil, newStftError(ErrKindFFT, "Bluestein convolution buffer exceeds MaxSamples")
	}

	a := make([]float32, bufLen)
	for k := 0; k < n; k++ {
		xr, xi := interleaved[2*k], interleaved[2*k+1]
		cr, ci := chirp[2*k], chirp[2*k+1]
		ar := xr*cr - xi*ci
		ai := xr*ci + xi*cr
		if !isFinite32(ar) || !isFinite32(ai) {
			return nil, newStftError(ErrKindFFT, "Bluestein pre-chirp overflowed")
		}
		a[2*k] = ar
		a[2*k+1] = ai
	}

	b := make([]float32, bufLen)
	for k := 0; k < n; k++ {
		b[2*k] = chirp[2*k]
		b[2*k+1] = -chirp[2*k+1]
	}
	for k := 1; k < n; k++ {
		idx := m - k
		b[2*idx] = chirp[2*k]
		b[2*idx+1] = -chirp[2*k+1]
	}

	aSpec, err := fftScalar(a, true)
	if err != nil {
		return nil, err
	}
	bSpec, err := fftScalar(b, true)
	if err != nil {
		return nil, err
	}
	cSpec := make([]float32, bufLen)
	for k := 0; k < m; k++ {
		ar, ai := aSpec[2*k], aSpec[2*k+1]
		br, bi := bSpec[2*k], bSpec[2*k+1]
		cSpec[2*k] = ar*br - ai*bi
		cSpec[2*k+1] = ar*bi + ai*br
	}
	conv, err := fftScalar(cSpec, false)
	if err != nil {
		return nil, err
	}

	out := make([]float32, 2*n)
	invN := float32(1.0)
	if !forward {
		invN = float32(1.0) / float32(n)
	}
	for k := 0; k < n; k++ {
		cr, ci := conv[2*k], conv[2*k+1]
		wr, wi := chirp[2*k], chirp[2*k+1]
		re := (wr*cr - wi*ci) * invN
		im := (wr*ci + wi*cr) * invN
		if !isFinite32(re) || !isFinite32(im) {
			return nil, newStftError(ErrKindFFT, "Bluestein output overflowed")
		}
		out[2*k] = sanitizeFloat32(re)
		out[2*k+1] = sanitizeFloat32(im)
	}
	return out, nil
}

// complexFFT dispatches to radix-2 when N is a power of two and Bluestein
// otherwise.
func complexFFT(interleaved []float32, forward bool) ([]float32, error) {
	n := len(interleaved) / 2
	if isPowerOfTwo(n) {
		return fftScalar(interleaved, forward)
	}
	return bluesteinScalar(interleaved, forward)
}

// rfftScalar computes the real-input FFT returning the first floor(N/2)+1
// complex bins as interleaved [re, im, ...] of length 2*(N/2 + 1).
func rfftScalar(signal []float32) ([]float32, error) {
	n := len(signal)
	if n == 0 {
		return nil, newStftError(ErrKindFFT, "rfft input must be at least 1 sample")
	}
	if n > MaxFFTLen || n > MaxSamples {
		return nil, newStftError(ErrKindFFT, "rfft input length exceeds MaxFFTLen")
	}
	for _, x := range signal {
		if !isFinite32(x) {
			return nil, newStftError(ErrKindFFT, "rfft input contains non-finite float")
		}
	}
	if !isPowerOfTwo(n) {
		if _, err := checkBluesteinConvLen(n); err != nil {
			return nil, err
		}
	}

	interleavedLen, ok := checkedMul(n, 2)
	if !ok || interleavedLen > MaxSamples {
		return nil, newStftError(ErrKindFFT, "rfft interleaved buffer length exceeds bounds")
	}
	interleaved := make([]float32, interleavedLen)
	for i, x := range signal {
		interleaved[2*i] = x
	}

	full, err := complexFFT(interleaved, true)
	if err != nil {
		return nil, err
	}
	halfBins := n/2 + 1
	outLen := halfBins * 2
	out := make([]float32, outLen)
	copy(out, full[:outLen])
	return out, nil
}

// irfftScalar reconstructs a length-N real signal from its half-spectrum of
// length 2*(N/2 + 1) using conjugate symmetry X[N-k] = conj(X[k]).
func irfftScalar(halfSpectrum []float32, outputLength uint32) ([]float32, error) {
	n := int(outputLength)
	if outputLength == 0 {
		return nil, newStftError(ErrKindFFT, "irfft output length must be >= 1")
	}
	if uint64(outputLength) > uint64(MaxFFTLen) || len(halfSpectrum) > MaxSamples {
		return nil, newStftError(ErrKindFFT, "irfft length exceeds MaxFFTLen")
	}
	if len(halfSpectrum)%2 != 0 {
		return nil, newStftError(ErrKindFFT, "irfft half-spectrum must have even length")
	}
	for _, x := range halfSpectrum {
		if !isFinite32(x) {
			return nil, newStftError(ErrKindFFT, "irfft half-spectrum contains non-finite float")
		}
	}
	halfBins := len(halfSpectrum) / 2
	expectedHalfBins := n/2 + 1
	if halfBins != expectedHalfBins {
		return nil, newStftError(ErrKindFFT, "irfft half-spectrum bin count mismatch")
	}
	if !isPowerOfTwo(n) {
		if _, err := checkBluesteinConvLen(n); err != nil {
			return nil, err
		}
	}

	fullLen, ok := checkedMul(n, 2)
	if !ok || fullLen > MaxSamples {
		return nil, newStftError(ErrKindFFT, "irfft full buffer exceeds bounds")
	}
	full := make([]float32, fullLen)
	copy(full[:2*halfBins], halfSpectrum)

	reflectEnd := (n + 1) / 2
	for k := 1; k < reflectEnd; k++ {
		dst := n - k
		full[2*dst] = full[2*k]
		full[2*dst+1] = -full[2*k+1]
	}

	inverted, err := complexFFT(full, false)
	if err != nil {
		return nil, err
	}
	out := make([]float32, n)
	for k := 0; k < n; k++ {
		val := inverted[2*k]
		if !isFinite32(val) {
			return nil, newStftError(ErrKindFFT, "irfft output overflowed")
		}
		out[k] = sanitizeFloat32(val)
	}
	return out, nil
}

// dct2Ortho computes the orthonormal Type-II Discrete Cosine Transform via
// Makhoul's O(N log N) reduction, matching scipy.fft.dct(type=2, norm='ortho')
// and dsp-dct::dct(_, DctType::II, DctNorm::Ortho).
func dct2Ortho(signal []float32) ([]float32, error) {
	n := len(signal)
	if n == 0 {
		return nil, newStftError(ErrKindFFT, "DCT input must be non-empty")
	}
	if n > MaxFFTLen || n > MaxSamples {
		return nil, newStftError(ErrKindFFT, "DCT length exceeds MaxFFTLen")
	}
	for _, x := range signal {
		if !isFinite32(x) {
			return nil, newStftError(ErrKindFFT, "DCT input contains non-finite float")
		}
	}

	// Makhoul shuffle: even indices in order, odd indices reversed.
	y := make([]float32, n)
	halfEven := (n + 1) / 2
	halfOdd := n / 2
	for m := 0; m < halfEven; m++ {
		y[m] = signal[2*m]
	}
	for m := 0; m < halfOdd; m++ {
		y[n-1-m] = signal[2*m+1]
	}

	interleavedLen, ok := checkedMul(n, 2)
	if !ok || interleavedLen > MaxSamples {
		return nil, newStftError(ErrKindFFT, "DCT interleaved buffer exceeds bounds")
	}
	interleaved := make([]float32, interleavedLen)
	for i, v := range y {
		interleaved[2*i] = v
	}

	spec, err := complexFFT(interleaved, true)
	if err != nil {
		return nil, err
	}

	nf := float64(n)
	s0 := 1.0 / math.Sqrt(nf)
	sk := math.Sqrt(2.0 / nf)
	twoN := float64(2 * n)
	out := make([]float32, n)
	for k := 0; k < n; k++ {
		theta := math.Pi * float64(k) / twoN
		sinT, cosT := math.Sincos(theta)
		yRe := float64(spec[2*k])
		yIm := float64(spec[2*k+1])
		scale := sk
		if k == 0 {
			scale = s0
		}
		v := float32(scale * (yRe*cosT + yIm*sinT))
		if !isFinite32(v) {
			return nil, newStftError(ErrKindFFT, "DCT output overflowed to non-finite float")
		}
		out[k] = sanitizeFloat32(v)
	}
	return out, nil
}
