package dspfft

// FFT computes the forward 1-D FFT of a real-valued or interleaved-complex
// signal under backward normalization (forward scale 1, inverse scale 1/N).
//
//   - If isComplex is false: signal has length N >= 1 real samples.
//   - If isComplex is true: signal has even length 2*N (N >= 1 complex pairs).
//
// Power-of-two lengths dispatch to the radix-2 Cooley-Tukey path; all other
// lengths N >= 1 dispatch to Bluestein's algorithm.
func FFT(signal []float32, isComplex bool) (ComplexTensor, error) {
	return FFTWithNorm(signal, isComplex, NormBackward)
}

// FFTWithNorm computes the forward 1-D FFT with explicit normalization mode.
func FFTWithNorm(signal []float32, isComplex bool, norm NormMode) (ComplexTensor, error) {
	if !norm.Valid() {
		return ComplexTensor{}, errInvalidf("invalid normalization mode %d", norm)
	}
	var interleaved []float32
	var err error
	if isComplex {
		if len(signal)%2 != 0 {
			return ComplexTensor{}, errInvalidf("interleaved complex buffer must have even length; got %d", len(signal))
		}
		if len(signal) > MaxSamples {
			return ComplexTensor{}, errInvalidf("signal length %d exceeds MaxSamples (%d)", len(signal), MaxSamples)
		}
		n := len(signal) / 2
		if n == 0 {
			return ComplexTensor{}, errInvalid("FFT length must be at least 1")
		}
		if n > MaxFFTLen {
			return ComplexTensor{}, errInvalidf("FFT length %d exceeds MaxFFTLen (%d)", n, MaxFFTLen)
		}
		if err = validateFinite(signal); err != nil {
			return ComplexTensor{}, err
		}
		if isPowerOfTwo(n) {
			interleaved, err = FFTScalarWithNorm(signal, norm)
		} else {
			interleaved, err = BluesteinScalarWithNorm(signal, Forward, norm)
		}
		if err != nil {
			return ComplexTensor{}, err
		}
	} else {
		if len(signal) == 0 {
			return ComplexTensor{}, errInvalid("FFT length must be at least 1")
		}
		if len(signal) > MaxFFTLen || len(signal) > MaxSamples {
			return ComplexTensor{}, errInvalidf("signal length %d exceeds maximum allowed (%d)", len(signal), MaxFFTLen)
		}
		if err = validateFinite(signal); err != nil {
			return ComplexTensor{}, err
		}
		n := len(signal)
		if !isPowerOfTwo(n) {
			if _, err = checkBluesteinConvLen(n); err != nil {
				return ComplexTensor{}, err
			}
		}
		capLen, ok := checkedMul(n, 2)
		if !ok {
			return ComplexTensor{}, errInvalid("interleaved buffer length overflow")
		}
		packed := make([]float32, capLen)
		for i, x := range signal {
			packed[2*i] = x
		}
		if isPowerOfTwo(n) {
			interleaved, err = FFTScalarWithNorm(packed, norm)
		} else {
			interleaved, err = BluesteinScalarWithNorm(packed, Forward, norm)
		}
		if err != nil {
			return ComplexTensor{}, err
		}
	}
	return NewComplexFromInterleaved(interleaved)
}

// IFFT computes the inverse 1-D FFT of a ComplexTensor under backward
// normalization (1/N scaling).
func IFFT(spectrum ComplexTensor) (ComplexTensor, error) {
	return IFFTWithNorm(spectrum, NormBackward)
}

// IFFTWithNorm computes the inverse 1-D FFT with explicit normalization mode.
func IFFTWithNorm(spectrum ComplexTensor, norm NormMode) (ComplexTensor, error) {
	if !norm.Valid() {
		return ComplexTensor{}, errInvalidf("invalid normalization mode %d", norm)
	}
	interleaved := spectrum.interleaved
	n := spectrum.Len()
	if n == 0 {
		return ComplexTensor{}, errInvalid("FFT length must be at least 1")
	}
	if n > MaxFFTLen || len(interleaved) > MaxSamples {
		return ComplexTensor{}, errInvalidf("spectrum length %d exceeds maximum bounds", n)
	}
	if err := validateFinite(interleaved); err != nil {
		return ComplexTensor{}, err
	}
	var result []float32
	var err error
	if isPowerOfTwo(n) {
		result, err = IFFTScalarWithNorm(interleaved, norm)
	} else {
		result, err = BluesteinScalarWithNorm(interleaved, Inverse, norm)
	}
	if err != nil {
		return ComplexTensor{}, err
	}
	return NewComplexFromInterleaved(result)
}

// RFFTScalar computes the real-input FFT returning the first floor(N/2)+1
// complex bins interleaved as [re, im, ...], length 2*(floor(N/2)+1).
func RFFTScalar(signal []float32) ([]float32, error) {
	return rfftScalarWithNorm(signal, NormBackward)
}

func rfftScalarWithNorm(signal []float32, norm NormMode) ([]float32, error) {
	if !norm.Valid() {
		return nil, errInvalidf("invalid normalization mode %d", norm)
	}
	n := len(signal)
	if n == 0 {
		return nil, errInvalid("rfft input must be at least 1 sample")
	}
	if n > MaxFFTLen || n > MaxSamples {
		return nil, errInvalidf("rfft input length %d exceeds MaxFFTLen (%d)", n, MaxFFTLen)
	}
	if err := validateFinite(signal); err != nil {
		return nil, err
	}
	if !isPowerOfTwo(n) {
		if _, err := checkBluesteinConvLen(n); err != nil {
			return nil, err
		}
	}
	packedLen, ok := checkedMul(n, 2)
	if !ok {
		return nil, errInvalid("rfft buffer length overflow")
	}
	packed := make([]float32, packedLen)
	for i, x := range signal {
		packed[2*i] = x
	}
	var full []float32
	var err error
	if isPowerOfTwo(n) {
		full, err = FFTScalarWithNorm(packed, norm)
	} else {
		full, err = BluesteinScalarWithNorm(packed, Forward, norm)
	}
	if err != nil {
		return nil, err
	}
	halfBins := n/2 + 1
	outLen, ok := checkedMul(halfBins, 2)
	if !ok {
		return nil, errInvalid("rfft output length overflow")
	}
	out := make([]float32, outLen)
	copy(out, full[:outLen])
	if err := sanitizeSlice(out); err != nil {
		return nil, err
	}
	return out, nil
}

// IRFFTScalar reconstructs a length-N real signal from its interleaved
// half-spectrum of floor(N/2)+1 complex bins using conjugate symmetry
// X[N - k] = conj(X[k]).
func IRFFTScalar(halfSpectrum []float32, outputLength uint32) ([]float32, error) {
	return irfftScalarWithNorm(halfSpectrum, outputLength, NormBackward)
}

func irfftScalarWithNorm(halfSpectrum []float32, outputLength uint32, norm NormMode) ([]float32, error) {
	if !norm.Valid() {
		return nil, errInvalidf("invalid normalization mode %d", norm)
	}
	n := int(outputLength)
	if n == 0 {
		return nil, errInvalid("irfft output length must be at least 1")
	}
	if n > MaxFFTLen || len(halfSpectrum) > MaxSamples {
		return nil, errInvalidf("output length %d exceeds MaxFFTLen (%d)", n, MaxFFTLen)
	}
	if len(halfSpectrum)%2 != 0 {
		return nil, errInvalidf("irfft half-spectrum must have even length; got %d", len(halfSpectrum))
	}
	if err := validateFinite(halfSpectrum); err != nil {
		return nil, err
	}
	halfBins := len(halfSpectrum) / 2
	expectedHalfBins := n/2 + 1
	if halfBins != expectedHalfBins {
		return nil, errInvalidf("irfft: half-spectrum has %d bins, expected %d for outputLength = %d", halfBins, expectedHalfBins, n)
	}
	if !isPowerOfTwo(n) {
		if _, err := checkBluesteinConvLen(n); err != nil {
			return nil, err
		}
	}

	fullLen, ok := checkedMul(n, 2)
	if !ok {
		return nil, errInvalid("irfft buffer length overflow")
	}
	full := make([]float32, fullLen)
	copy(full[:2*halfBins], halfSpectrum)

	// Reflect bins 1..ceil(N/2) onto N-k with conjugation.
	reflectEnd := (n + 1) / 2
	for k := 1; k < reflectEnd; k++ {
		dst := n - k
		full[2*dst] = full[2*k]
		full[2*dst+1] = -full[2*k+1]
	}

	var inverted []float32
	var err error
	if isPowerOfTwo(n) {
		inverted, err = IFFTScalarWithNorm(full, norm)
	} else {
		inverted, err = BluesteinScalarWithNorm(full, Inverse, norm)
	}
	if err != nil {
		return nil, err
	}

	out := make([]float32, n)
	for k := 0; k < n; k++ {
		clean, err := flushDenormal32(inverted[2*k])
		if err != nil {
			return nil, errInvalid("irfft computation overflowed to non-finite float")
		}
		out[k] = clean
	}
	return out, nil
}

// RFFT computes the forward real-input FFT, returning a ComplexTensor of
// floor(N/2)+1 complex bins under backward normalization.
func RFFT(signal []float32) (ComplexTensor, error) {
	return RFFTWithNorm(signal, NormBackward)
}

// RFFTWithNorm computes the forward real-input FFT with explicit normalization.
func RFFTWithNorm(signal []float32, norm NormMode) (ComplexTensor, error) {
	interleaved, err := rfftScalarWithNorm(signal, norm)
	if err != nil {
		return ComplexTensor{}, err
	}
	return NewComplexFromInterleaved(interleaved)
}

// IRFFT computes the inverse real-input FFT for a ComplexTensor half-spectrum
// and explicit outputLength N >= 1 under backward normalization.
func IRFFT(halfSpectrum ComplexTensor, outputLength uint32) ([]float32, error) {
	return IRFFTWithNorm(halfSpectrum, outputLength, NormBackward)
}

// IRFFTWithNorm computes the inverse real-input FFT with explicit normalization.
func IRFFTWithNorm(halfSpectrum ComplexTensor, outputLength uint32, norm NormMode) ([]float32, error) {
	return irfftScalarWithNorm(halfSpectrum.interleaved, outputLength, norm)
}
