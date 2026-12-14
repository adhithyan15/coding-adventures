package dspstft

import "math"

// HzToMel converts frequency f (Hz >= 0) to the HTK mel scale:
// mel(f) = 2595 * log10(1 + f / 700).
func HzToMel(f float32) (float32, error) {
	if !isFinite32(f) || f < 0 {
		return 0, newStftError(ErrKindInvalidParam, "frequency must be finite and >= 0")
	}
	m := float32(2595.0 * math.Log10(1.0+float64(f)/700.0))
	if !isFinite32(m) {
		return 0, newStftError(ErrKindInvalidParam, "HzToMel overflowed")
	}
	return sanitizeFloat32(m), nil
}

// MelToHz converts mel value m (>= 0) back to Hz under the HTK convention:
// hz(m) = 700 * (10^(m/2595) - 1).
func MelToHz(m float32) (float32, error) {
	if !isFinite32(m) || m < 0 {
		return 0, newStftError(ErrKindInvalidParam, "mel value must be finite and >= 0")
	}
	hz := float32(700.0 * (math.Pow(10.0, float64(m)/2595.0) - 1.0))
	if !isFinite32(hz) {
		return 0, newStftError(ErrKindInvalidParam, "MelToHz overflowed")
	}
	return sanitizeFloat32(hz), nil
}

// MelFilterbank constructs an [nMels, nFFT/2 + 1] row-major triangular mel
// filterbank spanning [0, sampleRate/2] Hz on the HTK mel scale, with each
// non-degenerate row normalized to sum to 1.0.
func MelFilterbank(nMels, nFFT uint32, sampleRate float32) ([]float32, error) {
	if nMels == 0 {
		return nil, newStftError(ErrKindInvalidParam, "n_mels must be > 0")
	}
	if nFFT == 0 {
		return nil, newStftError(ErrKindInvalidParam, "n_fft must be > 0")
	}
	if uint64(nMels) > uint64(MaxSamples) {
		return nil, newStftError(ErrKindInvalidParam, "n_mels exceeds MaxSamples")
	}
	if uint64(nFFT) > uint64(MaxFFTLen) {
		return nil, newStftError(ErrKindInvalidParam, "n_fft exceeds MaxFFTLen")
	}
	if !isFinite32(sampleRate) || !(sampleRate > 0) {
		return nil, newStftError(ErrKindInvalidParam, "sample_rate must be positive and finite")
	}

	nm := int(nMels)
	nf := int(nFFT)
	bins := nf/2 + 1
	totalLen, ok := checkedMul(nm, bins)
	if !ok || totalLen > MaxSamples {
		return nil, newStftError(ErrKindInvalidParam, "mel filterbank size exceeds MaxSamples")
	}

	fmax := sampleRate * 0.5
	if !isFinite32(fmax) || !(fmax > 0) {
		return nil, newStftError(ErrKindInvalidParam, "sample_rate underflows Nyquist frequency")
	}
	binPerHz := float32(nf) / sampleRate
	if !isFinite32(binPerHz) {
		return nil, newStftError(ErrKindInvalidParam, "sample_rate causes n_fft/sample_rate overflow")
	}

	melMin, err := HzToMel(0)
	if err != nil {
		return nil, err
	}
	melMax, err := HzToMel(fmax)
	if err != nil {
		return nil, err
	}
	step := (melMax - melMin) / float32(nm+1)
	if !isFinite32(step) {
		return nil, newStftError(ErrKindInvalidParam, "mel step became non-finite")
	}

	binPts := make([]float32, nm+2)
	for i := 0; i < nm+2; i++ {
		mel := melMin + step*float32(i)
		hz, err := MelToHz(mel)
		if err != nil {
			return nil, err
		}
		pt := hz * binPerHz
		if !isFinite32(pt) {
			return nil, newStftError(ErrKindInvalidParam, "mel filterbank bin point overflowed")
		}
		binPts[i] = pt
	}

	fb := make([]float32, totalLen)
	for m := 0; m < nm; m++ {
		left := binPts[m]
		center := binPts[m+1]
		right := binPts[m+2]
		rowOff := m * bins
		var rowSum float32
		for k := 0; k < bins; k++ {
			kf := float32(k)
			var w float32
			if kf >= left && kf <= right {
				if kf <= center {
					if center > left {
						w = (kf - left) / (center - left)
					}
				} else if right > center {
					w = (right - kf) / (right - center)
				}
			}
			fb[rowOff+k] = w
			rowSum += w
		}
		if rowSum > 0 {
			for k := 0; k < bins; k++ {
				fb[rowOff+k] = sanitizeFloat32(fb[rowOff+k] / rowSum)
			}
		}
	}
	return fb, nil
}

// MelSpectrogram computes melFilterbank @ |STFT|^2, returning a flattened
// row-major [numFrames, nMels] buffer.
func MelSpectrogram(
	signal []float32,
	nFFT, hopLength, nMels uint32,
	sampleRate float32,
	window WindowType,
) ([]float32, error) {
	fb, err := MelFilterbank(nMels, nFFT, sampleRate)
	if err != nil {
		return nil, err
	}
	power, err := Spectrogram(signal, nFFT, hopLength, window)
	if err != nil {
		return nil, err
	}

	bins := int(nFFT)/2 + 1
	nm := int(nMels)
	numFrames := len(power) / bins
	outLen, ok := checkedMul(numFrames, nm)
	if !ok || outLen > MaxSamples {
		return nil, newStftError(ErrKindInvalidParam, "mel spectrogram length exceeds MaxSamples")
	}

	out := make([]float32, outLen)
	for t := 0; t < numFrames; t++ {
		pRow := power[t*bins : (t+1)*bins]
		outRow := out[t*nm : (t+1)*nm]
		for m := 0; m < nm; m++ {
			fbRow := fb[m*bins : (m+1)*bins]
			var acc float32
			for k := 0; k < bins; k++ {
				acc += fbRow[k] * pRow[k]
			}
			if !isFinite32(acc) {
				return nil, newStftError(ErrKindInvalidParam, "mel spectrogram bin overflowed")
			}
			outRow[m] = sanitizeFloat32(acc)
		}
	}
	return out, nil
}

// Mfcc computes Mel-Frequency Cepstral Coefficients:
// mfcc[t, c] = DCT-II_ortho(ln(melSpectrogram[t, :] + 1e-10))[c] for c < nMFCC.
func Mfcc(
	signal []float32,
	nFFT, hopLength, nMels, nMFCC uint32,
	sampleRate float32,
	window WindowType,
) ([]float32, error) {
	if nMFCC == 0 {
		return nil, newStftError(ErrKindInvalidParam, "n_mfcc must be > 0")
	}
	if nMFCC > nMels {
		return nil, newStftError(ErrKindInvalidParam, "n_mfcc > n_mels")
	}

	mel, err := MelSpectrogram(signal, nFFT, hopLength, nMels, sampleRate, window)
	if err != nil {
		return nil, err
	}

	nm := int(nMels)
	nc := int(nMFCC)
	numFrames := len(mel) / nm
	totalLen, ok := checkedMul(numFrames, nc)
	if !ok || totalLen > MaxSamples {
		return nil, newStftError(ErrKindInvalidParam, "MFCC output length exceeds MaxSamples")
	}

	logMel := make([]float32, len(mel))
	for i, v := range mel {
		lm := float32(math.Log(float64(v) + logEps))
		if !isFinite32(lm) {
			return nil, newStftError(ErrKindInvalidParam, "log mel spectrogram bin became non-finite")
		}
		logMel[i] = lm
	}

	out := make([]float32, 0, totalLen)
	for t := 0; t < numFrames; t++ {
		row := logMel[t*nm : (t+1)*nm]
		coeffs, err := dct2Ortho(row)
		if err != nil {
			return nil, err
		}
		for c := 0; c < nc; c++ {
			if !isFinite32(coeffs[c]) {
				return nil, newStftError(ErrKindInvalidParam, "MFCC output contains non-finite float")
			}
		}
		out = append(out, coeffs[:nc]...)
	}
	return out, nil
}
