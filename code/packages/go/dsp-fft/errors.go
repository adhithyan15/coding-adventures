// Package dspfft implements Fast Fourier Transform (FFT / IFFT) and
// real-input spectrum (RFFT / IRFFT) primitives for the DSP01 layer.
//
// # The central idea
//
// Computing a length-N Discrete Fourier Transform directly from its definition
// takes N^2 complex multiplications and additions.  Two complementary
// decompositions bring that down to O(N log N) without recursion:
//
//  1. Radix-2 Cooley-Tukey decimation-in-time for power-of-two N: bit-reverse
//     the input array in place, then run log2(N) iterative butterfly stages.
//  2. Bluestein's chirp-z reduction for arbitrary N >= 1: rewrite n*k as
//     (n^2 + k^2 - (k - n)^2) / 2, turning any length-N DFT into a linear
//     convolution padded to M = nextPow2(2N - 1) and evaluated via three
//     radix-2 FFTs.
//
// # Memory layout and safety invariants
//
// Complex signals follow the DSP00 interleaved convention:
//
//	[re_0, im_0, re_1, im_1, ..., re_{N-1}, im_{N-1}]
//
// Every entry point enforces:
//   - CWE-400 resource caps: MaxFFTLen (2^20 = 1,048,576) and MaxSamples
//     (2^24 = 16,777,216) checked before any allocation.
//   - CWE-190 integer overflow guards: checkedMul before make().
//   - CWE-20 / IEEE 754 hygiene: NaN and Inf inputs are rejected, overflows
//     to non-finite values fail closed, and finite outputs flush denormals
//     below 1e-30 (FTZ) and normalize -0.0 to +0.0.
//   - CWE-674 / CWE-835: every algorithm is strictly iterative.
package dspfft

import (
	"errors"
	"fmt"
	"math"
)

// Resource-bounding constants matching dsp-fft.warrant and the Rust dsp-fft
// reference crate (CWE-400).
const (
	// MaxFFTLen is the maximum 1-D complex or real transform length (2^20).
	MaxFFTLen = 1 << 20

	// MaxSamples is the maximum scalar sample count across any buffer (2^24).
	MaxSamples = 1 << 24

	// MaxRealSignalBytes is the maximum byte length for real/general FFT warrant
	// signal buffers (MaxSamples * 4 = 67,108,864 bytes).
	MaxRealSignalBytes = MaxSamples * 4

	// MaxComplexBytes is the maximum byte length for complex spectrum warrant
	// buffers (MaxSamples * 8 = 134,217,728 bytes).
	MaxComplexBytes = MaxSamples * 8

	// DenormalThreshold is the flush-to-zero (FTZ) floor applied to outputs.
	DenormalThreshold = 1e-30
)

// ErrorCode classifies FFT failures to match dsp-fft.warrant's FftError sum.
type ErrorCode int

const (
	// ErrCodeInvalidInput corresponds to FftError.INVALID_INPUT.
	ErrCodeInvalidInput ErrorCode = iota + 1
	// ErrCodeNotPowerOfTwo corresponds to FftError.NOT_POWER_OF_TWO.
	ErrCodeNotPowerOfTwo
)

// Sentinel errors for use with errors.Is.
var (
	ErrInvalidInput  = errors.New("dspfft: invalid input")
	ErrNotPowerOfTwo = errors.New("dspfft: length is not a power of two")
)

// FftError is the structured error returned by every fallible primitive in
// dspfft.  It supports both errors.Is (against ErrInvalidInput /
// ErrNotPowerOfTwo) and errors.As (to inspect Code, Message, and Length).
type FftError struct {
	Code    ErrorCode
	Message string
	Length  int
}

// Error formats the error in human-readable form.
func (e *FftError) Error() string {
	if e == nil {
		return "<nil>"
	}
	switch e.Code {
	case ErrCodeNotPowerOfTwo:
		return fmt.Sprintf("not power of two: FFT length %d is not a power of two", e.Length)
	default:
		return fmt.Sprintf("invalid input: %s", e.Message)
	}
}

// Is allows errors.Is(err, ErrInvalidInput) and errors.Is(err, ErrNotPowerOfTwo).
func (e *FftError) Is(target error) bool {
	if e == nil {
		return false
	}
	switch target {
	case ErrInvalidInput:
		return e.Code == ErrCodeInvalidInput
	case ErrNotPowerOfTwo:
		return e.Code == ErrCodeNotPowerOfTwo
	default:
		return false
	}
}

func errInvalid(msg string) error {
	return &FftError{Code: ErrCodeInvalidInput, Message: msg}
}

func errInvalidf(format string, args ...any) error {
	return &FftError{Code: ErrCodeInvalidInput, Message: fmt.Sprintf(format, args...)}
}

func errNotPow2(n int) error {
	return &FftError{
		Code:    ErrCodeNotPowerOfTwo,
		Message: fmt.Sprintf("FFT length %d is not a power of two", n),
		Length:  n,
	}
}

// Direction selects forward or inverse Fourier transform phase sign.
//
//   - Forward: exp(-2*pi*i * k * n / N), unscaled under NormBackward.
//   - Inverse: exp(+2*pi*i * k * n / N), scaled by 1/N under NormBackward.
type Direction uint8

const (
	Forward Direction = iota
	Inverse
)

// Valid reports whether d is a defined Direction value.
func (d Direction) Valid() bool {
	return d == Forward || d == Inverse
}

// String returns a human-readable direction name.
func (d Direction) String() string {
	switch d {
	case Forward:
		return "Forward"
	case Inverse:
		return "Inverse"
	default:
		return fmt.Sprintf("Direction(%d)", uint8(d))
	}
}

// NormMode selects the DSP01 normalization convention for forward/inverse pairs.
//
//	| Mode         | Forward scale | Inverse scale |
//	| ------------ | ------------- | ------------- |
//	| NormBackward | 1             | 1/N           |
//	| NormForward  | 1/N           | 1             |
//	| NormOrtho    | 1/sqrt(N)     | 1/sqrt(N)     |
type NormMode uint8

const (
	// NormBackward is the numpy/scipy/MATLAB/DSP01 V1 default: forward 1, inverse 1/N.
	NormBackward NormMode = iota
	// NormForward scales the forward transform by 1/N and leaves inverse unscaled.
	NormForward
	// NormOrtho makes both forward and inverse unitary (1/sqrt(N) each).
	NormOrtho
)

// Valid reports whether m is a defined NormMode value.
func (m NormMode) Valid() bool {
	return m == NormBackward || m == NormForward || m == NormOrtho
}

// String returns the canonical normalization name.
func (m NormMode) String() string {
	switch m {
	case NormBackward:
		return "backward"
	case NormForward:
		return "forward"
	case NormOrtho:
		return "ortho"
	default:
		return fmt.Sprintf("NormMode(%d)", uint8(m))
	}
}

// WindowType names the canonical taper windows used before spectral analysis.
type WindowType uint8

const (
	// WindowRectangular applies unit weight w[n] = 1.0 across all samples.
	WindowRectangular WindowType = iota
	// WindowHann applies w[n] = 0.5 * (1 - cos(2*pi*n / (N - 1))).
	WindowHann
	// WindowHamming applies w[n] = 0.54 - 0.46 * cos(2*pi*n / (N - 1)).
	WindowHamming
	// WindowBlackman applies w[n] = 0.42 - 0.5*cos(2*pi*n/(N-1)) + 0.08*cos(4*pi*n/(N-1)).
	WindowBlackman
)

// Valid reports whether w is a defined WindowType value.
func (w WindowType) Valid() bool {
	return w >= WindowRectangular && w <= WindowBlackman
}

// String returns the window's human-readable name.
func (w WindowType) String() string {
	switch w {
	case WindowRectangular:
		return "rectangular"
	case WindowHann:
		return "hann"
	case WindowHamming:
		return "hamming"
	case WindowBlackman:
		return "blackman"
	default:
		return fmt.Sprintf("WindowType(%d)", uint8(w))
	}
}

// checkedMul multiplies two non-negative ints, returning (0, false) on overflow
// or negative arguments (CWE-190).
func checkedMul(a, b int) (int, bool) {
	if a < 0 || b < 0 {
		return 0, false
	}
	if a == 0 || b == 0 {
		return 0, true
	}
	if a > math.MaxInt/b {
		return 0, false
	}
	return a * b, true
}

// isFinite32 reports whether v is neither NaN nor +-Inf.
func isFinite32(v float32) bool {
	f := float64(v)
	return !math.IsNaN(f) && !math.IsInf(f, 0)
}

// validateFinite rejects any buffer containing NaN or +-Inf.
func validateFinite(data []float32) error {
	for i, v := range data {
		if !isFinite32(v) {
			return errInvalidf("input contains non-finite float (NaN or Inf) at index %d", i)
		}
	}
	return nil
}

// flushDenormal32 checks finiteness, flushes subnormals/values below
// DenormalThreshold (1e-30) to +0.0, and canonicalizes -0.0 to +0.0.
func flushDenormal32(v float32) (float32, error) {
	f := float64(v)
	if math.IsNaN(f) || math.IsInf(f, 0) {
		return 0, errInvalid("computation overflowed to non-finite float")
	}
	if f == 0 || math.Abs(f) < DenormalThreshold {
		return 0, nil
	}
	return v, nil
}

// sanitizeSlice validates finiteness and flushes denormals / -0.0 in place.
func sanitizeSlice(buf []float32) error {
	for i, v := range buf {
		clean, err := flushDenormal32(v)
		if err != nil {
			return err
		}
		buf[i] = clean
	}
	return nil
}
