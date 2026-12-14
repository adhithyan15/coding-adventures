package dspwavelets

import (
	"errors"
	"fmt"
	"math"
	"strings"
	"testing"
)

// Deterministic SplitMix64 PRNG for property-based tests (zero math/rand dependency).
type splitMix64 struct {
	state uint64
}

func newSplitMix64(seed uint64) *splitMix64 {
	return &splitMix64{state: seed}
}

func (s *splitMix64) nextU64() uint64 {
	s.state += 0x9e3779b97f4a7c15
	z := s.state
	z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9
	z = (z ^ (z >> 27)) * 0x94d049bb133111eb
	return z ^ (z >> 31)
}

func (s *splitMix64) bounded(n uint64) uint64 {
	if n == 0 {
		return 0
	}
	threshold := (^n + 1) % n
	for {
		x := s.nextU64()
		if x >= threshold {
			return x % n
		}
	}
}

func (s *splitMix64) sampleF32() float32 {
	u := s.nextU64()
	mantissa := float32(u&0x00ffffff) / float32(0x01000000)
	return mantissa*2.0 - 1.0
}

func approxEq32(a, b, tol float32) bool {
	absA := float32(math.Abs(float64(a)))
	absB := float32(math.Abs(float64(b)))
	scale := absA
	if absB > scale {
		scale = absB
	}
	if scale < 1.0 {
		scale = 1.0
	}
	return float32(math.Abs(float64(a-b))) <= scale*tol
}

func assertClose32(t *testing.T, got, want []float32, tol float32, label string) {
	t.Helper()
	if len(got) != len(want) {
		t.Fatalf("%s: length mismatch got=%d want=%d", label, len(got), len(want))
	}
	for i := range got {
		if !approxEq32(got[i], want[i], tol) {
			t.Fatalf("%s: idx %d got=%g want=%g", label, i, got[i], want[i])
		}
	}
}

func assertHygienicSlice32(t *testing.T, xs []float32, label string) {
	t.Helper()
	negZeroBits := math.Float32bits(float32(math.Copysign(0, -1)))
	for i, v := range xs {
		if !isFinite32(v) {
			t.Fatalf("%s: idx %d non-finite %g", label, i, v)
		}
		if math.Float32bits(v) == negZeroBits {
			t.Fatalf("%s: idx %d emitted -0.0", label, i)
		}
		if v != 0 && math.Abs(float64(v)) < SubnormalThreshold {
			t.Fatalf("%s: idx %d emitted denormal %e", label, i, v)
		}
	}
}

func TestFilterInvariants(t *testing.T) {
	sqrt2 := float32(math.Sqrt2)
	wavelets := []WaveletType{
		Daubechies(2),
		Daubechies(4),
		Daubechies(6),
		Daubechies(8),
		Symlets(4),
		Coiflets(1),
	}
	for _, w := range wavelets {
		h := analysisLowpass(w)
		if len(h) == 0 {
			t.Fatalf("%s: expected non-empty lowpass", w)
		}
		var sumH, sumSqH float32
		for _, v := range h {
			sumH += v
			sumSqH += v * v
		}
		if math.Abs(float64(sumH-sqrt2)) >= 5e-4 {
			t.Fatalf("%s: sum(h) = %g, want sqrt(2)", w, sumH)
		}
		if math.Abs(float64(sumSqH-1.0)) >= 5e-4 {
			t.Fatalf("%s: sum(h^2) = %g, want 1.0", w, sumSqH)
		}
		g := qmfHighpass(h)
		var sumG float32
		for _, v := range g {
			sumG += v
		}
		if math.Abs(float64(sumG)) >= 5e-4 {
			t.Fatalf("%s: sum(g) = %g, want 0", w, sumG)
		}
	}

	unsupported := []WaveletType{
		Daubechies(0), Daubechies(1), Daubechies(3), Daubechies(99),
		Symlets(1), Symlets(3), Symlets(6), Symlets(8), Symlets(99),
		Coiflets(0), Coiflets(2), Coiflets(3), Coiflets(4), Coiflets(99),
		Biorthogonal(5, 3),
		Haar(),
		Morlet(),
		MexicanHat(),
	}
	for _, w := range unsupported {
		if h := analysisLowpass(w); len(h) != 0 {
			t.Fatalf("%s: expected empty table entry, got len %d", w, len(h))
		}
	}
}

func TestTypesAndErrorFormatting(t *testing.T) {
	cases := []struct {
		w    WaveletType
		want string
	}{
		{Haar(), "Haar"},
		{Daubechies(4), "Daubechies(4)"},
		{Symlets(4), "Symlets(4)"},
		{Coiflets(1), "Coiflets(1)"},
		{Biorthogonal(5, 3), "Biorthogonal(5,3)"},
		{Morlet(), "Morlet"},
		{MexicanHat(), "MexicanHat"},
		{WaveletType{Kind: WaveletKind(99)}, "WaveletKind(99)"},
	}
	for _, tc := range cases {
		if got := tc.w.String(); got != tc.want {
			t.Fatalf("got %q want %q", got, tc.want)
		}
	}

	bCases := []struct {
		b    WaveletBoundary
		want string
	}{
		{BoundaryZero, "Zero"},
		{BoundaryReplicate, "Replicate"},
		{BoundaryReflect, "Reflect"},
		{BoundarySymmetric, "Symmetric"},
		{BoundaryPeriodic, "Periodic"},
		{WaveletBoundary(99), "WaveletBoundary(99)"},
	}
	for _, tc := range bCases {
		if got := tc.b.String(); got != tc.want {
			t.Fatalf("got %q want %q", got, tc.want)
		}
	}

	var nilErr *WaveletError
	if nilErr.Error() != "<nil>" {
		t.Fatalf("nil error string = %q", nilErr.Error())
	}
	if nilErr.Unwrap() != nil {
		t.Fatalf("nil unwrap = %v", nilErr.Unwrap())
	}
	if nilErr.Is(ErrInvalidParam) || nilErr.Is(nil) || nilErr.Is(nilErr) {
		t.Fatal("nil WaveletError.Is should return false")
	}
	if errors.Is(nilErr, ErrInvalidParam) {
		t.Fatal("errors.Is on nil WaveletError should return false")
	}

	zeroErr := &WaveletError{}
	if zeroErr.Error() != "wavelet error" {
		t.Fatalf("zero WaveletError string = %q", zeroErr.Error())
	}
	if zeroErr.Unwrap() != nil {
		t.Fatalf("zero WaveletError unwrap = %v", zeroErr.Unwrap())
	}
	if zeroErr.Is(ErrInvalidParam) || zeroErr.Is(zeroErr) || zeroErr.Is(nilErr) {
		t.Fatal("zero WaveletError.Is should return false")
	}
	msgOnly := &WaveletError{Message: "custom detail"}
	if msgOnly.Error() != "custom detail" {
		t.Fatalf("message-only WaveletError string = %q", msgOnly.Error())
	}

	bare := &WaveletError{Kind: ErrEmptySignal}
	if bare.Error() != ErrEmptySignal.Error() {
		t.Fatalf("bare error = %q", bare.Error())
	}
	if !errors.Is(bare, ErrEmptySignal) {
		t.Fatal("errors.Is failed on WaveletError")
	}
	if bare.Is(nil) || bare.Is(nilErr) || errors.Is(bare, nilErr) {
		t.Fatal("WaveletError.Is(nil / typed nil) should return false")
	}
	if !errors.Is(bare, &WaveletError{Kind: ErrEmptySignal}) {
		t.Fatal("errors.Is failed on matching *WaveletError target")
	}
	if errors.Is(bare, &WaveletError{Kind: ErrInvalidParam}) {
		t.Fatal("errors.Is should reject non-matching *WaveletError target")
	}
	if !strings.Contains(newErr(ErrFFT, "boom").Error(), "boom") {
		t.Fatal("expected detail in wrapped error")
	}
}

func TestHaarWorkedReferenceAndSignalProperties(t *testing.T) {
	signal := []float32{1, 2, 3, 4}
	coeffs, err := DWT1D(signal, Haar(), 1, BoundaryPeriodic)
	if err != nil {
		t.Fatalf("DWT1D failed: %v", err)
	}
	assertClose32(t, coeffs[:2], []float32{3 * invSqrt2, 7 * invSqrt2}, 1e-5, "cA_1")
	assertClose32(t, coeffs[2:], []float32{invSqrt2, invSqrt2}, 1e-5, "cD_1")

	// Constant signal -> zero detail coefficients.
	constant := make([]float32, 32)
	for i := range constant {
		constant[i] = 3.14
	}
	cConst, err := DWT1D(constant, Haar(), 4, BoundaryPeriodic)
	if err != nil {
		t.Fatalf("constant DWT1D failed: %v", err)
	}
	for i, v := range cConst[2:] {
		if math.Abs(float64(v)) > 1e-6 {
			t.Fatalf("constant detail[%d] = %g", i, v)
		}
	}

	// Db2 constant signal -> near-zero detail.
	cConstDb2, err := DWT1D(make([]float32, 64), Daubechies(2), 3, BoundaryPeriodic)
	if err != nil {
		t.Fatalf("Db2 zero DWT1D failed: %v", err)
	}
	assertHygienicSlice32(t, cConstDb2, "Db2 zeros")
	sig64 := make([]float32, 64)
	for i := range sig64 {
		sig64[i] = 3.14
	}
	cDb2, err := DWT1D(sig64, Daubechies(2), 3, BoundaryPeriodic)
	if err != nil {
		t.Fatalf("Db2 constant DWT1D failed: %v", err)
	}
	for i, v := range cDb2[8:] {
		if math.Abs(float64(v)) > 1e-5 {
			t.Fatalf("Db2 constant detail[%d] = %g", i, v)
		}
	}

	// Dirac delta concentration.
	delta := make([]float32, 16)
	delta[0] = 1.0
	cDelta, err := DWT1D(delta, Haar(), 1, BoundaryPeriodic)
	if err != nil {
		t.Fatalf("delta DWT1D failed: %v", err)
	}
	if !approxEq32(cDelta[0], invSqrt2, 1e-5) {
		t.Fatalf("delta cA[0] = %g", cDelta[0])
	}
	if !approxEq32(cDelta[8], -invSqrt2, 1e-5) {
		t.Fatalf("delta cD[0] = %g", cDelta[8])
	}
	for k := 1; k < 8; k++ {
		if math.Abs(float64(cDelta[k])) > 1e-6 || math.Abs(float64(cDelta[8+k])) > 1e-6 {
			t.Fatalf("unexpected non-zero delta coeff at k=%d", k)
		}
	}
}

func TestAllBoundariesAndOrthogonalFamiliesRoundTrip(t *testing.T) {
	sig := []float32{1, 2, 3, 4, 5, 6, 7, 8}
	for _, b := range []WaveletBoundary{
		BoundaryZero,
		BoundaryReplicate,
		BoundaryReflect,
		BoundarySymmetric,
		BoundaryPeriodic,
	} {
		coeffs, err := DWT1D(sig, Haar(), 2, b)
		if err != nil {
			t.Fatalf("DWT1D %s failed: %v", b, err)
		}
		recon, err := IDWT1D(coeffs, Haar(), 2, b, uint32(len(sig)))
		if err != nil {
			t.Fatalf("IDWT1D %s failed: %v", b, err)
		}
		if len(recon) != len(sig) {
			t.Fatalf("recon len %d != %d", len(recon), len(sig))
		}
		assertHygienicSlice32(t, recon, "boundary "+b.String())
	}

	// Reflect edge case n=1 inside sampleWithBoundary.
	if got := sampleWithBoundary([]float32{42.0}, -3, BoundaryReflect); got != 42.0 {
		t.Fatalf("Reflect n=1 got %g", got)
	}
	if got := sampleWithBoundary(nil, 0, BoundaryZero); got != 0 {
		t.Fatalf("empty sampleWithBoundary got %g", got)
	}
	if got := sampleWithBoundary([]float32{7, 8}, -5, BoundaryReplicate); got != 7 {
		t.Fatalf("Replicate negative got %g", got)
	}
	if got := sampleWithBoundary([]float32{7, 8}, 5, BoundaryReplicate); got != 8 {
		t.Fatalf("Replicate positive got %g", got)
	}
	if got := sampleWithBoundary([]float32{7, 8, 9}, -1, BoundaryReflect); got != 8 {
		t.Fatalf("Reflect negative got %g", got)
	}
	if got := sampleWithBoundary([]float32{7, 8, 9}, 3, BoundaryReflect); got != 8 {
		t.Fatalf("Reflect positive got %g", got)
	}

	// Periodic & Symmetric round-trips for Haar, Db2, Db4, Db6, Db8, Sym4, Coif1.
	sig128 := make([]float32, 128)
	for i := range sig128 {
		sig128[i] = float32(math.Sin(float64(i) * 0.05))
	}
	families := []struct {
		w   WaveletType
		tol float32
	}{
		{Haar(), 1e-4},
		{Daubechies(2), 1e-3},
		{Daubechies(4), 1e-3},
		{Daubechies(6), 1e-3},
		{Daubechies(8), 1e-3},
		{Symlets(4), 1e-3},
		{Coiflets(1), 1e-3},
	}
	for _, fam := range families {
		coeffs, err := DWT1D(sig128, fam.w, 2, BoundaryPeriodic)
		if err != nil {
			t.Fatalf("%s DWT1D failed: %v", fam.w, err)
		}
		recon, err := IDWT1D(coeffs, fam.w, 2, BoundaryPeriodic, 128)
		if err != nil {
			t.Fatalf("%s IDWT1D failed: %v", fam.w, err)
		}
		assertClose32(t, recon, sig128, fam.tol, fam.w.String())
	}

	// Odd length Symmetric round-trip central region.
	oddSig := make([]float32, 17)
	for i := range oddSig {
		oddSig[i] = float32(math.Cos(float64(i) * 0.2))
	}
	oddCoeffs, err := DWT1D(oddSig, Haar(), 2, BoundarySymmetric)
	if err != nil {
		t.Fatalf("odd Symmetric DWT1D failed: %v", err)
	}
	oddRecon, err := IDWT1D(oddCoeffs, Haar(), 2, BoundarySymmetric, 17)
	if err != nil {
		t.Fatalf("odd Symmetric IDWT1D failed: %v", err)
	}
	assertClose32(t, oddRecon[4:13], oddSig[4:13], 5e-3, "odd symmetric central")
}

func Test2DDWTAndIDWT(t *testing.T) {
	img16 := make([]float32, 16*16)
	for i := range img16 {
		img16[i] = float32(math.Sin(float64(i) * 0.1))
	}
	for _, tc := range []struct {
		w   WaveletType
		tol float32
	}{
		{Haar(), 1e-4},
		{Daubechies(4), 1e-3},
	} {
		coeffs, err := DWT2D(img16, 16, 16, tc.w, 2, BoundaryPeriodic)
		if err != nil {
			t.Fatalf("DWT2D %s failed: %v", tc.w, err)
		}
		if len(coeffs) != len(img16) {
			t.Fatalf("DWT2D len %d != %d", len(coeffs), len(img16))
		}
		recon, err := IDWT2D(coeffs, 16, 16, tc.w, 2, BoundaryPeriodic)
		if err != nil {
			t.Fatalf("IDWT2D %s failed: %v", tc.w, err)
		}
		assertClose32(t, recon, img16, tc.tol, "2D "+tc.w.String())
	}

	// Rectangular image 32x16
	rect := make([]float32, 32*16)
	for i := range rect {
		rect[i] = float32(math.Sin(float64(i) * 0.05))
	}
	rCoeffs, err := DWT2D(rect, 32, 16, Haar(), 2, BoundaryPeriodic)
	if err != nil {
		t.Fatalf("rect DWT2D failed: %v", err)
	}
	rRecon, err := IDWT2D(rCoeffs, 32, 16, Haar(), 2, BoundaryPeriodic)
	if err != nil {
		t.Fatalf("rect IDWT2D failed: %v", err)
	}
	assertClose32(t, rRecon, rect, 1e-4, "rect 2D")

	// Constant 2D image has zero details.
	constImg := make([]float32, 16*16)
	for i := range constImg {
		constImg[i] = 2.5
	}
	cCoeffs, err := DWT2D(constImg, 16, 16, Haar(), 2, BoundaryPeriodic)
	if err != nil {
		t.Fatalf("constant DWT2D failed: %v", err)
	}
	for i, v := range cCoeffs[16:] {
		if math.Abs(float64(v)) > 1e-6 {
			t.Fatalf("2D constant detail[%d] = %g", i, v)
		}
	}
}

func TestSplitAndSliceLevels(t *testing.T) {
	sig := make([]float32, 16)
	for i := range sig {
		sig[i] = float32(i) * 0.1
	}
	coeffs, err := DWT1D(sig, Haar(), 3, BoundaryPeriodic)
	if err != nil {
		t.Fatalf("DWT1D failed: %v", err)
	}
	offsets, err := SplitLevels(len(coeffs), len(sig), 3)
	if err != nil {
		t.Fatalf("SplitLevels failed: %v", err)
	}
	wantOffsets := []int{0, 2, 4, 8, 16}
	if len(offsets) != len(wantOffsets) {
		t.Fatalf("offsets len %d != %d", len(offsets), len(wantOffsets))
	}
	for i := range wantOffsets {
		if offsets[i] != wantOffsets[i] {
			t.Fatalf("offset[%d] = %d, want %d", i, offsets[i], wantOffsets[i])
		}
	}
	ca3, err := SliceLevel(coeffs, 16, 3, 3, BandApproximation)
	if err != nil || len(ca3) != 2 {
		t.Fatalf("SliceLevel cA3 failed: len=%d err=%v", len(ca3), err)
	}
	cd1, err := SliceLevel(coeffs, 16, 3, 1, BandDetail)
	if err != nil || len(cd1) != 8 {
		t.Fatalf("SliceLevel cD1 failed: len=%d err=%v", len(cd1), err)
	}
}

func TestCWTAndThresholding(t *testing.T) {
	n := 256
	omega := 0.5
	sig := make([]float32, n)
	for i := 0; i < n; i++ {
		sig[i] = float32(math.Cos(omega * float64(i)))
	}
	scales := []float32{4, 8, 12, 16, 24}
	out, err := CWT(sig, scales, Morlet())
	if err != nil {
		t.Fatalf("CWT Morlet failed: %v", err)
	}
	if len(out) != len(scales)*n {
		t.Fatalf("CWT len %d != %d", len(out), len(scales)*n)
	}
	mid := n / 2
	magS12 := out[2*n+mid]
	magS4 := out[mid]
	magS24 := out[4*n+mid]
	if !(magS12 > magS4 && magS12 > magS24) {
		t.Fatalf("Morlet scaleogram peak mismatch: s12=%g s4=%g s24=%g", magS12, magS4, magS24)
	}

	impulse := make([]float32, 64)
	impulse[32] = 1.0
	mh, err := CWT(impulse, []float32{2.0}, MexicanHat())
	if err != nil {
		t.Fatalf("CWT MexicanHat failed: %v", err)
	}
	if !(mh[32] > 0 && mh[32] > mh[30] && mh[32] > mh[34]) {
		t.Fatalf("MexicanHat peak mismatch: [30]=%g [32]=%g [34]=%g", mh[30], mh[32], mh[34])
	}

	// Huge finite scale does not overflow
	hugeMorlet, err := CWT([]float32{1, 1, 1, 1, 1, 1, 1, 1}, []float32{1e30}, Morlet())
	if err != nil || len(hugeMorlet) != 8 {
		t.Fatalf("huge Morlet CWT failed: %v", err)
	}
	hugeMH, err := CWT([]float32{1, 1, 1, 1, 1, 1, 1, 1}, []float32{1e30}, MexicanHat())
	if err != nil || len(hugeMH) != 8 {
		t.Fatalf("huge MexicanHat CWT failed: %v", err)
	}

	// Hard and Soft Thresholding
	input := []float32{-2.5, -0.5, float32(math.Copysign(0, -1)), 0.5, 1.5, 3.0}
	hard, err := HardThreshold(input, 1.0)
	if err != nil {
		t.Fatalf("HardThreshold failed: %v", err)
	}
	assertClose32(t, hard, []float32{-2.5, 0, 0, 0, 1.5, 3.0}, 1e-6, "HardThreshold")
	assertHygienicSlice32(t, hard, "HardThreshold")

	soft, err := SoftThreshold(input, 1.0)
	if err != nil {
		t.Fatalf("SoftThreshold failed: %v", err)
	}
	assertClose32(t, soft, []float32{-1.5, 0, 0, 0, 0.5, 2.0}, 1e-6, "SoftThreshold")
	assertHygienicSlice32(t, soft, "SoftThreshold")
}

func TestWarrantContractsAndHostileInputs(t *testing.T) {
	// Warrant error rules: empty inputs -> ErrEmptySignal
	for _, err := range []error{
		func() error { _, e := DWT1D(nil, Haar(), 1, BoundaryPeriodic); return e }(),
		func() error { _, e := IDWT1D(nil, Haar(), 1, BoundaryPeriodic, 4); return e }(),
		func() error { _, e := DWT2D(nil, 2, 2, Haar(), 1, BoundaryPeriodic); return e }(),
		func() error { _, e := IDWT2D(nil, 2, 2, Haar(), 1, BoundaryPeriodic); return e }(),
		func() error { _, e := CWT(nil, []float32{1}, Morlet()); return e }(),
		func() error { _, e := HardThreshold(nil, 1); return e }(),
		func() error { _, e := SoftThreshold(nil, 1); return e }(),
	} {
		if !errors.Is(err, ErrEmptySignal) {
			t.Fatalf("expected ErrEmptySignal, got %v", err)
		}
	}

	// Non-finite floats rejected
	nonFinites := []float32{float32(math.NaN()), float32(math.Inf(1)), float32(math.Inf(-1))}
	for _, bad := range nonFinites {
		if _, err := DWT1D([]float32{1, bad, 2, 3}, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("DWT1D non-finite got %v", err)
		}
		if _, err := IDWT1D([]float32{1, bad, 2, 3}, Haar(), 1, BoundaryPeriodic, 4); !errors.Is(err, ErrInvalidCoefficients) {
			t.Fatalf("IDWT1D non-finite got %v", err)
		}
		if _, err := DWT2D([]float32{1, bad, 2, 3}, 2, 2, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("DWT2D non-finite got %v", err)
		}
		if _, err := IDWT2D([]float32{1, bad, 2, 3}, 2, 2, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidCoefficients) {
			t.Fatalf("IDWT2D non-finite got %v", err)
		}
		if _, err := CWT([]float32{1, bad, 2, 3}, []float32{1}, Morlet()); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("CWT signal non-finite got %v", err)
		}
		if _, err := CWT([]float32{1, 2, 3, 4}, []float32{bad}, Morlet()); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("CWT scale non-finite got %v", err)
		}
		if _, err := HardThreshold([]float32{1, bad}, 1); !errors.Is(err, ErrInvalidCoefficients) {
			t.Fatalf("HardThreshold coeff non-finite got %v", err)
		}
		if _, err := SoftThreshold([]float32{1, bad}, 1); !errors.Is(err, ErrInvalidCoefficients) {
			t.Fatalf("SoftThreshold coeff non-finite got %v", err)
		}
		if _, err := HardThreshold([]float32{1, 2}, bad); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("HardThreshold threshold non-finite got %v", err)
		}
		if _, err := SoftThreshold([]float32{1, 2}, bad); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("SoftThreshold threshold non-finite got %v", err)
		}
	}
	if _, err := HardThreshold([]float32{1, 2}, -0.1); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("negative threshold got %v", err)
	}
	if _, err := SoftThreshold([]float32{1, 2}, -0.1); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("negative soft threshold got %v", err)
	}

	// Tiny/subnormal/non-positive scales rejected (CWE-369)
	for _, tiny := range []float32{0, float32(math.Copysign(0, -1)), -1, math.Float32frombits(1), 1e-40, 1e-39} {
		for _, w := range []WaveletType{Morlet(), MexicanHat()} {
			if _, err := CWT([]float32{1, 2, 3, 4}, []float32{tiny}, w); !errors.Is(err, ErrInvalidParam) {
				t.Fatalf("tiny scale %e should fail for %s, got %v", tiny, w, err)
			}
		}
	}

	// Overflowing float32 outputs rejected
	maxF := float32(math.MaxFloat32)
	if _, err := DWT1D([]float32{maxF, maxF, maxF, maxF}, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("DWT1D overflow expected ErrInvalidParam, got %v", err)
	}
	if _, err := IDWT1D([]float32{maxF, maxF, maxF, maxF}, Haar(), 1, BoundaryPeriodic, 4); !errors.Is(err, ErrInvalidCoefficients) {
		t.Fatalf("IDWT1D overflow expected ErrInvalidCoefficients, got %v", err)
	}
	if _, err := CWT([]float32{maxF, maxF, maxF, maxF}, []float32{1e-38}, Morlet()); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Morlet overflow expected ErrInvalidParam, got %v", err)
	}
	if _, err := CWT([]float32{maxF, maxF, maxF, maxF}, []float32{1e-38}, MexicanHat()); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("MexicanHat overflow expected ErrInvalidParam, got %v", err)
	}
	largeAmp, err := CWT([]float32{1e25, 1e25, 1e25, 1e25}, []float32{1e14}, Morlet())
	if err != nil {
		t.Fatalf("large finite Morlet CWT failed: %v", err)
	}
	assertHygienicSlice32(t, largeAmp, "largeAmp Morlet")

	// Levels & dimensions & unsupported modes/wavelets
	for _, badLevel := range []uint32{0, MaxWaveletLevels + 1, math.MaxUint32} {
		if _, err := DWT1D([]float32{1, 2, 3, 4, 5, 6, 7, 8}, Haar(), badLevel, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("DWT1D badLevel %d got %v", badLevel, err)
		}
		if _, err := IDWT1D([]float32{1, 2, 3, 4, 5, 6, 7, 8}, Haar(), badLevel, BoundaryPeriodic, 8); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("IDWT1D badLevel %d got %v", badLevel, err)
		}
		if _, err := DWT2D([]float32{1, 2, 3, 4}, 2, 2, Haar(), badLevel, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("DWT2D badLevel %d got %v", badLevel, err)
		}
		if _, err := IDWT2D([]float32{1, 2, 3, 4}, 2, 2, Haar(), badLevel, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("IDWT2D badLevel %d got %v", badLevel, err)
		}
		if _, err := SplitLevels(8, 8, badLevel); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("SplitLevels badLevel %d got %v", badLevel, err)
		}
	}

	if _, err := IDWT1D([]float32{1, 2, 3, 4}, Haar(), 1, BoundaryPeriodic, 0); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("outputLength 0 got %v", err)
	}
	if _, err := IDWT1D([]float32{1, 2, 3, 4}, Haar(), 1, BoundaryPeriodic, uint32(MaxSamples)+1); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("outputLength > MaxSamples got %v", err)
	}
	if _, err := IDWT1D([]float32{1, 2, 3}, Haar(), 1, BoundaryPeriodic, 4); !errors.Is(err, ErrInvalidCoefficients) {
		t.Fatalf("IDWT1D length mismatch got %v", err)
	}
	if _, err := DWT1D([]float32{1, 2, 3, 4}, Haar(), 4, BoundaryPeriodic); !errors.Is(err, ErrSignalTooShort) {
		t.Fatalf("DWT1D SignalTooShort got %v", err)
	}

	// 2-D errors & SignalTooShort symmetry
	if _, err := DWT2D([]float32{1}, math.MaxUint32, math.MaxUint32, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("DWT2D overflow got %v", err)
	}
	if _, err := IDWT2D([]float32{1}, math.MaxUint32, math.MaxUint32, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("IDWT2D overflow got %v", err)
	}
	if _, err := DWT2D([]float32{1, 2}, 0, 2, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("DWT2D 0 rows got %v", err)
	}
	if _, err := IDWT2D([]float32{1, 2}, 0, 2, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("IDWT2D 0 rows got %v", err)
	}
	if _, err := DWT2D(make([]float32, 100), 8, 8, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("DWT2D mismatch got %v", err)
	}
	if _, err := IDWT2D(make([]float32, 100), 8, 8, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidCoefficients) {
		t.Fatalf("IDWT2D mismatch got %v", err)
	}
	if _, err := DWT2D(make([]float32, 4), 2, 2, Haar(), 2, BoundaryPeriodic); !errors.Is(err, ErrSignalTooShort) {
		t.Fatalf("DWT2D SignalTooShort got %v", err)
	}
	if _, err := IDWT2D(make([]float32, 7), 2, 2, Haar(), 2, BoundaryPeriodic); !errors.Is(err, ErrSignalTooShort) {
		t.Fatalf("IDWT2D SignalTooShort got %v", err)
	}
	if _, err := DWT2D(make([]float32, 64), 8, 8, Daubechies(2), 3, BoundaryPeriodic); !errors.Is(err, ErrSignalTooShort) {
		t.Fatalf("DWT2D Db2 SignalTooShort got %v", err)
	}
	if _, err := IDWT2D(make([]float32, 64), 8, 8, Daubechies(2), 3, BoundaryPeriodic); !errors.Is(err, ErrSignalTooShort) {
		t.Fatalf("IDWT2D Db2 SignalTooShort got %v", err)
	}
	if _, err := DWT2D(make([]float32, 64), 8, 8, Haar(), 1, BoundarySymmetric); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("DWT2D non-periodic got %v", err)
	}
	if _, err := DWT2D(make([]float32, 64), 8, 8, Biorthogonal(5, 3), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("DWT2D biorthogonal got %v", err)
	}

	// Unsupported wavelets, boundaries, bands, slice/split errors
	for _, w := range []WaveletType{
		Daubechies(3), Symlets(6), Coiflets(2), Biorthogonal(5, 3), Morlet(), MexicanHat(),
		{Kind: WaveletKind(99)},
	} {
		if _, err := DWT1D(make([]float32, 16), w, 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("unsupported wavelet %s got %v", w, err)
		}
	}
	if _, err := DWT1D(make([]float32, 16), Haar(), 1, WaveletBoundary(99)); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("expected invalid boundary error")
	}
	if _, err := CWT(make([]float32, 16), []float32{1}, Haar()); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("expected CWT wavelet error")
	}
	if _, err := CWT(make([]float32, 16), nil, Morlet()); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("expected CWT empty scales error")
	}
	if _, err := CWT(make([]float32, 16), make([]float32, MaxScales+1), Morlet()); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("expected CWT max scales error")
	}
	if _, err := CWT(make([]float32, 20000), make([]float32, 1000), Morlet()); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("expected CWT product cap error")
	}

	if _, err := SplitLevels(8, 0, 1); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("expected SplitLevels signal_len=0 error")
	}
	if _, err := SplitLevels(8, MaxSamples+1, 1); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("expected SplitLevels signal_len>MaxSamples error")
	}
	if _, err := SplitLevels(-1, 8, 1); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("expected SplitLevels coeffs_len<0 error")
	}
	if _, err := SplitLevels(7, 8, 1); !errors.Is(err, ErrInvalidCoefficients) {
		t.Fatal("expected SplitLevels mismatch error")
	}
	if _, err := SliceLevel(make([]float32, 8), 8, 2, 0, BandDetail); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("expected SliceLevel target=0 error")
	}
	if _, err := SliceLevel(make([]float32, 8), 8, 2, 3, BandDetail); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("expected SliceLevel target>levels error")
	}
	if _, err := SliceLevel(make([]float32, 8), 8, 2, 1, BandApproximation); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("expected SliceLevel non-coarsest approximation error")
	}
	if _, err := SliceLevel(make([]float32, 8), 8, 2, 1, Band(99)); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("expected SliceLevel bad band error")
	}

	// Oversized input slice > MaxSamples (warrant CWE-400 bounds)
	oversized := make([]float32, MaxSamples+1)
	if _, err := DWT1D(oversized, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("DWT1D oversized failed")
	}
	if _, err := IDWT1D(oversized, Haar(), 1, BoundaryPeriodic, 8); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("IDWT1D oversized failed")
	}
	if _, err := DWT2D(oversized, 1, 1, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("DWT2D oversized failed")
	}
	if _, err := IDWT2D(oversized, 1, 1, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrSignalTooShort) {
		t.Fatal("IDWT2D 1x1 failed")
	}
	if _, err := IDWT2D(oversized, 2, 2, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidCoefficients) {
		t.Fatal("IDWT2D oversized coeff mismatch failed")
	}
	if _, err := CWT(oversized, []float32{1}, Morlet()); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("CWT oversized failed")
	}
	if _, err := HardThreshold(oversized, 1); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("HardThreshold oversized failed")
	}
	if _, err := SoftThreshold(oversized, 1); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("SoftThreshold oversized failed")
	}

	// Deep iterative pyramid (14 levels on 16384 samples, CWE-674)
	deep := make([]float32, 16384)
	for i := range deep {
		deep[i] = float32(math.Sin(float64(i) * 0.03))
	}
	deepCoeffs, err := DWT1D(deep, Haar(), 14, BoundaryPeriodic)
	if err != nil {
		t.Fatalf("deep DWT1D failed: %v", err)
	}
	deepRecon, err := IDWT1D(deepCoeffs, Haar(), 14, BoundaryPeriodic, uint32(len(deep)))
	if err != nil {
		t.Fatalf("deep IDWT1D failed: %v", err)
	}
	assertClose32(t, deepRecon, deep, 1e-3, "deep 14-level round-trip")
}

func TestPBTSplitMix64Wavelets(t *testing.T) {
	rng := newSplitMix64(0xD506111122223333)
	wavelets := []struct {
		w      WaveletType
		minLen int
		tol    float32
	}{
		{Haar(), 2, 1e-4},
		{Daubechies(2), 4, 1e-4},
		{Daubechies(4), 8, 1e-3},
		{Daubechies(6), 12, 1e-3},
		{Daubechies(8), 16, 1e-3},
		{Symlets(4), 8, 1e-3},
		{Coiflets(1), 6, 1e-3},
	}

	for _, wt := range wavelets {
		for iter := 0; iter < 20; iter++ {
			levels := uint32(1 + rng.bounded(3))
			mult := 1 << levels
			base := wt.minLen
			if base < 16 {
				base = 16
			}
			base = ((base + mult - 1) / mult) * mult
			n := base + int(rng.bounded(8))*mult
			sig := make([]float32, n)
			for i := range sig {
				sig[i] = rng.sampleF32()
			}
			coeffs, err := DWT1D(sig, wt.w, levels, BoundaryPeriodic)
			if err != nil {
				t.Fatalf("PBT DWT1D %s failed: %v", wt.w, err)
			}
			assertHygienicSlice32(t, coeffs, "PBT DWT1D coeffs")

			recon, err := IDWT1D(coeffs, wt.w, levels, BoundaryPeriodic, uint32(n))
			if err != nil {
				t.Fatalf("PBT IDWT1D %s failed: %v", wt.w, err)
			}
			assertClose32(t, recon, sig, wt.tol, wt.w.String())
			assertHygienicSlice32(t, recon, "PBT IDWT1D recon")

			offsets, err := SplitLevels(len(coeffs), n, levels)
			if err != nil {
				t.Fatalf("PBT SplitLevels failed: %v", err)
			}
			if len(offsets) != int(levels)+2 || offsets[0] != 0 || offsets[len(offsets)-1] != len(coeffs) {
				t.Fatalf("bad offsets %v", offsets)
			}
			ca, err := SliceLevel(coeffs, n, levels, levels, BandApproximation)
			if err != nil || len(ca) != offsets[1]-offsets[0] {
				t.Fatalf("SliceLevel approximation failed: %v", err)
			}
			for j := uint32(1); j <= levels; j++ {
				cd, err := SliceLevel(coeffs, n, levels, j, BandDetail)
				if err != nil || len(cd) == 0 {
					t.Fatalf("SliceLevel detail j=%d failed: %v", j, err)
				}
			}

			// Thresholding invariants
			hard, err := HardThreshold(coeffs, 0.25)
			if err != nil {
				t.Fatalf("HardThreshold failed: %v", err)
			}
			soft, err := SoftThreshold(coeffs, 0.25)
			if err != nil {
				t.Fatalf("SoftThreshold failed: %v", err)
			}
			assertHygienicSlice32(t, hard, "PBT HardThreshold")
			assertHygienicSlice32(t, soft, "PBT SoftThreshold")
			for i := range coeffs {
				if math.Abs(float64(soft[i])) > math.Abs(float64(hard[i]))+1e-6 {
					t.Fatalf("soft threshold magnitude %g > hard %g", soft[i], hard[i])
				}
			}
		}
	}

	// Symmetric odd & even Haar round-trips
	rngSym := newSplitMix64(0xD506444455556666)
	for iter := 0; iter < 40; iter++ {
		n := 8 + int(rngSym.bounded(49))
		levels := uint32(1 + rngSym.bounded(3))
		sig := make([]float32, n)
		for i := range sig {
			sig[i] = rngSym.sampleF32()
		}
		coeffs, err := DWT1D(sig, Haar(), levels, BoundarySymmetric)
		if err != nil {
			t.Fatalf("PBT sym DWT1D failed: %v", err)
		}
		recon, err := IDWT1D(coeffs, Haar(), levels, BoundarySymmetric, uint32(n))
		if err != nil {
			t.Fatalf("PBT sym IDWT1D failed: %v", err)
		}
		assertClose32(t, recon, sig, 1e-4, "PBT sym round-trip")
	}

	// 2-D DWT/IDWT PBT
	rng2D := newSplitMix64(0xD506777788889999)
	for _, wt := range []struct {
		w   WaveletType
		tol float32
	}{
		{Haar(), 1e-4},
		{Daubechies(2), 1e-3},
		{Symlets(4), 1e-3},
	} {
		for iter := 0; iter < 12; iter++ {
			levels := uint32(1 + rng2D.bounded(2))
			mult := 1 << levels
			base := ((16 + mult - 1) / mult) * mult
			rows := base + int(rng2D.bounded(6))*mult
			cols := base + int(rng2D.bounded(6))*mult
			img := make([]float32, rows*cols)
			for i := range img {
				img[i] = rng2D.sampleF32()
			}
			coeffs, err := DWT2D(img, uint32(rows), uint32(cols), wt.w, levels, BoundaryPeriodic)
			if err != nil {
				t.Fatalf("PBT DWT2D failed: %v", err)
			}
			recon, err := IDWT2D(coeffs, uint32(rows), uint32(cols), wt.w, levels, BoundaryPeriodic)
			if err != nil {
				t.Fatalf("PBT IDWT2D failed: %v", err)
			}
			assertClose32(t, recon, img, wt.tol, "PBT 2D "+wt.w.String())
		}
	}

	// CWT PBT
	rngCWT := newSplitMix64(0xD506AAAABBBBCCCC)
	for iter := 0; iter < 20; iter++ {
		n := 16 + int(rngCWT.bounded(49))
		sig := make([]float32, n)
		for i := range sig {
			sig[i] = rngCWT.sampleF32()
		}
		scales := make([]float32, 4)
		for k := 0; k < 4; k++ {
			scales[k] = float32(k+1) * (0.5 + float32(rngCWT.nextU64()&0xFF)/255.0)
		}
		morlet, err := CWT(sig, scales, Morlet())
		if err != nil {
			t.Fatalf("PBT Morlet CWT failed: %v", err)
		}
		assertHygienicSlice32(t, morlet, "PBT Morlet")
		for _, v := range morlet {
			if v < 0 {
				t.Fatalf("Morlet magnitude negative: %g", v)
			}
		}
		mex, err := CWT(sig, scales, MexicanHat())
		if err != nil {
			t.Fatalf("PBT MexicanHat CWT failed: %v", err)
		}
		assertHygienicSlice32(t, mex, "PBT MexicanHat")
	}
}

func TestConcurrentWaveletTransformsRaceFree(t *testing.T) {
	sig := make([]float32, 64)
	for i := range sig {
		sig[i] = float32(math.Sin(float64(i) * 0.12))
	}
	img := make([]float32, 16*16)
	for i := range img {
		img[i] = float32(math.Cos(float64(i) * 0.08))
	}
	scales := []float32{2.0, 4.0, 8.0}

	const workers = 8
	t.Run("workers", func(t *testing.T) {
		for w := 0; w < workers; w++ {
			id := w
			t.Run(fmt.Sprintf("worker_%d", id), func(t *testing.T) {
				t.Parallel()
				wt := Daubechies(4)
				if id%2 == 0 {
					wt = Haar()
				}
				c1, err := DWT1D(sig, wt, 2, BoundaryPeriodic)
				if err != nil {
					t.Fatalf("worker %d DWT1D: %v", id, err)
				}
				r1, err := IDWT1D(c1, wt, 2, BoundaryPeriodic, uint32(len(sig)))
				if err != nil || len(r1) != len(sig) {
					t.Fatalf("worker %d IDWT1D: %v", id, err)
				}
				if _, err := SliceLevel(c1, len(sig), 2, 1, BandDetail); err != nil {
					t.Fatalf("worker %d SliceLevel: %v", id, err)
				}
				if _, err := SoftThreshold(c1, 0.05); err != nil {
					t.Fatalf("worker %d SoftThreshold: %v", id, err)
				}
				c2, err := DWT2D(img, 16, 16, wt, 2, BoundaryPeriodic)
				if err != nil {
					t.Fatalf("worker %d DWT2D: %v", id, err)
				}
				if _, err := IDWT2D(c2, 16, 16, wt, 2, BoundaryPeriodic); err != nil {
					t.Fatalf("worker %d IDWT2D: %v", id, err)
				}
				if _, err := CWT(sig, scales, Morlet()); err != nil {
					t.Fatalf("worker %d CWT: %v", id, err)
				}
			})
		}
	})
}

func TestDefensiveBranchesAndOverflowChecks(t *testing.T) {
	// checkedAdd and checkedMul edge cases (negative, zero, overflow)
	if _, ok := checkedAdd(-1, 1); ok {
		t.Fatal("checkedAdd negative should fail")
	}
	if _, ok := checkedAdd(math.MaxInt, 1); ok {
		t.Fatal("checkedAdd overflow should fail")
	}
	if v, ok := checkedAdd(3, 4); !ok || v != 7 {
		t.Fatalf("checkedAdd(3,4) = %d, %v", v, ok)
	}
	if _, ok := checkedMul(-1, 2); ok {
		t.Fatal("checkedMul negative should fail")
	}
	if v, ok := checkedMul(0, math.MaxInt); !ok || v != 0 {
		t.Fatalf("checkedMul(0, max) = %d, %v", v, ok)
	}
	if _, ok := checkedMul(math.MaxInt, 2); ok {
		t.Fatal("checkedMul overflow should fail")
	}

	// Internal defensive branches for helpers
	if _, _, err := analysisFilters(Morlet()); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("analysisFilters(Morlet) should fail")
	}
	if fl := filterLengthFor(Morlet()); fl != 0 {
		t.Fatalf("filterLengthFor(Morlet) = %d, want 0", fl)
	}
	if got := sampleWithBoundary([]float32{1, 2}, -1, WaveletBoundary(99)); got != 0 {
		t.Fatalf("unknown boundary got %g", got)
	}
	if hs := computeHalfSupport(0.0, 10); hs != 0 {
		t.Fatalf("computeHalfSupport(0, 10) = %d", hs)
	}

	// 2-D dimension caps & totalPixels > MaxSamples without exceeding single dim MaxSamples
	if _, err := DWT2D([]float32{1}, uint32(MaxSamples)+1, 1, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("DWT2D nRows > MaxSamples should fail")
	}
	if _, err := IDWT2D([]float32{1}, uint32(MaxSamples)+1, 1, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("IDWT2D nRows > MaxSamples should fail")
	}
	if _, err := DWT2D([]float32{1}, 5000, 5000, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("DWT2D totalPixels > MaxSamples should fail")
	}
	if _, err := IDWT2D([]float32{1}, 5000, 5000, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("IDWT2D totalPixels > MaxSamples should fail")
	}

	// 2-D float32 overflow in DWT2D and IDWT2D
	maxF := float32(math.MaxFloat32)
	if _, err := DWT2D([]float32{maxF, maxF, maxF, maxF}, 2, 2, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
		t.Fatal("DWT2D overflow should fail")
	}
	if _, err := IDWT2D([]float32{maxF, maxF, maxF, maxF}, 2, 2, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidCoefficients) {
		t.Fatal("IDWT2D overflow should fail")
	}

	// SliceLevel propagating SplitLevels length mismatch
	if _, err := SliceLevel([]float32{1, 2, 3}, 8, 2, 1, BandDetail); !errors.Is(err, ErrInvalidCoefficients) {
		t.Fatal("SliceLevel length mismatch should fail")
	}
}

func TestSliceLevelAppendIsolation(t *testing.T) {
	sig := make([]float32, 16)
	for i := range sig {
		sig[i] = float32(i + 1)
	}
	coeffs, err := DWT1D(sig, Haar(), 2, BoundaryPeriodic)
	if err != nil {
		t.Fatalf("DWT1D failed: %v", err)
	}
	snapshot := make([]float32, len(coeffs))
	copy(snapshot, coeffs)

	ca, err := SliceLevel(coeffs, len(sig), 2, 2, BandApproximation)
	if err != nil {
		t.Fatalf("SliceLevel(BandApproximation) failed: %v", err)
	}
	if cap(ca) != len(ca) {
		t.Fatalf("expected cap(ca) == len(ca) (%d), got cap=%d", len(ca), cap(ca))
	}
	cd2, err := SliceLevel(coeffs, len(sig), 2, 2, BandDetail)
	if err != nil {
		t.Fatalf("SliceLevel(BandDetail, 2) failed: %v", err)
	}
	if cap(cd2) != len(cd2) {
		t.Fatalf("expected cap(cd2) == len(cd2) (%d), got cap=%d", len(cd2), cap(cd2))
	}

	caAppended := append(ca, 999.0)
	cd2Appended := append(cd2, 888.0)
	if len(caAppended) != len(ca)+1 || len(cd2Appended) != len(cd2)+1 {
		t.Fatal("unexpected appended slice lengths")
	}
	for i := range coeffs {
		if coeffs[i] != snapshot[i] {
			t.Fatalf("append on SliceLevel view mutated coeffs[%d]: got %g, want %g", i, coeffs[i], snapshot[i])
		}
	}
}

func TestIDWT2DOddMaxImageRoundTripAndCap(t *testing.T) {
	const rows, cols = 3001, 5589
	img := make([]float32, rows*cols)
	for i := 0; i < len(img); i += 97 {
		img[i] = float32((i%19)-9) * 0.25
	}
	img[0] = 1.5
	img[len(img)-1] = -2.25

	coeffs, err := DWT2D(img, rows, cols, Haar(), 1, BoundaryPeriodic)
	if err != nil {
		t.Fatalf("DWT2D(%dx%d) failed: %v", rows, cols, err)
	}
	const wantCoeffs = 4 * 1501 * 2795
	if len(coeffs) != wantCoeffs {
		t.Fatalf("DWT2D(%dx%d) coeffs len = %d, want %d", rows, cols, len(coeffs), wantCoeffs)
	}
	if len(coeffs) <= MaxSamples {
		t.Fatalf("expected odd 2-D coeff len %d > MaxSamples %d", len(coeffs), MaxSamples)
	}

	recon, err := IDWT2D(coeffs, rows, cols, Haar(), 1, BoundaryPeriodic)
	if err != nil {
		t.Fatalf("IDWT2D(%dx%d) failed: %v", rows, cols, err)
	}
	if len(recon) != len(img) {
		t.Fatalf("recon len = %d, want %d", len(recon), len(img))
	}
	for i := 0; i < len(img); i += 97 {
		if !approxEq32(recon[i], img[i], 1e-4) {
			t.Fatalf("recon[%d] = %g, want %g", i, recon[i], img[i])
		}
	}
	if !approxEq32(recon[len(img)-1], img[len(img)-1], 1e-4) {
		t.Fatalf("recon[last] = %g, want %g", recon[len(img)-1], img[len(img)-1])
	}

	// Pre-cap > 4*MaxSamples is still rejected upfront with ErrInvalidParam.
	over4x := make([]float32, 4*MaxSamples+1)
	if _, err := IDWT2D(over4x, 2, 2, Haar(), 1, BoundaryPeriodic); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("IDWT2D(>4*MaxSamples) = %v, want ErrInvalidParam", err)
	}
}
