package dspconv

import (
	"math"
	"strconv"
)

// GaussianBlurKernel constructs a normalized 1-D Gaussian blur kernel of
// odd length size and positive finite standard deviation sigma.
//
// Pass the returned kernel as both horizontalKernel and verticalKernel to
// SepConv2D for symmetric 2-D Gaussian blur. Rejects even/zero size,
// size > MaxKernelLen, non-finite or non-positive sigma, and sigma values that
// underflow 2*sigma^2 or overflow the normalization factor (CWE-20).
func GaussianBlurKernel(sigma float32, size uint32) ([]float32, error) {
	if size == 0 || size%2 == 0 {
		return nil, newConvError(ErrKindInvalidInput, "size must be odd and > 0; got "+strconv.FormatUint(uint64(size), 10))
	}
	if uint64(size) > uint64(MaxKernelLen) {
		return nil, newConvError(ErrKindInvalidInput, "size exceeds MaxKernelLen")
	}
	if !isFinite32(sigma) || sigma <= 0 {
		return nil, newConvError(ErrKindInvalidInput, "sigma must be positive and finite")
	}

	twoSigmaSq := 2.0 * sigma * sigma
	if !isFinite32(twoSigmaSq) || twoSigmaSq <= 0 {
		return nil, newConvError(ErrKindInvalidInput, "sigma underflows or overflows 2*sigma^2")
	}
	normPDF := float32(1.0) / (sigma * float32(math.Sqrt(2.0*math.Pi)))
	if !isFinite32(normPDF) {
		return nil, newConvError(ErrKindInvalidInput, "sigma overflows Gaussian normalization factor")
	}

	n := int(size)
	centre := float32(n-1) / 2.0
	k := make([]float32, n)
	var sum float32
	for i := 0; i < n; i++ {
		x := float32(i) - centre
		v := normPDF * float32(math.Exp(float64(-(x*x)/twoSigmaSq)))
		if !isFinite32(v) {
			return nil, newConvError(ErrKindInvalidInput, "Gaussian kernel tap became non-finite")
		}
		k[i] = v
		sum += v
	}
	if !isFinite32(sum) || sum <= 0 {
		return nil, newConvError(ErrKindInvalidInput, "Gaussian kernel sum is non-positive or non-finite")
	}
	for i := 0; i < n; i++ {
		v := k[i] / sum
		if !isFinite32(v) {
			return nil, newConvError(ErrKindInvalidInput, "normalized Gaussian kernel tap became non-finite")
		}
		k[i] = sanitizeFloat32(v)
	}
	return k, nil
}

// BoxBlurKernel constructs a normalized 1-D uniform box-blur kernel of
// length size (> 0 and <= MaxKernelLen), with each tap equal to 1/size.
func BoxBlurKernel(size uint32) ([]float32, error) {
	if size == 0 {
		return nil, newConvError(ErrKindInvalidInput, "size must be > 0")
	}
	if uint64(size) > uint64(MaxKernelLen) {
		return nil, newConvError(ErrKindInvalidInput, "size exceeds MaxKernelLen")
	}
	n := int(size)
	v := sanitizeFloat32(float32(1.0) / float32(n))
	k := make([]float32, n)
	for i := 0; i < n; i++ {
		k[i] = v
	}
	return k, nil
}

// SobelXKernel returns the canonical 3x3 row-major Sobel horizontal-gradient
// kernel [-1, 0, 1; -2, 0, 2; -1, 0, 1].
func SobelXKernel() []float32 {
	return []float32{-1, 0, 1, -2, 0, 2, -1, 0, 1}
}

// SobelYKernel returns the canonical 3x3 row-major Sobel vertical-gradient
// kernel [-1, -2, -1; 0, 0, 0; 1, 2, 1].
func SobelYKernel() []float32 {
	return []float32{-1, -2, -1, 0, 0, 0, 1, 2, 1}
}

// LaplacianKernel returns the canonical 3x3 4-connected discrete Laplacian
// kernel [0, 1, 0; 1, -4, 1; 0, 1, 0].
func LaplacianKernel() []float32 {
	return []float32{0, 1, 0, 1, -4, 1, 0, 1, 0}
}

// SharpenKernel returns the 3x3 row-major sharpen kernel
// [0, -amount, 0; -amount, 1 + 4*amount, -amount; 0, -amount, 0].
// Rejects non-finite amount and values where 1 + 4*amount overflows float32.
func SharpenKernel(amount float32) ([]float32, error) {
	if !isFinite32(amount) {
		return nil, newConvError(ErrKindInvalidInput, "amount must be finite")
	}
	c := float32(1.0) + float32(4.0)*amount
	neg := sanitizeFloat32(-amount)
	if !isFinite32(c) || !isFinite32(neg) {
		return nil, newConvError(ErrKindInvalidInput, "amount overflows sharpen centre tap")
	}
	return []float32{
		0, neg, 0,
		neg, sanitizeFloat32(c), neg,
		0, neg, 0,
	}, nil
}
