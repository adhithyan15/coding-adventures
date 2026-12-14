// Package dspcomplex implements ComplexTensor, the interleaved float32
// complex-number container for the DSP layer (DSP01 Phase 2 / DSP00).
//
// # Interleaved Storage Layout
//
// Per DSP00's complex-number convention, a length-N complex signal is stored
// as a contiguous float32 slice of length 2*N:
//
//	[re_0, im_0, re_1, im_1, ..., re_{N-1}, im_{N-1}]
//
// This matches the [N, 2] F32 tensor layout in matrix-ir so callers can hand
// the raw interleaved buffer directly to FFT and spectral kernels without
// re-packing.
//
// # Zero-CVE Defensive Engineering
//
//   - CWE-400 (Resource Exhaustion): Complex element count is bounded upfront by
//     MaxSamples (1 << 24 = 16,777,216 complex elements = 128 MiB interleaved).
//   - CWE-190 (Integer Overflow): Checked multiplication guards every buffer
//     capacity calculation prior to slice allocation.
//   - CWE-20 (Input Validation): Non-finite floats (NaN, +/-Inf) are rejected
//     fail-closed on every constructor and byte-level Warrant entry point.
//   - Finite & FTZ DSP Outputs: Magnitude uses float64 math.Hypot clamped to
//     math.MaxFloat32 so large finite pairs (e.g. 1e20 or MaxFloat32) never
//     overflow to +Inf, and computed DSP outputs flush denormals (|x| < 1e-30)
//     and -0.0 to +0.0.
//   - CWE-674 (Recursion Freedom): All operations are strictly iterative.
package dspcomplex

import (
	"encoding/binary"
	"errors"
	"fmt"
	"math"
	"slices"
	"strings"
)

// Defensive bounds and DSP output thresholds (CWE-400 / FTZ).
const (
	// MaxSamples caps the complex element count at 2^24 = 16,777,216
	// (128 MiB for interleaved float32 pairs) (CWE-400).
	MaxSamples int = 1 << 24

	// MaxRealBytes is the maximum byte length of a packed float32 real/imag
	// slice (16,777,216 * 4 = 67,108,864 bytes), matching dsp-complex.warrant.
	MaxRealBytes int = MaxSamples * 4

	// MaxInterleavedBytes is the maximum byte length of a packed interleaved
	// complex tensor (16,777,216 * 8 = 134,217,728 bytes), matching dsp-complex.warrant.
	MaxInterleavedBytes int = MaxSamples * 8

	// DenormalThreshold is the flush-to-zero (FTZ) threshold for DSP outputs.
	DenormalThreshold float32 = 1e-30
)

// Warrant sentinel errors matching dsp-complex.warrant (`ComplexError`).
var (
	// ErrInvalidInput corresponds to Warrant ComplexError.INVALID_INPUT.
	ErrInvalidInput = errors.New("invalid input")

	// ErrLengthMismatch corresponds to Warrant ComplexError.LENGTH_MISMATCH.
	ErrLengthMismatch = errors.New("length mismatch")

	// ErrOddInterleavedLength corresponds to Warrant ComplexError.ODD_INTERLEAVED_LENGTH.
	ErrOddInterleavedLength = errors.New("odd interleaved length")
)

// ComplexError is an errors.Is-compatible structured error returned by
// ComplexTensor constructors and Warrant byte operations.
type ComplexError struct {
	Kind   error
	Detail string
}

// Error formats the diagnostic message.
func (e *ComplexError) Error() string {
	if e == nil {
		return ""
	}
	return e.Detail
}

// Unwrap returns the underlying sentinel error for errors.Is matching.
func (e *ComplexError) Unwrap() error {
	if e == nil {
		return nil
	}
	return e.Kind
}

func newComplexError(kind error, format string, args ...any) error {
	return &ComplexError{
		Kind:   kind,
		Detail: fmt.Sprintf(format, args...),
	}
}

// DType mirrors the matrix-ir element data type tag for V1 interop.
type DType string

// DTypeF32 is the 32-bit IEEE float dtype used in V1 ComplexTensor.
const DTypeF32 DType = "F32"

// Shape mirrors the matrix-ir tensor shape ([N, 2]) for V1 interop.
type Shape struct {
	Dims []uint32
}

// ComplexTensor stores a complex-valued signal or spectrum as interleaved
// [re, im, re, im, ...] float32 pairs.
//
// Fields are unexported and all constructors/accessors copy slices defensively
// so ComplexTensor values are immutable and safe for concurrent reads.
type ComplexTensor struct {
	interleaved []float32
}

func isFinite32(v float32) bool {
	f := float64(v)
	return !math.IsNaN(f) && !math.IsInf(f, 0)
}

func normalizeZero32(v float32) float32 {
	if v == 0 {
		return 0.0
	}
	return v
}

func flushOutput32(v float32) float32 {
	if !isFinite32(v) {
		return 0.0
	}
	if v == 0 || math.Abs(float64(v)) < float64(DenormalThreshold) {
		return 0.0
	}
	return v
}

// TryFromReal constructs a ComplexTensor from a real-only float32 slice,
// zero-filling imaginary parts. Rejects slices exceeding MaxSamples or
// containing NaN/Inf. Never panics.
func TryFromReal(real []float32) (ComplexTensor, error) {
	if len(real) > MaxSamples {
		return ComplexTensor{}, newComplexError(
			ErrInvalidInput,
			"invalid input: real slice length %d exceeds MaxSamples (%d)",
			len(real), MaxSamples,
		)
	}
	if len(real) > math.MaxInt/2 {
		return ComplexTensor{}, newComplexError(
			ErrInvalidInput,
			"invalid input: interleaved buffer length overflow",
		)
	}
	for _, x := range real {
		if !isFinite32(x) {
			return ComplexTensor{}, newComplexError(
				ErrInvalidInput,
				"invalid input: input contains non-finite float (NaN or Inf)",
			)
		}
	}

	buf := make([]float32, len(real)*2)
	for i, x := range real {
		buf[2*i] = normalizeZero32(x)
		buf[2*i+1] = 0.0
	}
	return ComplexTensor{interleaved: buf}, nil
}

// FromReal constructs a ComplexTensor from a real-only float32 slice. Unlike the
// Rust panic-on-error convenience wrapper, Go FromReal is fallible and never
// panics on hostile inputs.
func FromReal(real []float32) (ComplexTensor, error) {
	return TryFromReal(real)
}

// FromRealImag constructs a ComplexTensor from separate real and imaginary
// float32 slices. Returns ErrLengthMismatch if lengths differ, or
// ErrInvalidInput if length exceeds MaxSamples or any element is non-finite.
func FromRealImag(real []float32, imag []float32) (ComplexTensor, error) {
	if len(real) != len(imag) {
		return ComplexTensor{}, newComplexError(
			ErrLengthMismatch,
			"real array has %d elements, imag has %d; must match",
			len(real), len(imag),
		)
	}
	if len(real) > MaxSamples {
		return ComplexTensor{}, newComplexError(
			ErrInvalidInput,
			"invalid input: array length %d exceeds MaxSamples (%d)",
			len(real), MaxSamples,
		)
	}
	if len(real) > math.MaxInt/2 {
		return ComplexTensor{}, newComplexError(
			ErrInvalidInput,
			"invalid input: interleaved buffer length overflow",
		)
	}
	for i := range real {
		if !isFinite32(real[i]) || !isFinite32(imag[i]) {
			return ComplexTensor{}, newComplexError(
				ErrInvalidInput,
				"invalid input: input contains non-finite float (NaN or Inf)",
			)
		}
	}

	buf := make([]float32, len(real)*2)
	for i := range real {
		buf[2*i] = normalizeZero32(real[i])
		buf[2*i+1] = normalizeZero32(imag[i])
	}
	return ComplexTensor{interleaved: buf}, nil
}

// FromInterleaved constructs a ComplexTensor from an interleaved [re, im, ...]
// float32 slice, copying defensively and validating even length, MaxSamples,
// and finiteness.
func FromInterleaved(data []float32) (ComplexTensor, error) {
	if len(data)%2 != 0 {
		return ComplexTensor{}, newComplexError(
			ErrOddInterleavedLength,
			"interleaved buffer has odd length %d; must be even",
			len(data),
		)
	}
	n := len(data) / 2
	if n > MaxSamples {
		return ComplexTensor{}, newComplexError(
			ErrInvalidInput,
			"invalid input: interleaved element count %d exceeds MaxSamples (%d)",
			n, MaxSamples,
		)
	}
	for _, x := range data {
		if !isFinite32(x) {
			return ComplexTensor{}, newComplexError(
				ErrInvalidInput,
				"invalid input: input contains non-finite float (NaN or Inf)",
			)
		}
	}

	buf := make([]float32, len(data))
	for i, x := range data {
		buf[i] = normalizeZero32(x)
	}
	return ComplexTensor{interleaved: buf}, nil
}

// FromInterleavedBytes decodes a little-endian float32 byte slice into a
// validated ComplexTensor.
func FromInterleavedBytes(data []byte) (ComplexTensor, error) {
	if len(data) > MaxInterleavedBytes {
		return ComplexTensor{}, newComplexError(
			ErrInvalidInput,
			"invalid input: byte length %d exceeds MaxInterleavedBytes (%d)",
			len(data), MaxInterleavedBytes,
		)
	}
	if len(data)%4 != 0 {
		return ComplexTensor{}, newComplexError(
			ErrInvalidInput,
			"invalid input: byte length %d is not a multiple of 4-byte float32",
			len(data),
		)
	}
	floatCount := len(data) / 4
	if floatCount%2 != 0 {
		return ComplexTensor{}, newComplexError(
			ErrOddInterleavedLength,
			"interleaved buffer has odd length %d; must be even",
			floatCount,
		)
	}

	buf := make([]float32, floatCount)
	for i := 0; i < floatCount; i++ {
		bits := binary.LittleEndian.Uint32(data[i*4 : i*4+4])
		v := math.Float32frombits(bits)
		if !isFinite32(v) {
			return ComplexTensor{}, newComplexError(
				ErrInvalidInput,
				"invalid input: input contains non-finite float (NaN or Inf)",
			)
		}
		buf[i] = normalizeZero32(v)
	}
	return ComplexTensor{interleaved: buf}, nil
}

// Len returns the number of complex elements (half the interleaved length).
func (t ComplexTensor) Len() int {
	return len(t.interleaved) / 2
}

// IsEmpty reports whether the tensor has zero complex elements.
func (t ComplexTensor) IsEmpty() bool {
	return len(t.interleaved) < 2
}

// AsInterleaved returns a defensive copy of the underlying interleaved buffer.
func (t ComplexTensor) AsInterleaved() []float32 {
	n := (len(t.interleaved) / 2) * 2
	if n == 0 {
		return []float32{}
	}
	out := make([]float32, n)
	copy(out, t.interleaved[:n])
	return out
}

// IntoInterleaved returns a defensive copy of the underlying interleaved buffer.
func (t ComplexTensor) IntoInterleaved() []float32 {
	return t.AsInterleaved()
}

// ToInterleavedBytes encodes the interleaved float32 pairs in canonical
// little-endian IEEE-754 byte order.
func (t ComplexTensor) ToInterleavedBytes() []byte {
	n := (len(t.interleaved) / 2) * 2
	out := make([]byte, n*4)
	for i := 0; i < n; i++ {
		binary.LittleEndian.PutUint32(out[i*4:i*4+4], math.Float32bits(normalizeZero32(t.interleaved[i])))
	}
	return out
}

// Real extracts the real components: [re_0, re_1, ..., re_{N-1}].
func (t ComplexTensor) Real() []float32 {
	n := len(t.interleaved) / 2
	out := make([]float32, n)
	for i := 0; i < n; i++ {
		out[i] = normalizeZero32(t.interleaved[2*i])
	}
	return out
}

// Imag extracts the imaginary components: [im_0, im_1, ..., im_{N-1}].
func (t ComplexTensor) Imag() []float32 {
	n := len(t.interleaved) / 2
	out := make([]float32, n)
	for i := 0; i < n; i++ {
		out[i] = normalizeZero32(t.interleaved[2*i+1])
	}
	return out
}

// Magnitude computes element-wise |z| = sqrt(re^2 + im^2) via float64
// math.Hypot to avoid intermediate overflow/underflow, clamps results above
// math.MaxFloat32 to remain finite, and flushes denormals (< 1e-30) and -0.0
// to +0.0.
func (t ComplexTensor) Magnitude() []float32 {
	n := len(t.interleaved) / 2
	out := make([]float32, n)
	for i := 0; i < n; i++ {
		re := float64(t.interleaved[2*i])
		im := float64(t.interleaved[2*i+1])
		mag64 := math.Hypot(re, im)
		if math.IsNaN(mag64) {
			out[i] = 0.0
			continue
		}
		if mag64 > math.MaxFloat32 {
			out[i] = math.MaxFloat32
			continue
		}
		out[i] = flushOutput32(float32(mag64))
	}
	return out
}

// Phase computes element-wise argument arg(z) = atan2(im, re) in radians,
// normalizing -0.0 and denormals (< 1e-30) to +0.0.
func (t ComplexTensor) Phase() []float32 {
	n := len(t.interleaved) / 2
	out := make([]float32, n)
	for i := 0; i < n; i++ {
		re := float64(normalizeZero32(t.interleaved[2*i]))
		im := float64(normalizeZero32(t.interleaved[2*i+1]))
		angle := math.Atan2(im, re)
		out[i] = flushOutput32(float32(angle))
	}
	return out
}

// Conjugate returns the element-wise complex conjugate (re, -im), normalizing
// -0.0 to +0.0 so conjugating a real zero yields +0.0.
func (t ComplexTensor) Conjugate() ComplexTensor {
	n := len(t.interleaved) / 2
	out := make([]float32, n*2)
	for i := 0; i < n; i++ {
		out[2*i] = normalizeZero32(t.interleaved[2*i])
		out[2*i+1] = normalizeZero32(-t.interleaved[2*i+1])
	}
	return ComplexTensor{interleaved: out}
}

// Equal reports whether two ComplexTensor values have identical element count
// and interleaved float32 components.
func (t ComplexTensor) Equal(other ComplexTensor) bool {
	n1 := (len(t.interleaved) / 2) * 2
	n2 := (len(other.interleaved) / 2) * 2
	return slices.Equal(t.interleaved[:n1], other.interleaved[:n2])
}

// MatrixShape returns the matrix-IR V1 interop shape [Len(), 2].
func (t ComplexTensor) MatrixShape() Shape {
	return Shape{Dims: []uint32{uint32(t.Len()), 2}}
}

// MatrixDType returns the matrix-IR V1 interop dtype (DTypeF32).
func (t ComplexTensor) MatrixDType() DType {
	return DTypeF32
}

// String formats a compact, truncated summary of the ComplexTensor showing its
// length and at most the first 4 complex pairs so large spectra do not flood
// logs.
func (t ComplexTensor) String() string {
	n := t.Len()
	maxShow := 4
	if n < maxShow {
		maxShow = n
	}
	var b strings.Builder
	fmt.Fprintf(&b, "ComplexTensor{len: %d, head: [", n)
	for i := 0; i < maxShow; i++ {
		if i > 0 {
			b.WriteString(", ")
		}
		fmt.Fprintf(&b, "(%g, %g)", normalizeZero32(t.interleaved[2*i]), normalizeZero32(t.interleaved[2*i+1]))
	}
	b.WriteString("]}")
	return b.String()
}

// ---------------------------------------------------------------------------
// Warrant Bytes-level entry points (dsp-complex.warrant)
// ---------------------------------------------------------------------------

// FromRealBytes implements the dsp-complex.warrant `from_real(real: Bytes)`
// operation over packed little-endian float32 bytes.
func FromRealBytes(real []byte) ([]byte, error) {
	if len(real) > MaxRealBytes {
		return nil, newComplexError(
			ErrInvalidInput,
			"invalid input: real byte length %d exceeds MaxRealBytes (%d)",
			len(real), MaxRealBytes,
		)
	}
	if len(real)%4 != 0 {
		return nil, newComplexError(
			ErrInvalidInput,
			"invalid input: real byte length %d is not a multiple of 4",
			len(real),
		)
	}
	n := len(real) / 4
	buf := make([]float32, n)
	for i := 0; i < n; i++ {
		v := math.Float32frombits(binary.LittleEndian.Uint32(real[i*4 : i*4+4]))
		if !isFinite32(v) {
			return nil, newComplexError(
				ErrInvalidInput,
				"invalid input: real bytes contain non-finite float (NaN or Inf)",
			)
		}
		buf[i] = v
	}
	t, err := TryFromReal(buf)
	if err != nil {
		return nil, err
	}
	return t.ToInterleavedBytes(), nil
}

// FromRealImagBytes implements the dsp-complex.warrant
// `from_real_imag(real: Bytes, imag: Bytes)` operation over packed little-endian
// float32 bytes.
func FromRealImagBytes(real []byte, imag []byte) ([]byte, error) {
	if len(real) != len(imag) {
		return nil, newComplexError(
			ErrLengthMismatch,
			"real byte length %d does not match imag byte length %d",
			len(real), len(imag),
		)
	}
	if len(real) > MaxRealBytes {
		return nil, newComplexError(
			ErrInvalidInput,
			"invalid input: byte length %d exceeds MaxRealBytes (%d)",
			len(real), MaxRealBytes,
		)
	}
	if len(real)%4 != 0 {
		return nil, newComplexError(
			ErrInvalidInput,
			"invalid input: byte length %d is not a multiple of 4",
			len(real),
		)
	}
	n := len(real) / 4
	re := make([]float32, n)
	im := make([]float32, n)
	for i := 0; i < n; i++ {
		rv := math.Float32frombits(binary.LittleEndian.Uint32(real[i*4 : i*4+4]))
		iv := math.Float32frombits(binary.LittleEndian.Uint32(imag[i*4 : i*4+4]))
		if !isFinite32(rv) || !isFinite32(iv) {
			return nil, newComplexError(
				ErrInvalidInput,
				"invalid input: bytes contain non-finite float (NaN or Inf)",
			)
		}
		re[i] = rv
		im[i] = iv
	}
	t, err := FromRealImag(re, im)
	if err != nil {
		return nil, err
	}
	return t.ToInterleavedBytes(), nil
}

// ConjugateBytes implements the dsp-complex.warrant `conjugate(tensor: Bytes)`
// operation over packed little-endian interleaved float32 bytes.
func ConjugateBytes(tensor []byte) ([]byte, error) {
	t, err := FromInterleavedBytes(tensor)
	if err != nil {
		return nil, err
	}
	return t.Conjugate().ToInterleavedBytes(), nil
}
