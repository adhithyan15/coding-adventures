// Package dspdct implements 1-D and 2-D Discrete Cosine Transforms (Types I-IV)
// for the DSP02 layer.
//
// # The central idea
//
// Every classical DCT (Types I through IV) is a real-valued linear transform
// that reduces cleanly to an O(N log N) Fast Fourier Transform:
//
//   - DCT-I (N >= 2): symmetric length-2(N-1) even extension -> real FFT.
//   - DCT-II (N >= 1): Makhoul even/reversed-odd pre-shuffle -> length-N FFT
//     + half-sample phase twiddle.  This is the canonical JPEG / MFCC DCT.
//   - DCT-III (N >= 1): inverse Makhoul complex sequence -> length-N IFFT +
//     un-shuffle.  Under Ortho normalization, DCT-III is the exact inverse
//     of DCT-II.
//   - DCT-IV (N >= 1): length-2N odd-frequency FFT via pre-modulation
//     exp(-i*pi*n/(2N)) and post-twiddle exp(-i*pi*(2k+1)/(4N)).
//
// This module embeds minimal iterative radix-2 and Bluestein FFT helpers so it
// remains a standalone leaf Go module with zero external dependencies.
//
// # Safety invariants
//
//   - CWE-400 resource caps: MaxDCTLen (2^20 = 1,048,576) and MaxSamples
//     (2^24 = 16,777,216) enforced before allocation.
//   - CWE-190 integer overflow guards: checkedMul before make().
//   - CWE-369 division-by-zero guards: N >= 2 for Type I, N >= 1 for II/III/IV,
//     non-zero dimensions for 2-D transforms.
//   - CWE-20 / IEEE 754 hygiene: NaN and Inf inputs are rejected, overflows
//     fail closed, and outputs flush denormals below 1e-30 (FTZ) and normalize
//     -0.0 to +0.0.
//   - CWE-674 / CWE-835: all FFT and DCT paths are strictly iterative.
package dspdct

import (
	"errors"
	"fmt"
	"math"
)

// Resource-bounding constants matching dsp-dct.warrant and the Rust dsp-dct
// reference crate (CWE-400).
const (
	// MaxDCTLen is the maximum 1-D transform length or 2-D axis size (2^20).
	MaxDCTLen = 1 << 20

	// MaxSamples is the maximum scalar sample count across 1-D or 2-D buffers (2^24).
	MaxSamples = 1 << 24

	// MaxSignalBytes is the maximum byte length for float32 warrant buffers
	// (MaxSamples * 4 = 67,108,864 bytes).
	MaxSignalBytes = MaxSamples * 4

	// DenormalThreshold is the flush-to-zero (FTZ) floor applied to outputs.
	DenormalThreshold = 1e-30
)

// ErrorCode classifies DCT failures to match dsp-dct.warrant's DctError sum.
type ErrorCode int

const (
	// ErrCodeInvalidInput corresponds to DctError.INVALID_INPUT.
	ErrCodeInvalidInput ErrorCode = iota + 1
	// ErrCodeEmptyInput corresponds to DctError.EMPTY_INPUT.
	ErrCodeEmptyInput
	// ErrCodeFFTError corresponds to DctError.FFT_ERROR.
	ErrCodeFFTError
)

// Sentinel errors for use with errors.Is.
var (
	ErrInvalidInput = errors.New("dspdct: invalid input")
	ErrEmptyInput   = errors.New("dspdct: empty input")
	ErrFFTError     = errors.New("dspdct: FFT failure")
)

// DctError is the structured error returned by every fallible primitive in
// dspdct.  It supports both errors.Is and errors.As.
type DctError struct {
	Code    ErrorCode
	Message string
}

// Error formats the error in human-readable form.
func (e *DctError) Error() string {
	if e == nil {
		return "<nil>"
	}
	switch e.Code {
	case ErrCodeEmptyInput:
		return "DCT requires at least one sample"
	case ErrCodeFFTError:
		return fmt.Sprintf("FFT failure: %s", e.Message)
	default:
		return fmt.Sprintf("invalid input: %s", e.Message)
	}
}

// Is allows errors.Is(err, ErrInvalidInput), ErrEmptyInput, and ErrFFTError.
func (e *DctError) Is(target error) bool {
	if e == nil {
		return false
	}
	switch target {
	case ErrInvalidInput:
		return e.Code == ErrCodeInvalidInput
	case ErrEmptyInput:
		return e.Code == ErrCodeEmptyInput
	case ErrFFTError:
		return e.Code == ErrCodeFFTError
	default:
		return false
	}
}

func errInvalid(msg string) error {
	return &DctError{Code: ErrCodeInvalidInput, Message: msg}
}

func errInvalidf(format string, args ...any) error {
	return &DctError{Code: ErrCodeInvalidInput, Message: fmt.Sprintf(format, args...)}
}

func errEmpty() error {
	return &DctError{Code: ErrCodeEmptyInput, Message: "DCT requires at least one sample"}
}

func errFFT(msg string) error {
	return &DctError{Code: ErrCodeFFTError, Message: msg}
}

func errFFTf(format string, args ...any) error {
	return &DctError{Code: ErrCodeFFTError, Message: fmt.Sprintf(format, args...)}
}

// DctType selects one of the four classical Discrete Cosine Transform variants.
// Numeric values match dsp-dct.warrant's Nat encoding (1..4).
type DctType uint64

const (
	// DctTypeI computes the even-endpoint-unrepeated DCT-I (requires N >= 2).
	DctTypeI DctType = 1
	// DctTypeII computes the canonical forward DCT (JPEG, MFCC, scipy default).
	DctTypeII DctType = 2
	// DctTypeIII computes the inverse of DCT-II under DctNormOrtho.
	DctTypeIII DctType = 3
	// DctTypeIV computes the self-inverse half-shifted DCT-IV (MDCT building block).
	DctTypeIV DctType = 4
)

// Valid reports whether t is one of DctTypeI..DctTypeIV.
func (t DctType) Valid() bool {
	return t >= DctTypeI && t <= DctTypeIV
}

// String returns the canonical Roman-numeral name.
func (t DctType) String() string {
	switch t {
	case DctTypeI:
		return "DCT-I"
	case DctTypeII:
		return "DCT-II"
	case DctTypeIII:
		return "DCT-III"
	case DctTypeIV:
		return "DCT-IV"
	default:
		return fmt.Sprintf("DctType(%d)", uint64(t))
	}
}

// DctNorm selects the normalization convention matching dsp-dct.warrant's Nat
// encoding (0 = None, 1 = Ortho).
type DctNorm uint64

const (
	// DctNormNone produces the unnormalized cosine sum matching scipy(norm=None).
	DctNormNone DctNorm = 0
	// DctNormOrtho produces the orthonormal unitary transform matching scipy(norm='ortho').
	DctNormOrtho DctNorm = 1
)

// Valid reports whether n is DctNormNone or DctNormOrtho.
func (n DctNorm) Valid() bool {
	return n == DctNormNone || n == DctNormOrtho
}

// String returns the canonical normalization name.
func (n DctNorm) String() string {
	switch n {
	case DctNormNone:
		return "none"
	case DctNormOrtho:
		return "ortho"
	default:
		return fmt.Sprintf("DctNorm(%d)", uint64(n))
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

// validateFinite rejects any slice containing NaN or +-Inf.
func validateFinite(data []float32) error {
	for i, v := range data {
		if !isFinite32(v) {
			return errInvalidf("input contains non-finite float (NaN or Inf) at index %d", i)
		}
	}
	return nil
}

// flushDenormal32 checks finiteness, flushes values below DenormalThreshold
// (1e-30) to +0.0, and canonicalizes -0.0 to +0.0.
func flushDenormal32(v float32) (float32, error) {
	f := float64(v)
	if math.IsNaN(f) || math.IsInf(f, 0) {
		return 0, errInvalid("DCT computation overflowed to non-finite float")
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
