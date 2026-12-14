// Package dspstft implements DSP05 Short-Time Fourier Transform (STFT),
// overlap-add inverse STFT (ISTFT), power/log spectrograms, HTK mel
// filterbanks, MFCCs, and matrix/graph lowering helpers as a standalone leaf
// Go 1.26 module.
//
// # Framing and Numerical Invariants
//
// Forward STFT uses strict-mode framing with no implicit edge padding:
//
//	numFrames = 1 + (len(signal) - nFFT) / hopLength
//
// Each frame is multiplied elementwise by a symmetric [0, nFFT-1] analysis
// window and transformed by the embedded iterative radix-2 / Bluestein rfft
// into bins = nFFT/2 + 1 interleaved [re, im] pairs.
//
// Every public entry point validates parameters and capacity bounds upfront
// (CWE-190, CWE-400), rejects non-finite inputs and overflows (CWE-20),
// guards against division by zero (CWE-369), executes strictly iteratively
// (CWE-674), and flushes subnormal/near-zero outputs (< 1e-30) and -0.0 to
// canonical +0.0.
package dspstft

import (
	"errors"
	"math"
	"math/bits"
	"strconv"
)

const (
	// MaxFFTLen caps the FFT window size (1,048,576, matching dsp-stft.warrant).
	MaxFFTLen = 1 << 20

	// MaxSamples caps signal, spectrogram, and output slice lengths
	// (16,777,216 float32 samples = 64 MiB, matching dsp-stft.warrant).
	MaxSamples = 1 << 24

	// MaxFrames caps the number of STFT frames (1,048,576).
	MaxFrames = 1 << 20

	// logEps stabilizes log(|STFT|^2 + eps) and log(mel + eps) on silent frames.
	logEps = 1e-10

	// olaNormFloor prevents division by zero during overlap-add normalization
	// when boundary window coverage approaches zero.
	olaNormFloor = float32(1e-10)

	// ftzThreshold flushes float32 subnormals and near-zero noise to +0.0.
	ftzThreshold = float32(1e-30)
)

// WindowType selects the symmetric analysis/synthesis window applied to each
// STFT frame, matching dsp_filters::WindowType.
type WindowType uint8

const (
	// WindowRectangular applies w[n] = 1.0.
	WindowRectangular WindowType = iota
	// WindowHamming applies w[n] = 0.54 - 0.46*cos(2*pi*n/(N-1)).
	WindowHamming
	// WindowHann applies w[n] = 0.5*(1 - cos(2*pi*n/(N-1))).
	WindowHann
	// WindowBlackman applies w[n] = 0.42 - 0.5*cos(2*pi*n/(N-1)) + 0.08*cos(4*pi*n/(N-1)).
	WindowBlackman
)

// IsValid reports whether w is one of the four defined window types.
func (w WindowType) IsValid() bool {
	return w <= WindowBlackman
}

// String returns the canonical human-readable name of w.
func (w WindowType) String() string {
	switch w {
	case WindowRectangular:
		return "Rectangular"
	case WindowHamming:
		return "Hamming"
	case WindowHann:
		return "Hann"
	case WindowBlackman:
		return "Blackman"
	default:
		return "WindowType(" + strconv.Itoa(int(w)) + ")"
	}
}

// ErrorKind classifies STFT errors, matching StftError in dsp-stft.warrant
// and the Rust dsp-stft crate.
type ErrorKind uint8

const (
	// ErrKindEmptySignal indicates an empty time-domain input signal.
	ErrKindEmptySignal ErrorKind = iota + 1
	// ErrKindInvalidParam indicates invalid parameters, bounds exceeded, or
	// non-finite signal/filter inputs.
	ErrKindInvalidParam
	// ErrKindSignalTooShort indicates len(signal) < nFFT under strict framing.
	ErrKindSignalTooShort
	// ErrKindInvalidSpectrogram indicates an empty, misaligned, or non-finite
	// spectrogram passed to Istft.
	ErrKindInvalidSpectrogram
	// ErrKindFFT indicates a failure inside the embedded FFT or DCT kernel.
	ErrKindFFT
)

// Sentinel errors returned (wrapped by *StftError) for errors.Is matching.
var (
	ErrEmptySignal        = errors.New("STFT signal must be non-empty")
	ErrInvalidParam       = errors.New("invalid parameter")
	ErrSignalTooShort     = errors.New("signal too short")
	ErrInvalidSpectrogram = errors.New("invalid spectrogram")
	ErrFFT                = errors.New("FFT failure")
)

// StftError is the structured error returned by all dspstft operations.
type StftError struct {
	Kind    ErrorKind
	Message string
}

// Error implements the error interface.
func (e *StftError) Error() string {
	if e == nil {
		return "<nil>"
	}
	base := e.Unwrap().Error()
	if e.Message == "" {
		return base
	}
	return base + ": " + e.Message
}

// Unwrap returns the sentinel error corresponding to e.Kind.
func (e *StftError) Unwrap() error {
	if e == nil {
		return ErrInvalidParam
	}
	switch e.Kind {
	case ErrKindEmptySignal:
		return ErrEmptySignal
	case ErrKindSignalTooShort:
		return ErrSignalTooShort
	case ErrKindInvalidSpectrogram:
		return ErrInvalidSpectrogram
	case ErrKindFFT:
		return ErrFFT
	default:
		return ErrInvalidParam
	}
}

func newStftError(kind ErrorKind, msg string) error {
	return &StftError{Kind: kind, Message: msg}
}

// Window constructs the symmetric analysis/synthesis window of length nFFT.
func Window(window WindowType, nFFT uint32) ([]float32, error) {
	if !window.IsValid() {
		return nil, newStftError(ErrKindInvalidParam, "unknown window type "+strconv.Itoa(int(window)))
	}
	if nFFT == 0 {
		return nil, newStftError(ErrKindInvalidParam, "n_fft must be > 0")
	}
	if uint64(nFFT) > uint64(MaxFFTLen) {
		return nil, newStftError(ErrKindInvalidParam, "n_fft exceeds MaxFFTLen")
	}
	return buildWindow(window, int(nFFT)), nil
}

func buildWindow(window WindowType, nFFT int) []float32 {
	if nFFT == 1 {
		return []float32{1.0}
	}
	win := make([]float32, nFFT)
	m := float64(nFFT - 1)
	for n := 0; n < nFFT; n++ {
		nf := float64(n)
		var v float64
		switch window {
		case WindowRectangular:
			v = 1.0
		case WindowHamming:
			v = 0.54 - 0.46*math.Cos(2.0*math.Pi*nf/m)
		case WindowHann:
			v = 0.5 * (1.0 - math.Cos(2.0*math.Pi*nf/m))
		case WindowBlackman:
			v = 0.42 - 0.5*math.Cos(2.0*math.Pi*nf/m) + 0.08*math.Cos(4.0*math.Pi*nf/m)
		}
		win[n] = sanitizeFloat32(float32(v))
	}
	return win
}

// Stft computes the strict-mode Short-Time Fourier Transform of signal.
//
// Returns a flattened row-major [numFrames, nFFT/2 + 1, 2] slice of interleaved
// [re, im] float32 spectrum bins, where:
//
//	numFrames = 1 + (len(signal) - nFFT) / hopLength
func Stft(signal []float32, nFFT, hopLength uint32, window WindowType) ([]float32, error) {
	if len(signal) == 0 {
		return nil, newStftError(ErrKindEmptySignal, "")
	}
	if nFFT == 0 {
		return nil, newStftError(ErrKindInvalidParam, "n_fft must be > 0")
	}
	if hopLength == 0 {
		return nil, newStftError(ErrKindInvalidParam, "hop_length must be > 0")
	}
	if !window.IsValid() {
		return nil, newStftError(ErrKindInvalidParam, "unknown window type")
	}
	if uint64(nFFT) > uint64(MaxFFTLen) {
		return nil, newStftError(ErrKindInvalidParam, "n_fft exceeds MaxFFTLen")
	}
	if len(signal) > MaxSamples {
		return nil, newStftError(ErrKindInvalidParam, "signal length exceeds MaxSamples")
	}

	n := len(signal)
	nf := int(nFFT)
	if n < nf {
		return nil, newStftError(ErrKindSignalTooShort, "signal length < n_fft (strict-mode framing)")
	}

	// Compute numFrames without overflowing int even for huge hopLength.
	var numFrames int
	if uint64(hopLength) > uint64(n-nf) {
		numFrames = 1
	} else {
		numFrames = 1 + (n-nf)/int(hopLength)
	}
	if numFrames > MaxFrames {
		return nil, newStftError(ErrKindInvalidParam, "num_frames exceeds MaxFrames")
	}
	bins := nf/2 + 1
	frameBins2, ok := checkedMul(bins, 2)
	if !ok {
		return nil, newStftError(ErrKindInvalidParam, "output length overflow")
	}
	outLen, ok := checkedMul(numFrames, frameBins2)
	if !ok || outLen > MaxSamples {
		return nil, newStftError(ErrKindInvalidParam, "output length exceeds MaxSamples")
	}

	for _, x := range signal {
		if !isFinite32(x) {
			return nil, newStftError(ErrKindInvalidParam, "signal contains non-finite float")
		}
	}

	win := buildWindow(window, nf)
	out := make([]float32, 0, outLen)
	windowed := make([]float32, nf)
	hop := int(hopLength)

	for m := 0; m < numFrames; m++ {
		frameStart := m * hop
		for k := 0; k < nf; k++ {
			windowed[k] = signal[frameStart+k] * win[k]
		}
		spectrum, err := rfftScalar(windowed)
		if err != nil {
			return nil, err
		}
		for _, v := range spectrum {
			if !isFinite32(v) {
				return nil, newStftError(ErrKindFFT, "per-frame FFT output overflowed")
			}
		}
		out = append(out, spectrum...)
	}
	return out, nil
}

// Istft reconstructs a length-outputLength time-domain signal from a flattened
// [numFrames, nFFT/2 + 1, 2] complex spectrogram via overlap-add (OLA).
func Istft(
	spectrogram []float32,
	nFFT, hopLength uint32,
	window WindowType,
	outputLength uint32,
) ([]float32, error) {
	if len(spectrogram) == 0 {
		return nil, newStftError(ErrKindInvalidSpectrogram, "spectrogram is empty")
	}
	if nFFT == 0 {
		return nil, newStftError(ErrKindInvalidParam, "n_fft must be > 0")
	}
	if hopLength == 0 {
		return nil, newStftError(ErrKindInvalidParam, "hop_length must be > 0")
	}
	if outputLength == 0 {
		return nil, newStftError(ErrKindInvalidParam, "output_length must be > 0")
	}
	if !window.IsValid() {
		return nil, newStftError(ErrKindInvalidParam, "unknown window type")
	}
	if uint64(nFFT) > uint64(MaxFFTLen) {
		return nil, newStftError(ErrKindInvalidParam, "n_fft exceeds MaxFFTLen")
	}
	if uint64(outputLength) > uint64(MaxSamples) {
		return nil, newStftError(ErrKindInvalidParam, "output_length exceeds MaxSamples")
	}
	if len(spectrogram) > MaxSamples {
		return nil, newStftError(ErrKindInvalidParam, "spectrogram length exceeds MaxSamples")
	}

	nf := int(nFFT)
	outLen := int(outputLength)
	bins := nf/2 + 1
	frameFloats, ok := checkedMul(bins, 2)
	if !ok {
		return nil, newStftError(ErrKindInvalidParam, "frame_floats overflow")
	}
	if len(spectrogram)%frameFloats != 0 {
		return nil, newStftError(ErrKindInvalidSpectrogram, "spectrogram length is not a multiple of bins*2")
	}
	numFrames := len(spectrogram) / frameFloats
	if numFrames > MaxFrames {
		return nil, newStftError(ErrKindInvalidParam, "num_frames exceeds MaxFrames")
	}
	for _, x := range spectrogram {
		if !isFinite32(x) {
			return nil, newStftError(ErrKindInvalidSpectrogram, "spectrogram contains non-finite float")
		}
	}

	win := buildWindow(window, nf)
	out := make([]float32, outLen)
	norm := make([]float32, outLen)
	hop64 := uint64(hopLength)
	outLen64 := uint64(outLen)

	for m := 0; m < numFrames; m++ {
		frameStartFloats := m * frameFloats
		frameSlice := spectrogram[frameStartFloats : frameStartFloats+frameFloats]
		frame, err := irfftScalar(frameSlice, nFFT)
		if err != nil {
			return nil, err
		}

		frameStartGlobal := uint64(m) * hop64
		if frameStartGlobal >= outLen64 {
			continue
		}
		startIdx := int(frameStartGlobal)
		for k := 0; k < nf; k++ {
			n := startIdx + k
			if n >= outLen {
				break
			}
			w := win[k]
			out[n] += frame[k] * w
			norm[n] += w * w
		}
	}

	for n := 0; n < outLen; n++ {
		if norm[n] > olaNormFloor {
			out[n] /= norm[n]
		}
		if !isFinite32(out[n]) {
			return nil, newStftError(ErrKindInvalidSpectrogram, "istft reconstruction overflowed")
		}
		out[n] = sanitizeFloat32(out[n])
	}
	return out, nil
}

// Spectrogram computes the power spectrogram |STFT|^2 as a flattened row-major
// [numFrames, nFFT/2 + 1] float32 buffer.
func Spectrogram(signal []float32, nFFT, hopLength uint32, window WindowType) ([]float32, error) {
	complexSpec, err := Stft(signal, nFFT, hopLength, window)
	if err != nil {
		return nil, err
	}
	bins := int(nFFT)/2 + 1
	frameFloats := bins * 2
	numFrames := len(complexSpec) / frameFloats
	outLen, ok := checkedMul(numFrames, bins)
	if !ok || outLen > MaxSamples {
		return nil, newStftError(ErrKindInvalidParam, "spectrogram output length overflow")
	}
	out := make([]float32, outLen)
	for m := 0; m < numFrames; m++ {
		frameOff := m * frameFloats
		outOff := m * bins
		for k := 0; k < bins; k++ {
			re := complexSpec[frameOff+2*k]
			im := complexSpec[frameOff+2*k+1]
			power := re*re + im*im
			if !isFinite32(power) {
				return nil, newStftError(ErrKindInvalidParam, "power spectrogram bin overflowed")
			}
			out[outOff+k] = sanitizeFloat32(power)
		}
	}
	return out, nil
}

// LogSpectrogram computes the natural log-power spectrogram ln(|STFT|^2 + 1e-10).
func LogSpectrogram(signal []float32, nFFT, hopLength uint32, window WindowType) ([]float32, error) {
	power, err := Spectrogram(signal, nFFT, hopLength, window)
	if err != nil {
		return nil, err
	}
	for i, v := range power {
		lp := float32(math.Log(float64(v) + logEps))
		if !isFinite32(lp) {
			return nil, newStftError(ErrKindInvalidParam, "log spectrogram bin became non-finite")
		}
		power[i] = sanitizeFloat32(lp)
	}
	return power, nil
}

func checkedMul(a, b int) (int, bool) {
	if a < 0 || b < 0 {
		return 0, false
	}
	if a == 0 || b == 0 {
		return 0, true
	}
	hi, lo := bits.Mul(uint(a), uint(b))
	if hi != 0 || lo > uint(math.MaxInt) {
		return 0, false
	}
	return int(lo), true
}

func isFinite32(v float32) bool {
	return !math.IsNaN(float64(v)) && !math.IsInf(float64(v), 0)
}

func sanitizeFloat32(v float32) float32 {
	if v == 0 || (v > -ftzThreshold && v < ftzThreshold) {
		return 0
	}
	return v
}
