// Package dspwavelets implements 1-D and 2-D Discrete Wavelet Transforms (DWT /
// IDWT), Continuous Wavelet Transforms (CWT), band-unpacking utilities, and
// coefficient thresholding for the DSP layer (DSP06).
//
// # The Mallat Pyramid Algorithm
//
// For each decomposition level j in [1, J], one pass of forward DWT convolves
// the current approximation cA_{j-1} (starting with x = cA_0) with an analysis
// filter pair (h, g) and downsamples by 2 keeping odd indices (1, 3, 5, ...):
//
//	          +-- lowpass  h --> down2 --> cA_j (approximation)
//	cA_{j-1} -|
//	          +-- highpass g --> down2 --> cD_j (detail)
//
// Output coefficients are assembled in flattened coarsest-to-finest layout
// matching PyWavelets' wavedec convention:
//
//	[cA_J | cD_J | cD_{J-1} | ... | cD_1]
//
// # Synthesis and Perfect Reconstruction
//
// For orthogonal wavelets (Haar, Daubechies, Symlets, Coiflets), the synthesis
// step recovers cA_{j-1} of length targetLen directly from (cA_j, cD_j) using
// the analysis pair (h, g) via the Smith-Barnwell identity:
//
//	y[n] = sum_{i: n+i-1 even} (h[i] * cA[(n+i-1)/2] + g[i] * cD[(n+i-1)/2])
//
// # Continuous Wavelet Transform
//
// CWT evaluates scaleograms of shape [len(scales), len(signal)] iteratively
// without recursion for Morlet (omega_0 = 6.0, returning complex magnitude) and
// MexicanHat (Ricker) wavelets.
//
// # Zero-CVE Security Invariants
//
//   - CWE-20: Every floating-point input and output is checked for finiteness,
//     with denormals (< 1e-30) and -0.0 canonicalized to +0.0.
//   - CWE-190: Buffer sizes and strides are verified with checked arithmetic
//     prior to allocation.
//   - CWE-369: Zero and subnormal CWT scale reciprocals are rejected up front.
//   - CWE-400: Upfront MaxSamples (1<<24), MaxWaveletLevels (31), and
//     MaxScales (1024) caps bound heap memory.
//   - CWE-674 / CWE-835: Strictly iterative loops with zero recursion.
package dspwavelets

import (
	"errors"
	"fmt"
	"math"
)

const (
	// MaxSamples is the maximum supported signal, coefficient, or image pixel count (2^24 = 16,777,216).
	MaxSamples = 1 << 24

	// MaxWaveletLevels is the maximum supported decomposition depth.
	MaxWaveletLevels uint32 = 31

	// MaxScales is the maximum number of scales in a CWT call.
	MaxScales = 1024

	// SubnormalThreshold is the Flush-to-Zero (FTZ) threshold (1e-30).
	// Finite outputs with |x| < SubnormalThreshold or -0.0 are canonicalized to +0.0.
	SubnormalThreshold = 1e-30

	invSqrt2 = float32(math.Sqrt2 / 2.0)
	cwtOmega = float32(6.0)
)

// Sentinel errors compatible with errors.Is.
var (
	ErrEmptySignal         = errors.New("wavelet signal must be non-empty")
	ErrInvalidParam        = errors.New("invalid parameter")
	ErrSignalTooShort      = errors.New("signal too short")
	ErrInvalidCoefficients = errors.New("invalid coefficients")
	ErrFFT                 = errors.New("FFT failure")
)

// WaveletError is the typed error returned by all dspwavelets operations.
// It wraps one of the sentinel errors (ErrEmptySignal, ErrInvalidParam,
// ErrSignalTooShort, ErrInvalidCoefficients, ErrFFT) so callers can match
// with errors.Is or inspect details with errors.As.
type WaveletError struct {
	Kind    error
	Message string
}

// Error implements the error interface.
func (e *WaveletError) Error() string {
	if e == nil {
		return "<nil>"
	}
	if e.Kind == nil {
		if e.Message == "" {
			return "wavelet error"
		}
		return e.Message
	}
	if e.Message == "" {
		return e.Kind.Error()
	}
	return fmt.Sprintf("%s: %s", e.Kind.Error(), e.Message)
}

// Is reports whether target matches this WaveletError's Kind sentinel or a
// *WaveletError with a matching Kind. Nil receivers, nil targets, and nil Kinds
// never panic.
func (e *WaveletError) Is(target error) bool {
	if e == nil || target == nil {
		return false
	}
	if e.Kind != nil && errors.Is(e.Kind, target) {
		return true
	}
	t, ok := target.(*WaveletError)
	if !ok || t == nil {
		return false
	}
	return e.Kind != nil && t.Kind != nil && errors.Is(e.Kind, t.Kind)
}

// Unwrap returns the underlying sentinel error kind for errors.Is matching.
func (e *WaveletError) Unwrap() error {
	if e == nil {
		return nil
	}
	return e.Kind
}

func newErr(kind error, msg string) error {
	return &WaveletError{Kind: kind, Message: msg}
}

// WaveletKind identifies a wavelet family.
type WaveletKind uint8

const (
	WaveletKindHaar WaveletKind = iota
	WaveletKindDaubechies
	WaveletKindSymlets
	WaveletKindCoiflets
	WaveletKindBiorthogonal
	WaveletKindMorlet
	WaveletKindMexicanHat
)

// WaveletType selects a wavelet family and its order/vanishing-moment parameters.
type WaveletType struct {
	Kind     WaveletKind
	Order    uint32
	VMDecomp uint32
	VMRecon  uint32
}

// Haar returns the 2-tap Haar wavelet (Daubechies-1).
func Haar() WaveletType {
	return WaveletType{Kind: WaveletKindHaar}
}

// Daubechies returns the Daubechies wavelet with n vanishing moments (2n taps).
// Supported orders in V1: 2, 4, 6, 8.
func Daubechies(n uint32) WaveletType {
	return WaveletType{Kind: WaveletKindDaubechies, Order: n}
}

// Symlets returns the least-asymmetric Symlet wavelet with n vanishing moments.
// Supported orders in V1: 4.
func Symlets(n uint32) WaveletType {
	return WaveletType{Kind: WaveletKindSymlets, Order: n}
}

// Coiflets returns the Coiflet wavelet of order n.
// Supported orders in V1: 1.
func Coiflets(n uint32) WaveletType {
	return WaveletType{Kind: WaveletKindCoiflets, Order: n}
}

// Biorthogonal returns the biorthogonal wavelet selector (vmDecomp, vmRecon).
// Declared for DSP06 surface parity; DWT/IDWT reject Biorthogonal with ErrInvalidParam.
func Biorthogonal(vmDecomp, vmRecon uint32) WaveletType {
	return WaveletType{Kind: WaveletKindBiorthogonal, VMDecomp: vmDecomp, VMRecon: vmRecon}
}

// Morlet returns the complex Morlet CWT wavelet (omega_0 = 6.0).
func Morlet() WaveletType {
	return WaveletType{Kind: WaveletKindMorlet}
}

// MexicanHat returns the real Mexican hat (Ricker) CWT wavelet.
func MexicanHat() WaveletType {
	return WaveletType{Kind: WaveletKindMexicanHat}
}

// String returns a human-readable description of the wavelet selector.
func (w WaveletType) String() string {
	switch w.Kind {
	case WaveletKindHaar:
		return "Haar"
	case WaveletKindDaubechies:
		return fmt.Sprintf("Daubechies(%d)", w.Order)
	case WaveletKindSymlets:
		return fmt.Sprintf("Symlets(%d)", w.Order)
	case WaveletKindCoiflets:
		return fmt.Sprintf("Coiflets(%d)", w.Order)
	case WaveletKindBiorthogonal:
		return fmt.Sprintf("Biorthogonal(%d,%d)", w.VMDecomp, w.VMRecon)
	case WaveletKindMorlet:
		return "Morlet"
	case WaveletKindMexicanHat:
		return "MexicanHat"
	default:
		return fmt.Sprintf("WaveletKind(%d)", w.Kind)
	}
}

// WaveletBoundary selects the edge extension mode at signal boundaries.
type WaveletBoundary uint8

const (
	// BoundaryZero pads samples outside [0, N) with 0.
	BoundaryZero WaveletBoundary = iota
	// BoundaryReplicate clamps out-of-bounds indices to [0, N-1].
	BoundaryReplicate
	// BoundaryReflect mirrors without repeating the edge sample.
	BoundaryReflect
	// BoundarySymmetric mirrors repeating the edge sample.
	BoundarySymmetric
	// BoundaryPeriodic wraps indices modulo N.
	BoundaryPeriodic
)

// String returns the name of the boundary extension mode.
func (b WaveletBoundary) String() string {
	switch b {
	case BoundaryZero:
		return "Zero"
	case BoundaryReplicate:
		return "Replicate"
	case BoundaryReflect:
		return "Reflect"
	case BoundarySymmetric:
		return "Symmetric"
	case BoundaryPeriodic:
		return "Periodic"
	default:
		return fmt.Sprintf("WaveletBoundary(%d)", b)
	}
}

// Band selects either the coarsest approximation band or a detail band.
type Band uint8

const (
	// BandApproximation selects cA_J (only stored at level J).
	BandApproximation Band = iota
	// BandDetail selects cD_j at level j in [1, J].
	BandDetail
)

// DWT1D performs a forward 1-D discrete wavelet transform via the iterative
// Mallat pyramid algorithm, returning [cA_J | cD_J | cD_{J-1} | ... | cD_1].
func DWT1D(signal []float32, wavelet WaveletType, levels uint32, boundary WaveletBoundary) ([]float32, error) {
	if err := validateDWTInputs(signal, wavelet, levels, boundary); err != nil {
		return nil, err
	}
	h, g, err := analysisFilters(wavelet)
	if err != nil {
		return nil, err
	}

	current := make([]float32, len(signal))
	copy(current, signal)

	detailsReversed := make([][]float32, 0, int(levels))
	for level := uint32(0); level < levels; level++ {
		ca, cd, err := filterAndDownsample(current, h, g, boundary)
		if err != nil {
			return nil, err
		}
		detailsReversed = append(detailsReversed, cd)
		current = ca
	}

	totalLen := len(current)
	for _, d := range detailsReversed {
		var ok bool
		totalLen, ok = checkedAdd(totalLen, len(d))
		if !ok || totalLen > MaxSamples*2 {
			return nil, newErr(ErrInvalidParam, "DWT output length overflow")
		}
	}

	out := make([]float32, 0, totalLen)
	out = append(out, current...)
	for i := len(detailsReversed) - 1; i >= 0; i-- {
		out = append(out, detailsReversed[i]...)
	}
	return out, nil
}

// IDWT1D reverses DWT1D via the orthogonal synthesis filter bank, recovering
// a signal of outputLength samples.
func IDWT1D(coeffs []float32, wavelet WaveletType, levels uint32, boundary WaveletBoundary, outputLength uint32) ([]float32, error) {
	if len(coeffs) == 0 {
		return nil, newErr(ErrEmptySignal, "")
	}
	if outputLength == 0 {
		return nil, newErr(ErrInvalidParam, "output_length must be > 0")
	}
	if uint64(outputLength) > uint64(MaxSamples) {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("output_length %d exceeds MaxSamples %d", outputLength, MaxSamples))
	}
	if err := checkLevels(levels); err != nil {
		return nil, err
	}
	if len(coeffs) > MaxSamples {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("coeffs length %d exceeds MaxSamples %d", len(coeffs), MaxSamples))
	}
	for _, c := range coeffs {
		if !isFinite32(c) {
			return nil, newErr(ErrInvalidCoefficients, "coeffs contains non-finite floats (NaN or Inf)")
		}
	}
	if err := checkSupportedWavelet(wavelet); err != nil {
		return nil, err
	}
	if err := checkSupportedBoundary(boundary); err != nil {
		return nil, err
	}

	outLen := int(outputLength)
	levelLens := forwardLevelLengths(outLen, levels)
	coarsestCALen := levelLens[int(levels)]
	expectedTotal := coarsestCALen
	for j := 1; j <= int(levels); j++ {
		var ok bool
		expectedTotal, ok = checkedAdd(expectedTotal, levelLens[j])
		if !ok {
			return nil, newErr(ErrInvalidParam, "IDWT expected length overflow")
		}
	}
	if len(coeffs) != expectedTotal {
		return nil, newErr(ErrInvalidCoefficients, fmt.Sprintf(
			"coeffs length %d does not match expected %d for output_length=%d, levels=%d",
			len(coeffs), expectedTotal, outputLength, levels,
		))
	}

	hAna, gAna, err := analysisFilters(wavelet)
	if err != nil {
		return nil, err
	}

	offset := 0
	current := make([]float32, coarsestCALen)
	copy(current, coeffs[offset:offset+coarsestCALen])
	offset += coarsestCALen

	for j := int(levels); j >= 1; j-- {
		cdLen := levelLens[j]
		cd := coeffs[offset : offset+cdLen]
		offset += cdLen
		targetLen := levelLens[j-1]
		current, err = synthesizeOneLevel(current, cd, hAna, gAna, targetLen, boundary)
		if err != nil {
			return nil, err
		}
	}
	return current, nil
}

// SplitLevels returns the per-band start offsets in a flattened DWT1D buffer:
// [offset(cA_J), offset(cD_J), offset(cD_{J-1}), ..., offset(cD_1), totalLen].
func SplitLevels(coeffsLen, signalLen int, levels uint32) ([]int, error) {
	if signalLen <= 0 {
		return nil, newErr(ErrInvalidParam, "signal_len must be > 0")
	}
	if signalLen > MaxSamples {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("signal_len %d exceeds MaxSamples %d", signalLen, MaxSamples))
	}
	if coeffsLen < 0 {
		return nil, newErr(ErrInvalidParam, "coeffs_len must be >= 0")
	}
	if err := checkLevels(levels); err != nil {
		return nil, err
	}

	levelLens := forwardLevelLengths(signalLen, levels)
	coarsestCA := levelLens[int(levels)]
	expectedTotal := coarsestCA
	for j := 1; j <= int(levels); j++ {
		var ok bool
		expectedTotal, ok = checkedAdd(expectedTotal, levelLens[j])
		if !ok {
			return nil, newErr(ErrInvalidParam, "split_levels expected length overflow")
		}
	}
	if coeffsLen != expectedTotal {
		return nil, newErr(ErrInvalidCoefficients, fmt.Sprintf(
			"coeffs_len %d does not match expected %d for signal_len=%d, levels=%d",
			coeffsLen, expectedTotal, signalLen, levels,
		))
	}

	offsets := make([]int, 0, int(levels)+2)
	offsets = append(offsets, 0)
	off := coarsestCA
	for j := int(levels); j >= 1; j-- {
		offsets = append(offsets, off)
		var ok bool
		off, ok = checkedAdd(off, levelLens[j])
		if !ok {
			return nil, newErr(ErrInvalidParam, "split_levels offset overflow")
		}
	}
	offsets = append(offsets, off)
	return offsets, nil
}

// SliceLevel extracts a sub-slice of coeffs for (targetLevel, band).
func SliceLevel(coeffs []float32, signalLen int, levels, targetLevel uint32, band Band) ([]float32, error) {
	if band > BandDetail {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("unsupported band %d", band))
	}
	if targetLevel == 0 {
		return nil, newErr(ErrInvalidParam, "target_level must be >= 1")
	}
	if targetLevel > levels {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("target_level %d > levels %d", targetLevel, levels))
	}
	if band == BandApproximation && targetLevel != levels {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf(
			"approximation band is only stored at the coarsest level (j=%d); requested j=%d",
			levels, targetLevel,
		))
	}
	offsets, err := SplitLevels(len(coeffs), signalLen, levels)
	if err != nil {
		return nil, err
	}
	var start, end int
	if band == BandApproximation {
		start, end = offsets[0], offsets[1]
	} else {
		idx := int(levels-targetLevel) + 1
		start, end = offsets[idx], offsets[idx+1]
	}
	return coeffs[start:end:end], nil
}

// CWT computes the Continuous Wavelet Transform scaleogram of flattened shape
// [len(scales), len(signal)] for Morlet (magnitude) or MexicanHat (real).
// Evaluated strictly iteratively without recursion.
func CWT(signal, scales []float32, wavelet WaveletType) ([]float32, error) {
	if len(signal) == 0 {
		return nil, newErr(ErrEmptySignal, "")
	}
	if len(scales) == 0 {
		return nil, newErr(ErrInvalidParam, "scales must be non-empty")
	}
	if len(signal) > MaxSamples {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("signal length %d exceeds MaxSamples %d", len(signal), MaxSamples))
	}
	if len(scales) > MaxScales {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("scales length %d exceeds MaxScales %d", len(scales), MaxScales))
	}

	totalLen, ok := checkedMul(len(scales), len(signal))
	if !ok || totalLen > MaxSamples {
		return nil, newErr(ErrInvalidParam, "CWT output length exceeds MaxSamples")
	}

	for _, s := range scales {
		if !isFinite32(s) || s <= 0 {
			return nil, newErr(ErrInvalidParam, "scales must be positive, finite, and have finite reciprocals")
		}
		invS := float32(1.0) / s
		invSqrtS := float32(1.0 / math.Sqrt(float64(s)))
		if !isFinite32(invS) || !isFinite32(invSqrtS) {
			return nil, newErr(ErrInvalidParam, "scales must be positive, finite, and have finite reciprocals")
		}
	}
	for _, x := range signal {
		if !isFinite32(x) {
			return nil, newErr(ErrInvalidParam, "signal contains non-finite floats (NaN or Inf)")
		}
	}

	if wavelet.Kind != WaveletKindMorlet && wavelet.Kind != WaveletKindMexicanHat {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("CWT supports Morlet and MexicanHat wavelets only (got %s)", wavelet))
	}

	n := len(signal)
	out := make([]float32, 0, totalLen)
	piPowNegQuarter := float32(math.Pow(math.Pi, -0.25))

	switch wavelet.Kind {
	case WaveletKindMorlet:
		for _, s := range scales {
			invSqrtS := float32(1.0 / math.Sqrt(float64(s)))
			invS := float32(1.0) / s
			halfSupport := computeHalfSupport(s, n)

			for i := 0; i < n; i++ {
				var reAcc, imAcc float32
				startK := maxInt(0, i-halfSupport)
				endK := minInt(n-1, i+halfSupport)

				for k := startK; k <= endK; k++ {
					t := (float32(k) - float32(i)) * invS
					envelope := piPowNegQuarter * float32(math.Exp(float64(-0.5*t*t)))
					phase := float64(cwtOmega * t)
					rePsi := envelope * float32(math.Cos(phase))
					imPsi := -envelope * float32(math.Sin(phase))
					x := signal[k]
					reAcc += x * rePsi
					imAcc += x * imPsi
				}
				mag := invSqrtS * float32(math.Hypot(float64(reAcc), float64(imAcc)))
				if !isFinite32(mag) {
					return nil, newErr(ErrInvalidParam, "CWT output overflowed to non-finite float")
				}
				out = append(out, flushDenormal32(mag))
			}
		}
	case WaveletKindMexicanHat:
		c := float32(2.0/math.Sqrt(3.0)) * piPowNegQuarter
		for _, s := range scales {
			invSqrtS := float32(1.0 / math.Sqrt(float64(s)))
			invS := float32(1.0) / s
			halfSupport := computeHalfSupport(s, n)

			for i := 0; i < n; i++ {
				var acc float32
				startK := maxInt(0, i-halfSupport)
				endK := minInt(n-1, i+halfSupport)

				for k := startK; k <= endK; k++ {
					t := (float32(k) - float32(i)) * invS
					t2 := t * t
					psi := c * (1.0 - t2) * float32(math.Exp(float64(-0.5*t2)))
					acc += signal[k] * psi
				}
				val := invSqrtS * acc
				if !isFinite32(val) {
					return nil, newErr(ErrInvalidParam, "CWT output overflowed to non-finite float")
				}
				out = append(out, flushDenormal32(val))
			}
		}
	}

	return out, nil
}

// HardThreshold zeros coefficients strictly smaller in magnitude than threshold
// and returns a newly allocated slice with FTZ canonicalization applied.
func HardThreshold(coeffs []float32, threshold float32) ([]float32, error) {
	if len(coeffs) == 0 {
		return nil, newErr(ErrEmptySignal, "")
	}
	if len(coeffs) > MaxSamples {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("coeffs length %d exceeds MaxSamples %d", len(coeffs), MaxSamples))
	}
	if !isFinite32(threshold) || threshold < 0 {
		return nil, newErr(ErrInvalidParam, "threshold must be finite and >= 0")
	}
	for _, c := range coeffs {
		if !isFinite32(c) {
			return nil, newErr(ErrInvalidCoefficients, "coeffs contains non-finite floats (NaN or Inf)")
		}
	}
	out := make([]float32, len(coeffs))
	for i, c := range coeffs {
		if float32(math.Abs(float64(c))) < threshold {
			out[i] = 0
		} else {
			out[i] = flushDenormal32(c)
		}
	}
	return out, nil
}

// SoftThreshold applies Donoho-Johnstone soft thresholding: coefficients with
// |c| <= threshold become 0, and larger coefficients shrink toward 0 by threshold.
func SoftThreshold(coeffs []float32, threshold float32) ([]float32, error) {
	if len(coeffs) == 0 {
		return nil, newErr(ErrEmptySignal, "")
	}
	if len(coeffs) > MaxSamples {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("coeffs length %d exceeds MaxSamples %d", len(coeffs), MaxSamples))
	}
	if !isFinite32(threshold) || threshold < 0 {
		return nil, newErr(ErrInvalidParam, "threshold must be finite and >= 0")
	}
	for _, c := range coeffs {
		if !isFinite32(c) {
			return nil, newErr(ErrInvalidCoefficients, "coeffs contains non-finite floats (NaN or Inf)")
		}
	}
	out := make([]float32, len(coeffs))
	for i, c := range coeffs {
		absC := float32(math.Abs(float64(c)))
		if absC <= threshold {
			out[i] = 0
		} else {
			shrunk := absC - threshold
			if c < 0 {
				shrunk = -shrunk
			}
			out[i] = flushDenormal32(shrunk)
		}
	}
	return out, nil
}

// ────────────────── Internal helpers ──────────────────

func computeHalfSupport(s float32, n int) int {
	hs := math.Ceil(8.0 * float64(s))
	if hs >= float64(n) {
		return n
	}
	if hs <= 0 {
		return 0
	}
	return int(hs)
}

func analysisFilters(w WaveletType) ([]float32, []float32, error) {
	switch w.Kind {
	case WaveletKindHaar:
		h := []float32{invSqrt2, invSqrt2}
		g := []float32{invSqrt2, -invSqrt2}
		return h, g, nil
	case WaveletKindDaubechies, WaveletKindSymlets, WaveletKindCoiflets:
		hSlice := analysisLowpass(w)
		if len(hSlice) == 0 {
			return nil, nil, unsupportedWaveletErr(w)
		}
		h := make([]float32, len(hSlice))
		copy(h, hSlice)
		g := qmfHighpass(h)
		return h, g, nil
	default:
		return nil, nil, unsupportedWaveletErr(w)
	}
}

func unsupportedWaveletErr(w WaveletType) error {
	return newErr(ErrInvalidParam, fmt.Sprintf("unsupported wavelet %s", w))
}

func filterAndDownsample(signal, h, g []float32, boundary WaveletBoundary) ([]float32, []float32, error) {
	n := len(signal)
	filterLen := len(h)
	outLen := divCeil2(n)
	ca := make([]float32, outLen)
	cd := make([]float32, outLen)

	for outIdx := 0; outIdx < outLen; outIdx++ {
		k := int64(2*outIdx + 1)
		var accH, accG float32
		for i := 0; i < filterLen; i++ {
			srcIdx := k - int64(i)
			sample := sampleWithBoundary(signal, srcIdx, boundary)
			accH += h[i] * sample
			accG += g[i] * sample
		}
		if !isFinite32(accH) || !isFinite32(accG) {
			return nil, nil, newErr(ErrInvalidParam, "DWT filter output overflowed to non-finite float")
		}
		ca[outIdx] = flushDenormal32(accH)
		cd[outIdx] = flushDenormal32(accG)
	}
	return ca, cd, nil
}

func synthesizeOneLevel(ca, cd, h, g []float32, targetLen int, boundary WaveletBoundary) ([]float32, error) {
	filterLen := len(h)
	out := make([]float32, targetLen)
	for n := 0; n < targetLen; n++ {
		var acc float32
		for i := 0; i < filterLen; i++ {
			numerator := int64(n) + int64(i) - 1
			if numerator&1 == 0 {
				m := numerator / 2
				caVal := sampleWithBoundary(ca, m, boundary)
				cdVal := sampleWithBoundary(cd, m, boundary)
				acc += h[i]*caVal + g[i]*cdVal
			}
		}
		if !isFinite32(acc) {
			return nil, newErr(ErrInvalidCoefficients, "IDWT synthesis output overflowed to non-finite float")
		}
		out[n] = flushDenormal32(acc)
	}
	return out, nil
}

func sampleWithBoundary(signal []float32, idx int64, boundary WaveletBoundary) float32 {
	n := int64(len(signal))
	if n == 0 {
		return 0
	}
	if idx >= 0 && idx < n {
		return signal[idx]
	}
	switch boundary {
	case BoundaryZero:
		return 0
	case BoundaryReplicate:
		if idx < 0 {
			return signal[0]
		}
		return signal[n-1]
	case BoundaryReflect:
		if n == 1 {
			return signal[0]
		}
		period := 2 * (n - 1)
		m := idx % period
		if m < 0 {
			m += period
		}
		if m >= n {
			m = period - m
		}
		return signal[m]
	case BoundaryPeriodic:
		m := ((idx % n) + n) % n
		return signal[m]
	case BoundarySymmetric:
		period := 2 * n
		m := ((idx % period) + period) % period
		if m >= n {
			m = 2*n - 1 - m
		}
		return signal[m]
	default:
		return 0
	}
}

func validateDWTInputs(signal []float32, wavelet WaveletType, levels uint32, boundary WaveletBoundary) error {
	if len(signal) == 0 {
		return newErr(ErrEmptySignal, "")
	}
	if err := checkLevels(levels); err != nil {
		return err
	}
	if err := checkSupportedWavelet(wavelet); err != nil {
		return err
	}
	if err := checkSupportedBoundary(boundary); err != nil {
		return err
	}
	if len(signal) > MaxSamples {
		return newErr(ErrInvalidParam, fmt.Sprintf("signal length %d exceeds MaxSamples %d", len(signal), MaxSamples))
	}
	for _, x := range signal {
		if !isFinite32(x) {
			return newErr(ErrInvalidParam, "signal contains non-finite floats (NaN or Inf)")
		}
	}
	filterLen := filterLengthFor(wavelet)
	shift := levels - 1
	if shift > MaxWaveletLevels {
		shift = MaxWaveletLevels
	}
	minSignalLen := 1 << shift
	if filterLen > minSignalLen {
		minSignalLen = filterLen
	}
	if len(signal) < minSignalLen {
		return newErr(ErrSignalTooShort, fmt.Sprintf(
			"signal length %d too short for %d levels of %s (min %d)",
			len(signal), levels, wavelet, minSignalLen,
		))
	}
	return nil
}

func checkLevels(levels uint32) error {
	if levels == 0 {
		return newErr(ErrInvalidParam, "levels must be > 0")
	}
	if levels > MaxWaveletLevels {
		return newErr(ErrInvalidParam, fmt.Sprintf("levels %d exceeds MaxWaveletLevels %d", levels, MaxWaveletLevels))
	}
	return nil
}

func checkSupportedWavelet(w WaveletType) error {
	switch w.Kind {
	case WaveletKindHaar:
		return nil
	case WaveletKindDaubechies, WaveletKindSymlets, WaveletKindCoiflets:
		if len(analysisLowpass(w)) == 0 {
			return unsupportedWaveletErr(w)
		}
		return nil
	default:
		return unsupportedWaveletErr(w)
	}
}

func checkSupportedBoundary(b WaveletBoundary) error {
	switch b {
	case BoundaryZero, BoundaryReplicate, BoundaryReflect, BoundarySymmetric, BoundaryPeriodic:
		return nil
	default:
		return newErr(ErrInvalidParam, fmt.Sprintf("unsupported boundary %d", b))
	}
}

func filterLengthFor(w WaveletType) int {
	switch w.Kind {
	case WaveletKindHaar:
		return 2
	case WaveletKindDaubechies, WaveletKindSymlets, WaveletKindCoiflets:
		return len(analysisLowpass(w))
	default:
		return 0
	}
}

func forwardLevelLengths(signalLen int, levels uint32) []int {
	lens := make([]int, 0, int(levels)+1)
	lens = append(lens, signalLen)
	cur := signalLen
	for i := uint32(0); i < levels; i++ {
		cur = divCeil2(cur)
		lens = append(lens, cur)
	}
	return lens
}

func divCeil2(n int) int {
	return (n + 1) / 2
}

func isFinite32(x float32) bool {
	f := float64(x)
	return !math.IsNaN(f) && !math.IsInf(f, 0)
}

func flushDenormal32(x float32) float32 {
	if x == 0 || math.Abs(float64(x)) < SubnormalThreshold {
		return 0
	}
	return x
}

func checkedAdd(a, b int) (int, bool) {
	if a < 0 || b < 0 || a > math.MaxInt-b {
		return 0, false
	}
	return a + b, true
}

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

func minInt(a, b int) int {
	if a < b {
		return a
	}
	return b
}

func maxInt(a, b int) int {
	if a > b {
		return a
	}
	return b
}
