package dspdct

import (
	"math"
	"math/bits"
)

// Internal leaf FFT helpers (iterative Cooley-Tukey radix-2 + Bluestein).
// Keeping this minimal implementation embedded inside dspdct keeps go/dsp-dct
// a zero-dependency leaf Go module with zero local replace directives.

const (
	maxInternalFFTLen  = MaxDCTLen
	maxInternalSamples = MaxSamples
)

func isPowerOfTwo(n int) bool {
	return n > 0 && (n&(n-1)) == 0
}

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

func checkBluesteinConvLen(n int) (int, error) {
	if n <= 0 {
		return 0, errFFT("FFT length must be at least 1")
	}
	twoN, ok := checkedMul(n, 2)
	if !ok {
		return 0, errFFT("FFT length causes integer overflow in convolution length")
	}
	m := nextPowerOfTwo(twoN - 1)
	if m == 0 || m > maxInternalFFTLen {
		return 0, errFFTf("Bluestein convolution length %d exceeds MaxDCTLen (%d)", m, maxInternalFFTLen)
	}
	return m, nil
}

// fftComplex runs an arbitrary-N complex FFT (forward when inverse is false,
// backward-scaled 1/N inverse when inverse is true) on interleaved [re, im]
// float32 pairs.
func fftComplex(signal []float32, inverse bool) ([]float32, error) {
	if len(signal)%2 != 0 {
		return nil, errFFTf("interleaved buffer must have even length; got %d", len(signal))
	}
	if len(signal) > maxInternalSamples {
		return nil, errFFTf("signal length %d exceeds MaxSamples (%d)", len(signal), maxInternalSamples)
	}
	n := len(signal) / 2
	if n == 0 {
		return nil, errFFT("FFT length must be at least 1")
	}
	if n > maxInternalFFTLen {
		return nil, errFFTf("FFT length %d exceeds MaxDCTLen (%d)", n, maxInternalFFTLen)
	}
	if isPowerOfTwo(n) {
		return radix2FFT(signal, inverse)
	}
	return bluesteinFFT(signal, inverse)
}

func radix2FFT(signal []float32, inverse bool) ([]float32, error) {
	n := len(signal) / 2
	buf := make([]float32, len(signal))
	copy(buf, signal)

	// Iterative bit-reversal permutation.
	if n > 2 {
		logN := bits.TrailingZeros(uint(n))
		for i := 0; i < n; i++ {
			j := 0
			x := i
			for b := 0; b < logN; b++ {
				j = (j << 1) | (x & 1)
				x >>= 1
			}
			if j > i {
				buf[2*i], buf[2*j] = buf[2*j], buf[2*i]
				buf[2*i+1], buf[2*j+1] = buf[2*j+1], buf[2*i+1]
			}
		}
	}

	// Iterative Cooley-Tukey butterfly stages.
	sign := -1.0
	if inverse {
		sign = 1.0
	}
	for full := 2; full <= n; full <<= 1 {
		half := full >> 1
		fullF := float64(full)
		for blockStart := 0; blockStart < n; blockStart += full {
			for j := 0; j < half; j++ {
				theta := sign * 2.0 * math.Pi * float64(j) / fullF
				sinT, cosT := math.Sincos(theta)
				wRe := float32(cosT)
				wIm := float32(sinT)

				xIdx := 2 * (blockStart + j)
				yIdx := 2 * (blockStart + j + half)
				xRe := buf[xIdx]
				xIm := buf[xIdx+1]
				yRe := buf[yIdx]
				yIm := buf[yIdx+1]

				tRe := wRe*yRe - wIm*yIm
				tIm := wRe*yIm + wIm*yRe

				buf[xIdx] = xRe + tRe
				buf[xIdx+1] = xIm + tIm
				buf[yIdx] = xRe - tRe
				buf[yIdx+1] = xIm - tIm
			}
		}
	}

	if inverse {
		invN := float32(1.0 / float64(n))
		for i := range buf {
			buf[i] *= invN
		}
	}
	for _, v := range buf {
		if !isFinite32(v) {
			return nil, errFFT("radix-2 FFT computation overflowed to non-finite float")
		}
	}
	return buf, nil
}

func bluesteinFFT(signal []float32, inverse bool) ([]float32, error) {
	n := len(signal) / 2
	if n == 1 {
		out := make([]float32, 2)
		copy(out, signal)
		return out, nil
	}
	m, err := checkBluesteinConvLen(n)
	if err != nil {
		return nil, err
	}
	bufLen, ok := checkedMul(m, 2)
	if !ok {
		return nil, errFFT("Bluestein buffer length overflow")
	}

	sign := -1.0
	if inverse {
		sign = 1.0
	}
	twoN := uint64(2) * uint64(n)
	nF := float64(n)
	chirp := make([]float32, 2*n)
	for k := 0; k < n; k++ {
		ku := uint64(k)
		residue := float64((ku * ku) % twoN)
		theta := sign * math.Pi * residue / nF
		sinT, cosT := math.Sincos(theta)
		chirp[2*k] = float32(cosT)
		chirp[2*k+1] = float32(sinT)
	}

	a := make([]float32, bufLen)
	for k := 0; k < n; k++ {
		xr := signal[2*k]
		xi := signal[2*k+1]
		cr := chirp[2*k]
		ci := chirp[2*k+1]
		ar := xr*cr - xi*ci
		ai := xr*ci + xi*cr
		if !isFinite32(ar) || !isFinite32(ai) {
			return nil, errFFT("Bluestein pre-chirp overflowed to non-finite float")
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

	aSpec, err := radix2FFT(a, false)
	if err != nil {
		return nil, err
	}
	bSpec, err := radix2FFT(b, false)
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
	conv, err := radix2FFT(cSpec, true)
	if err != nil {
		return nil, err
	}

	invN := float32(1.0)
	if inverse {
		invN = float32(1.0 / float64(n))
	}
	outLen, ok := checkedMul(n, 2)
	if !ok {
		return nil, errFFT("Bluestein output length overflow")
	}
	out := make([]float32, outLen)
	for k := 0; k < n; k++ {
		cr := conv[2*k]
		ci := conv[2*k+1]
		wr := chirp[2*k]
		wi := chirp[2*k+1]
		re := (wr*cr - wi*ci) * invN
		im := (wr*ci + wi*cr) * invN
		if !isFinite32(re) || !isFinite32(im) {
			return nil, errFFT("Bluestein FFT computation overflowed to non-finite float")
		}
		out[2*k] = re
		out[2*k+1] = im
	}
	return out, nil
}
