// Package dspconv implements DSP04 same-size 1-D, 2-D, and separable
// convolution with explicit boundary extension modes plus canonical image
// filter design helpers.
//
// # Design and Invariants
//
// Unlike "full" FIR convolution (which returns length N + K - 1), DSP04
// convolution returns a buffer of the exact same shape as the input signal or
// row-major [H, W] image.  The kernel centre lands at index K / 2 (integer
// division, picking the upper centre for even kernel lengths) so that a
// centred delta kernel [0, 1, 0] is the identity under every boundary mode.
//
// Every public entry point obeys strict defensive boundaries:
//
//  1. Upfront capacity caps (MaxSamples, MaxKernelLen) and checked integer
//     multiplication before any heap allocation (CWE-190, CWE-400).
//  2. Non-finite inputs (NaN, +/-Inf) and non-finite intermediate sums are
//     rejected with explicit typed errors (*ConvError).
//  3. Outputs flush denormal/near-zero magnitudes (< 1e-30) to +0.0 and
//     canonicalize -0.0 to +0.0 so downstream DSP stages never encounter
//     subnormal performance cliffs or negative-zero bit patterns.
//  4. Execution is strictly iterative (zero recursion, CWE-674) and uses zero
//     unsafe, reflection, or host OS calls.
package dspconv

import (
	"errors"
	"math"
	"math/bits"
	"strconv"
)

const (
	// MaxSamples caps the number of float32 samples in a 1-D signal or 2-D
	// image (16,777,216 samples = 64 MiB of float32, matching dsp-conv.warrant).
	MaxSamples = 1 << 24

	// MaxKernelLen caps the number of float32 taps in a 1-D or 2-D kernel
	// (1,048,576 taps = 4 MiB of float32, matching dsp-conv.warrant).
	MaxKernelLen = 1 << 20

	// ftzThreshold flushes float32 subnormals and near-zero noise to +0.0.
	ftzThreshold = float32(1e-30)
)

// BoundaryMode selects how signal or image indices outside [0, N) are
// extended during sliding-window convolution.
type BoundaryMode uint8

const (
	// BoundaryZero pads out-of-bounds indices with 0.0 (scipy mode='constant').
	BoundaryZero BoundaryMode = iota
	// BoundaryReplicate clamps indices to [0, N-1] (scipy mode='nearest').
	BoundaryReplicate
	// BoundaryReflect mirrors indices across boundaries: -1 -> 1, N -> N-2
	// (scipy mode='reflect').
	BoundaryReflect
	// BoundaryWrap wraps indices periodically modulo N (scipy mode='wrap').
	BoundaryWrap
)

// IsValid reports whether m is one of the four defined boundary modes.
func (m BoundaryMode) IsValid() bool {
	return m <= BoundaryWrap
}

// String returns the canonical human-readable name of m.
func (m BoundaryMode) String() string {
	switch m {
	case BoundaryZero:
		return "Zero"
	case BoundaryReplicate:
		return "Replicate"
	case BoundaryReflect:
		return "Reflect"
	case BoundaryWrap:
		return "Wrap"
	default:
		return "BoundaryMode(" + strconv.Itoa(int(m)) + ")"
	}
}

// ErrorKind classifies convolution errors, matching ConvError in
// dsp-conv.warrant and the Rust dsp-conv crate.
type ErrorKind uint8

const (
	// ErrKindEmptySignal indicates an empty 1-D signal slice.
	ErrKindEmptySignal ErrorKind = iota + 1
	// ErrKindEmptyKernel indicates an empty kernel or zero kernel dimension.
	ErrKindEmptyKernel
	// ErrKindImageSizeMismatch indicates empty/zero image dimensions, overflow,
	// or slice length != H * W (or KH * KW).
	ErrKindImageSizeMismatch
	// ErrKindKernelTooLarge indicates a kernel dimension exceeding the image.
	ErrKindKernelTooLarge
	// ErrKindInvalidInput indicates non-finite floats, invalid mode/params, or
	// exceeding MaxSamples / MaxKernelLen.
	ErrKindInvalidInput
)

// Sentinel errors returned (wrapped by *ConvError) for errors.Is matching.
var (
	ErrEmptySignal       = errors.New("convolution signal must be non-empty")
	ErrEmptyKernel       = errors.New("convolution kernel must be non-empty")
	ErrImageSizeMismatch = errors.New("image size mismatch")
	ErrKernelTooLarge    = errors.New("kernel too large")
	ErrInvalidInput      = errors.New("invalid input")
)

// ConvError is the structured error returned by all dspconv operations.
type ConvError struct {
	Kind    ErrorKind
	Message string
}

// Error implements the error interface.
func (e *ConvError) Error() string {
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
func (e *ConvError) Unwrap() error {
	if e == nil {
		return ErrInvalidInput
	}
	switch e.Kind {
	case ErrKindEmptySignal:
		return ErrEmptySignal
	case ErrKindEmptyKernel:
		return ErrEmptyKernel
	case ErrKindImageSizeMismatch:
		return ErrImageSizeMismatch
	case ErrKindKernelTooLarge:
		return ErrKernelTooLarge
	default:
		return ErrInvalidInput
	}
}

func newConvError(kind ErrorKind, msg string) error {
	return &ConvError{Kind: kind, Message: msg}
}

// Conv1D computes same-size 1-D convolution of signal with kernel under mode.
// Output length equals len(signal). The kernel centre is len(kernel) / 2.
func Conv1D(signal, kernel []float32, mode BoundaryMode) ([]float32, error) {
	if len(signal) == 0 {
		return nil, newConvError(ErrKindEmptySignal, "")
	}
	if len(kernel) == 0 {
		return nil, newConvError(ErrKindEmptyKernel, "")
	}
	if !mode.IsValid() {
		return nil, newConvError(ErrKindInvalidInput, "unknown boundary mode "+strconv.Itoa(int(mode)))
	}
	if len(signal) > MaxSamples {
		return nil, newConvError(ErrKindInvalidInput, "signal length "+strconv.Itoa(len(signal))+" exceeds MaxSamples")
	}
	if len(kernel) > MaxKernelLen {
		return nil, newConvError(ErrKindInvalidInput, "kernel length "+strconv.Itoa(len(kernel))+" exceeds MaxKernelLen")
	}
	if err := validateFiniteSlice(signal, "signal"); err != nil {
		return nil, err
	}
	if err := validateFiniteSlice(kernel, "kernel"); err != nil {
		return nil, err
	}

	out := make([]float32, len(signal))
	if err := conv1dInto(out, signal, kernel, mode); err != nil {
		return nil, err
	}
	return out, nil
}

// conv1dInto computes same-size 1-D convolution of signal with kernel into dst.
// Caller must guarantee len(dst) == len(signal), 1 <= len(signal) <= MaxSamples,
// 1 <= len(kernel) <= MaxKernelLen, valid mode, and finite inputs.
func conv1dInto(dst, signal, kernel []float32, mode BoundaryMode) error {
	n := len(signal)
	centre := len(kernel) / 2
	for i := 0; i < n; i++ {
		var acc float32
		for j, tap := range kernel {
			srcIdx := i + centre - j
			v := sampleAt(signal, srcIdx, mode)
			acc += tap * v
		}
		if !isFinite32(acc) {
			return newConvError(ErrKindInvalidInput, "convolution output overflowed to non-finite float")
		}
		dst[i] = sanitizeFloat32(acc)
	}
	return nil
}

// Conv2D computes same-size 2-D convolution on a row-major [H, W] image with a
// row-major [KH, KW] kernel under mode.
//
// Kernel centre is (KH/2, KW/2), matching scipy.ndimage.convolve. Requires
// KH <= imageHeight and KW <= imageWidth.
func Conv2D(
	image, kernel []float32,
	imageHeight, imageWidth, kernelHeight, kernelWidth uint32,
	mode BoundaryMode,
) ([]float32, error) {
	if imageHeight == 0 || imageWidth == 0 || len(image) == 0 {
		return nil, newConvError(ErrKindImageSizeMismatch, "image dimensions and length must be non-zero")
	}
	if len(kernel) == 0 || kernelHeight == 0 || kernelWidth == 0 {
		return nil, newConvError(ErrKindEmptyKernel, "")
	}
	if !mode.IsValid() {
		return nil, newConvError(ErrKindInvalidInput, "unknown boundary mode "+strconv.Itoa(int(mode)))
	}
	if len(image) > MaxSamples {
		return nil, newConvError(ErrKindInvalidInput, "image length exceeds MaxSamples")
	}
	if len(kernel) > MaxKernelLen {
		return nil, newConvError(ErrKindInvalidInput, "kernel length exceeds MaxKernelLen")
	}

	h, w := int(imageHeight), int(imageWidth)
	kh, kw := int(kernelHeight), int(kernelWidth)
	if uint64(imageHeight) > uint64(MaxSamples) || uint64(imageWidth) > uint64(MaxSamples) {
		return nil, newConvError(ErrKindInvalidInput, "image dimension exceeds MaxSamples")
	}
	expectedImageLen, ok := checkedMul(h, w)
	if !ok {
		return nil, newConvError(ErrKindImageSizeMismatch, "image dimensions overflow")
	}
	if expectedImageLen > MaxSamples {
		return nil, newConvError(ErrKindInvalidInput, "image size exceeds MaxSamples")
	}
	if len(image) != expectedImageLen {
		return nil, newConvError(ErrKindImageSizeMismatch, "image length does not match H*W")
	}

	if uint64(kernelHeight) > uint64(MaxKernelLen) || uint64(kernelWidth) > uint64(MaxKernelLen) {
		return nil, newConvError(ErrKindInvalidInput, "kernel dimension exceeds MaxKernelLen")
	}
	expectedKernelLen, ok := checkedMul(kh, kw)
	if !ok {
		return nil, newConvError(ErrKindImageSizeMismatch, "kernel dimensions overflow")
	}
	if expectedKernelLen > MaxKernelLen {
		return nil, newConvError(ErrKindInvalidInput, "kernel size exceeds MaxKernelLen")
	}
	if len(kernel) != expectedKernelLen {
		return nil, newConvError(ErrKindImageSizeMismatch, "kernel length does not match KH*KW")
	}

	if err := validateFiniteSlice(image, "image"); err != nil {
		return nil, err
	}
	if err := validateFiniteSlice(kernel, "kernel"); err != nil {
		return nil, err
	}
	if kh > h || kw > w {
		return nil, newConvError(ErrKindKernelTooLarge, "kernel dimensions exceed image dimensions")
	}

	ch := kh / 2
	cw := kw / 2
	out := make([]float32, expectedImageLen)

	for r := 0; r < h; r++ {
		for c := 0; c < w; c++ {
			var acc float32
			for kr := 0; kr < kh; kr++ {
				row, okRow := extendIndex(r+ch-kr, h, mode)
				if !okRow {
					continue
				}
				rowOff := row * w
				kerOff := kr * kw
				for kc := 0; kc < kw; kc++ {
					col, okCol := extendIndex(c+cw-kc, w, mode)
					if !okCol {
						continue
					}
					acc += image[rowOff+col] * kernel[kerOff+kc]
				}
			}
			if !isFinite32(acc) {
				return nil, newConvError(ErrKindInvalidInput, "2-D convolution output overflowed to non-finite float")
			}
			out[r*w+c] = sanitizeFloat32(acc)
		}
	}
	return out, nil
}

// SepConv2D computes same-size separable 2-D convolution: horizontalKernel
// across each row of the [H, W] image followed by verticalKernel down each
// column. Equivalent to Conv2D with outerProduct(verticalKernel, horizontalKernel)
// in O(H * W * (KH + KW)) time.
func SepConv2D(
	image, horizontalKernel, verticalKernel []float32,
	imageHeight, imageWidth uint32,
	mode BoundaryMode,
) ([]float32, error) {
	if imageHeight == 0 || imageWidth == 0 || len(image) == 0 {
		return nil, newConvError(ErrKindImageSizeMismatch, "image dimensions and length must be non-zero")
	}
	if len(horizontalKernel) == 0 || len(verticalKernel) == 0 {
		return nil, newConvError(ErrKindEmptyKernel, "")
	}
	if !mode.IsValid() {
		return nil, newConvError(ErrKindInvalidInput, "unknown boundary mode "+strconv.Itoa(int(mode)))
	}
	if len(image) > MaxSamples {
		return nil, newConvError(ErrKindInvalidInput, "image length exceeds MaxSamples")
	}
	if uint64(imageHeight) > uint64(MaxSamples) || uint64(imageWidth) > uint64(MaxSamples) {
		return nil, newConvError(ErrKindInvalidInput, "image dimension exceeds MaxSamples")
	}
	h, w := int(imageHeight), int(imageWidth)
	expectedImageLen, ok := checkedMul(h, w)
	if !ok {
		return nil, newConvError(ErrKindImageSizeMismatch, "image dimensions overflow")
	}
	if expectedImageLen > MaxSamples {
		return nil, newConvError(ErrKindInvalidInput, "image size exceeds MaxSamples")
	}
	if len(horizontalKernel) > MaxKernelLen || len(verticalKernel) > MaxKernelLen {
		return nil, newConvError(ErrKindInvalidInput, "separable kernel length exceeds MaxKernelLen")
	}
	if err := validateFiniteSlice(image, "image"); err != nil {
		return nil, err
	}
	if err := validateFiniteSlice(horizontalKernel, "horizontalKernel"); err != nil {
		return nil, err
	}
	if err := validateFiniteSlice(verticalKernel, "verticalKernel"); err != nil {
		return nil, err
	}
	if len(image) != expectedImageLen {
		return nil, newConvError(ErrKindImageSizeMismatch, "image length does not match H*W")
	}
	if len(horizontalKernel) > w {
		return nil, newConvError(ErrKindKernelTooLarge, "horizontal kernel length exceeds image width")
	}
	if len(verticalKernel) > h {
		return nil, newConvError(ErrKindKernelTooLarge, "vertical kernel length exceeds image height")
	}

	// Pass 1: horizontal 1-D convolution across each row.
	intermediate := make([]float32, expectedImageLen)
	for r := 0; r < h; r++ {
		rowStart := r * w
		rowEnd := rowStart + w
		if err := conv1dInto(intermediate[rowStart:rowEnd], image[rowStart:rowEnd], horizontalKernel, mode); err != nil {
			return nil, err
		}
	}

	// Pass 2: vertical 1-D convolution down each column using reusable scratch buffers.
	out := make([]float32, expectedImageLen)
	colIn := make([]float32, h)
	colOut := make([]float32, h)
	for c := 0; c < w; c++ {
		for r := 0; r < h; r++ {
			colIn[r] = intermediate[r*w+c]
		}
		if err := conv1dInto(colOut, colIn, verticalKernel, mode); err != nil {
			return nil, err
		}
		for r := 0; r < h; r++ {
			out[r*w+c] = colOut[r]
		}
	}
	return out, nil
}

// sampleAt reads signal[idx] extended according to mode.
func sampleAt(signal []float32, idx int, mode BoundaryMode) float32 {
	mapped, ok := extendIndex(idx, len(signal), mode)
	if !ok {
		return 0
	}
	return signal[mapped]
}

// extendIndex maps a possibly out-of-bounds index idx into [0, n) per mode,
// returning (0, false) for BoundaryZero when idx falls outside [0, n).
//
// Precondition: n >= 1.
func extendIndex(idx, n int, mode BoundaryMode) (int, bool) {
	if idx >= 0 && idx < n {
		return idx, true
	}
	switch mode {
	case BoundaryZero:
		return 0, false
	case BoundaryReplicate:
		if idx < 0 {
			return 0, true
		}
		return n - 1, true
	case BoundaryReflect:
		if n == 1 {
			return 0, true
		}
		// Euclidean modulo over the reflection period 2*(n-1) keeps negative
		// indices strictly within [0, 2*(n-1)) before folding [n, 2n-2] back.
		period := 2 * (n - 1)
		m := idx % period
		if m < 0 {
			m += period
		}
		if m >= n {
			m = period - m
		}
		return m, true
	case BoundaryWrap:
		m := idx % n
		if m < 0 {
			m += n
		}
		return m, true
	default:
		return 0, false
	}
}

// checkedMul multiplies two non-negative ints and returns (a*b, true), or
// (0, false) if either is negative or the product overflows int.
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

func validateFiniteSlice(xs []float32, label string) error {
	for i, x := range xs {
		if !isFinite32(x) {
			return newConvError(ErrKindInvalidInput, "non-finite float in "+label+" at index "+strconv.Itoa(i))
		}
	}
	return nil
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
