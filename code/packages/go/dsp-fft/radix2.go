package dspfft

import (
	"math"
	"math/bits"
)

// isPowerOfTwo reports whether n is strictly positive and a power of two.
func isPowerOfTwo(n int) bool {
	return n > 0 && (n&(n-1)) == 0
}

// requirePow2Length enforces n >= 1 and power-of-two n.
func requirePow2Length(n int) error {
	if n == 0 {
		return errInvalid("FFT length must be at least 1")
	}
	if !isPowerOfTwo(n) {
		return errNotPow2(n)
	}
	return nil
}

// FFTScalar computes the forward radix-2 Cooley-Tukey FFT on an interleaved
// [re, im, ...] slice of length 2*N where N >= 1 is a power of two.
func FFTScalar(signal []float32) ([]float32, error) {
	return FFTScalarWithNorm(signal, NormBackward)
}

// FFTScalarWithNorm computes the forward radix-2 FFT with explicit normalization.
func FFTScalarWithNorm(signal []float32, norm NormMode) ([]float32, error) {
	if !norm.Valid() {
		return nil, errInvalidf("invalid normalization mode %d", norm)
	}
	return radix2Transform(signal, Forward, norm)
}

// IFFTScalar computes the inverse radix-2 Cooley-Tukey FFT on an interleaved
// [re, im, ...] slice of length 2*N where N >= 1 is a power of two, applying
// backward (1/N) normalization.
func IFFTScalar(spectrum []float32) ([]float32, error) {
	return IFFTScalarWithNorm(spectrum, NormBackward)
}

// IFFTScalarWithNorm computes the inverse radix-2 FFT with explicit normalization.
func IFFTScalarWithNorm(spectrum []float32, norm NormMode) ([]float32, error) {
	if !norm.Valid() {
		return nil, errInvalidf("invalid normalization mode %d", norm)
	}
	return radix2Transform(spectrum, Inverse, norm)
}

// radix2Transform validates the interleaved buffer, runs iterative bit-reversal
// and Cooley-Tukey butterflies, applies normalization, and flushes denormals.
func radix2Transform(data []float32, dir Direction, norm NormMode) ([]float32, error) {
	if len(data)%2 != 0 {
		return nil, errInvalidf("interleaved buffer must have even length; got %d", len(data))
	}
	if len(data) > MaxSamples {
		return nil, errInvalidf("signal length %d exceeds MaxSamples (%d)", len(data), MaxSamples)
	}
	n := len(data) / 2
	if n > MaxFFTLen {
		return nil, errInvalidf("FFT length %d exceeds MaxFFTLen (%d)", n, MaxFFTLen)
	}
	if err := requirePow2Length(n); err != nil {
		return nil, err
	}
	if err := validateFinite(data); err != nil {
		return nil, err
	}

	buf := make([]float32, len(data))
	copy(buf, data)

	bitReversalPermute(buf, n)
	butterflies(buf, n, dir)
	applyNormScale(buf, n, dir, norm)

	if err := sanitizeSlice(buf); err != nil {
		return nil, err
	}
	return buf, nil
}

// bitReversalPermute reorders the N complex pairs in buf in place so that pair
// i moves to pair bitReverse(i, log2(n)).
func bitReversalPermute(buf []float32, n int) {
	if n <= 2 {
		return
	}
	logN := bits.TrailingZeros(uint(n))
	for i := 0; i < n; i++ {
		j := bitReverse(i, logN)
		if j > i {
			buf[2*i], buf[2*j] = buf[2*j], buf[2*i]
			buf[2*i+1], buf[2*j+1] = buf[2*j+1], buf[2*i+1]
		}
	}
}

// bitReverse reverses the lowest `numBits` bits of x iteratively.
func bitReverse(x, numBits int) int {
	r := 0
	for i := 0; i < numBits; i++ {
		r = (r << 1) | (x & 1)
		x >>= 1
	}
	return r
}

// butterflies executes the log2(n) iterative decimation-in-time butterfly
// stages on a bit-reversed interleaved buffer.
//
// At stage with group width `full` (2, 4, 8, ..., n) and `half = full / 2`:
//
//	theta = sign * 2*pi * j / full
//	w = cos(theta) + i*sin(theta)
//	t = w * x[block + j + half]
//	x[block + j + half] = x[block + j] - t
//	x[block + j]        = x[block + j] + t
func butterflies(buf []float32, n int, dir Direction) {
	sign := -1.0
	if dir == Inverse {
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
}

// normScaleFactor returns the scalar multiplier for the requested direction,
// length n >= 1, and normalization mode.
func normScaleFactor(n int, dir Direction, norm NormMode) float32 {
	switch norm {
	case NormBackward:
		if dir == Inverse {
			return float32(1.0 / float64(n))
		}
		return 1.0
	case NormForward:
		if dir == Forward {
			return float32(1.0 / float64(n))
		}
		return 1.0
	case NormOrtho:
		return float32(1.0 / math.Sqrt(float64(n)))
	default:
		return 1.0
	}
}

func applyNormScale(buf []float32, n int, dir Direction, norm NormMode) {
	scale := normScaleFactor(n, dir, norm)
	if scale == 1.0 {
		return
	}
	for i := range buf {
		buf[i] *= scale
	}
}

// GenerateWindow returns a taper window of length N >= 1 (bounded by MaxFFTLen).
// For N == 1, every window type yields [1.0] without dividing by zero (CWE-369).
func GenerateWindow(length int, kind WindowType) ([]float32, error) {
	if !kind.Valid() {
		return nil, errInvalidf("invalid window type %d", kind)
	}
	if length <= 0 {
		return nil, errInvalidf("window length must be at least 1; got %d", length)
	}
	if length > MaxFFTLen {
		return nil, errInvalidf("window length %d exceeds MaxFFTLen (%d)", length, MaxFFTLen)
	}
	w := make([]float32, length)
	if length == 1 || kind == WindowRectangular {
		for i := range w {
			w[i] = 1.0
		}
		return w, nil
	}
	m := float64(length - 1)
	for i := 0; i < length; i++ {
		nf := float64(i)
		var val float64
		switch kind {
		case WindowHann:
			val = 0.5 * (1.0 - math.Cos(2.0*math.Pi*nf/m))
		case WindowHamming:
			val = 0.54 - 0.46*math.Cos(2.0*math.Pi*nf/m)
		case WindowBlackman:
			val = 0.42 - 0.5*math.Cos(2.0*math.Pi*nf/m) + 0.08*math.Cos(4.0*math.Pi*nf/m)
		}
		clean, err := flushDenormal32(float32(val))
		if err != nil {
			return nil, err
		}
		w[i] = clean
	}
	return w, nil
}

// ApplyWindow returns a new slice containing signal[i] * w[i] for the chosen
// WindowType.  Rejects empty, oversized, or non-finite inputs.
func ApplyWindow(signal []float32, kind WindowType) ([]float32, error) {
	if len(signal) == 0 {
		return nil, errInvalid("signal length must be at least 1")
	}
	if len(signal) > MaxFFTLen {
		return nil, errInvalidf("signal length %d exceeds MaxFFTLen (%d)", len(signal), MaxFFTLen)
	}
	if err := validateFinite(signal); err != nil {
		return nil, err
	}
	win, err := GenerateWindow(len(signal), kind)
	if err != nil {
		return nil, err
	}
	out := make([]float32, len(signal))
	for i, x := range signal {
		clean, err := flushDenormal32(x * win[i])
		if err != nil {
			return nil, err
		}
		out[i] = clean
	}
	return out, nil
}
