package dspfft

import (
	"math"
	"math/bits"
)

// checkBluesteinConvLen computes M = nextPow2(2*n - 1) and checks it against
// MaxFFTLen before any heap allocation (CWE-190 / CWE-400).
func checkBluesteinConvLen(n int) (int, error) {
	if n <= 0 {
		return 0, errInvalid("FFT length must be at least 1")
	}
	twoN, ok := checkedMul(n, 2)
	if !ok {
		return 0, errInvalid("FFT length causes integer overflow in convolution length")
	}
	convLen := twoN - 1
	m := nextPowerOfTwo(convLen)
	if m == 0 || m > MaxFFTLen {
		return 0, errInvalidf("Bluestein convolution length %d exceeds MaxFFTLen (%d)", m, MaxFFTLen)
	}
	return m, nil
}

// nextPowerOfTwo returns the smallest power of two >= v, or 0 on overflow.
func nextPowerOfTwo(v int) int {
	if v <= 1 {
		return 1
	}
	// Guard against shifting past the largest positive signed power of two
	// (2^30 on 32-bit platforms, 2^62 on 64-bit platforms).
	if v > (1 << (bits.UintSize - 2)) {
		return 0
	}
	p := 1
	for p < v {
		p <<= 1
	}
	return p
}

// BluesteinScalar computes the forward or inverse DFT for any N >= 1 using
// Bluestein's chirp-z convolution algorithm with backward normalization
// (forward scale 1, inverse scale 1/N).
func BluesteinScalar(signal []float32, dir Direction) ([]float32, error) {
	return BluesteinScalarWithNorm(signal, dir, NormBackward)
}

// BluesteinScalarWithNorm computes Bluestein's DFT with explicit normalization.
func BluesteinScalarWithNorm(signal []float32, dir Direction, norm NormMode) ([]float32, error) {
	if !dir.Valid() {
		return nil, errInvalidf("invalid direction %d", dir)
	}
	if !norm.Valid() {
		return nil, errInvalidf("invalid normalization mode %d", norm)
	}
	if len(signal)%2 != 0 {
		return nil, errInvalidf("interleaved buffer must have even length; got %d", len(signal))
	}
	if len(signal) > MaxSamples {
		return nil, errInvalidf("signal length %d exceeds MaxSamples (%d)", len(signal), MaxSamples)
	}
	n := len(signal) / 2
	if n == 0 {
		return nil, errInvalid("FFT length must be at least 1")
	}
	if n > MaxFFTLen {
		return nil, errInvalidf("FFT length %d exceeds MaxFFTLen (%d)", n, MaxFFTLen)
	}
	if err := validateFinite(signal); err != nil {
		return nil, err
	}

	// Trivial N = 1 case: DFT is the identity (and normalization scale is 1/1 = 1).
	if n == 1 {
		out := make([]float32, 2)
		copy(out, signal)
		if err := sanitizeSlice(out); err != nil {
			return nil, err
		}
		return out, nil
	}

	// Step 0: pick power-of-two convolution length M >= 2N - 1 upfront.
	m, err := checkBluesteinConvLen(n)
	if err != nil {
		return nil, err
	}
	bufLen, ok := checkedMul(m, 2)
	if !ok {
		return nil, errInvalid("Bluestein buffer length overflow")
	}

	// Step 1: pre-chirp sequence chirp[k] = exp(sign * i * pi * k^2 / N).
	// Using k^2 mod 2N keeps the phase strictly bounded in (-pi, pi).
	sign := -1.0
	if dir == Inverse {
		sign = 1.0
	}
	chirp := buildChirp(n, sign)

	// Step 2: a[k] = x[k] * chirp[k], zero-padded to length M.
	a := make([]float32, bufLen)
	for k := 0; k < n; k++ {
		xr := signal[2*k]
		xi := signal[2*k+1]
		cr := chirp[2*k]
		ci := chirp[2*k+1]
		ar := xr*cr - xi*ci
		ai := xr*ci + xi*cr
		if !isFinite32(ar) || !isFinite32(ai) {
			return nil, errInvalid("Bluestein pre-chirp overflowed to non-finite float")
		}
		a[2*k] = ar
		a[2*k+1] = ai
	}

	// Step 3: bilateral conjugated chirp wrapped onto [0, M).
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

	// Step 4: linear convolution via three length-M radix-2 FFTs.
	aSpec, err := FFTScalar(a)
	if err != nil {
		return nil, err
	}
	bSpec, err := FFTScalar(b)
	if err != nil {
		return nil, err
	}
	cSpec := make([]float32, bufLen)
	for k := 0; k < m; k++ {
		ar := aSpec[2*k]
		ai := aSpec[2*k+1]
		br := bSpec[2*k]
		bi := bSpec[2*k+1]
		cSpec[2*k] = ar*br - ai*bi
		cSpec[2*k+1] = ar*bi + ai*br
	}
	conv, err := IFFTScalar(cSpec)
	if err != nil {
		return nil, err
	}

	// Step 5: X[k] = scale * chirp[k] * conv[k] for k = 0..N-1.
	scale := normScaleFactor(n, dir, norm)
	outLen, ok := checkedMul(n, 2)
	if !ok {
		return nil, errInvalid("Bluestein output length overflow")
	}
	out := make([]float32, outLen)
	for k := 0; k < n; k++ {
		cr := conv[2*k]
		ci := conv[2*k+1]
		wr := chirp[2*k]
		wi := chirp[2*k+1]
		re := (wr*cr - wi*ci) * scale
		im := (wr*ci + wi*cr) * scale
		reClean, err := flushDenormal32(re)
		if err != nil {
			return nil, errInvalid("Bluestein FFT computation overflowed to non-finite float")
		}
		imClean, err := flushDenormal32(im)
		if err != nil {
			return nil, errInvalid("Bluestein FFT computation overflowed to non-finite float")
		}
		out[2*k] = reClean
		out[2*k+1] = imClean
	}
	return out, nil
}

// buildChirp computes exp(sign * i * pi * (k^2 mod 2N) / N) for k = 0..n-1.
func buildChirp(n int, sign float64) []float32 {
	twoN := uint64(2) * uint64(n)
	out := make([]float32, 2*n)
	nF := float64(n)
	for k := 0; k < n; k++ {
		ku := uint64(k)
		residue := float64((ku * ku) % twoN)
		theta := sign * math.Pi * residue / nF
		sinT, cosT := math.Sincos(theta)
		out[2*k] = float32(cosT)
		out[2*k+1] = float32(sinT)
	}
	return out
}
