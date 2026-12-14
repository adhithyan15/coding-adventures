package dspdct

import (
	"encoding/binary"
	"errors"
	"math"
	"math/bits"
	"testing"
)

func f32ToBytes(vals []float32) []byte {
	out := make([]byte, len(vals)*4)
	for i, v := range vals {
		binary.LittleEndian.PutUint32(out[4*i:4*i+4], math.Float32bits(v))
	}
	return out
}

func bytesToF32(raw []byte) []float32 {
	out := make([]float32, len(raw)/4)
	for i := range out {
		out[i] = math.Float32frombits(binary.LittleEndian.Uint32(raw[4*i : 4*i+4]))
	}
	return out
}

func TestWarrantContractsAndBounds(t *testing.T) {
	// Empty input rejections -> ErrEmptyInput (dsp-dct.warrant).
	for _, fn := range []func() error{
		func() error { _, err := DCTBytes(nil, 2, 1); return err },
		func() error { _, err := IDCTBytes(nil, 3, 1); return err },
		func() error { _, err := DCT2DBytes(nil, 4, 4, 2, 1); return err },
		func() error { _, err := IDCT2DBytes(nil, 4, 4, 3, 1); return err },
	} {
		if err := fn(); !errors.Is(err, ErrEmptyInput) {
			t.Fatalf("expected ErrEmptyInput, got %v", err)
		}
	}

	// Zero / oversized dims and oversized bytes -> ErrInvalidInput (dsp-dct.warrant).
	overBytes := make([]byte, MaxSignalBytes+1)
	for _, fn := range []func() error{
		func() error { _, err := DCTBytes(overBytes, 2, 1); return err },
		func() error { _, err := IDCTBytes(overBytes, 3, 1); return err },
		func() error { _, err := DCT2DBytes(overBytes, 4, 4, 2, 1); return err },
		func() error { _, err := IDCT2DBytes(overBytes, 4, 4, 3, 1); return err },
		func() error { _, err := DCT2DBytes([]byte{1, 2, 3, 4}, 0, 4, 2, 1); return err },
		func() error { _, err := DCT2DBytes([]byte{1, 2, 3, 4}, 4, 0, 2, 1); return err },
		func() error { _, err := DCT2DBytes([]byte{1, 2, 3, 4}, MaxDCTLen+1, 4, 2, 1); return err },
		func() error { _, err := DCT2DBytes([]byte{1, 2, 3, 4}, 4, MaxDCTLen+1, 2, 1); return err },
		func() error { _, err := IDCT2DBytes([]byte{1, 2, 3, 4}, 0, 4, 3, 1); return err },
		func() error { _, err := IDCT2DBytes([]byte{1, 2, 3, 4}, 4, 0, 3, 1); return err },
		func() error { _, err := IDCT2DBytes([]byte{1, 2, 3, 4}, MaxDCTLen+1, 4, 3, 1); return err },
		func() error { _, err := IDCT2DBytes([]byte{1, 2, 3, 4}, 4, MaxDCTLen+1, 3, 1); return err },
		func() error { _, err := DCTBytes([]byte{1, 2, 3}, 2, 1); return err },
		func() error { _, err := IDCTBytes([]byte{1, 2, 3}, 3, 1); return err },
		func() error { _, err := DCT2DBytes([]byte{1, 2, 3}, 1, 1, 2, 1); return err },
		func() error { _, err := IDCT2DBytes([]byte{1, 2, 3}, 1, 1, 3, 1); return err },
		// Hostile dct_type and norm Nat values.
		func() error { _, err := DCTBytes(f32ToBytes([]float32{1, 2}), 0, 1); return err },
		func() error { _, err := DCTBytes(f32ToBytes([]float32{1, 2}), 99, 1); return err },
		func() error { _, err := DCTBytes(f32ToBytes([]float32{1, 2}), 2, 99); return err },
	} {
		if err := fn(); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("expected ErrInvalidInput, got %v", err)
		}
	}
	overBytes = nil

	// Warrant error propagation on NaN/Inf and overflow payloads.
	nanBytes := f32ToBytes([]float32{1, float32(math.NaN()), 2, 3})
	for _, fn := range []func() error{
		func() error { _, err := DCTBytes(nanBytes, 2, 1); return err },
		func() error { _, err := IDCTBytes(nanBytes, 3, 1); return err },
		func() error { _, err := DCT2DBytes(nanBytes, 2, 2, 2, 1); return err },
		func() error { _, err := IDCT2DBytes(nanBytes, 2, 2, 3, 1); return err },
	} {
		if err := fn(); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("expected ErrInvalidInput on NaN warrant payload, got %v", err)
		}
	}

	// Warrant round-trip and output length bounds (output <= len(input)).
	sig := []float32{1, 2, 3, 4, 5, 6, 7}
	sigBytes := f32ToBytes(sig)
	cBytes, err := DCTBytes(sigBytes, uint64(DctTypeII), uint64(DctNormOrtho))
	if err != nil {
		t.Fatalf("DCTBytes failed: %v", err)
	}
	if len(cBytes) > len(sigBytes) {
		t.Fatalf("warrant bound dct violated: out=%d > in=%d", len(cBytes), len(sigBytes))
	}
	rBytes, err := IDCTBytes(cBytes, uint64(DctTypeIII), uint64(DctNormOrtho))
	if err != nil {
		t.Fatalf("IDCTBytes failed: %v", err)
	}
	if len(rBytes) > len(cBytes) {
		t.Fatalf("warrant bound idct violated: out=%d > in=%d", len(rBytes), len(cBytes))
	}
	assertClose(t, bytesToF32(rBytes), sig, 1e-4)

	// Claim check: idct(s, 2, 1) succeeds cleanly and preserves length.
	okBytes, err := IDCTBytes(sigBytes, 2, 1)
	if err != nil || len(okBytes) != len(sigBytes) {
		t.Fatalf("claim idct(s, 2, 1) failed: err=%v len=%d", err, len(okBytes))
	}

	// 2D warrant bytes round-trip.
	img := make([]float32, 12)
	for i := range img {
		img[i] = float32(i)*0.5 - 2.0
	}
	imgBytes := f32ToBytes(img)
	c2dBytes, err := DCT2DBytes(imgBytes, 3, 4, uint64(DctTypeII), uint64(DctNormOrtho))
	if err != nil {
		t.Fatalf("DCT2DBytes failed: %v", err)
	}
	if len(c2dBytes) > len(imgBytes) {
		t.Fatalf("warrant bound dct_2d violated")
	}
	r2dBytes, err := IDCT2DBytes(c2dBytes, 3, 4, uint64(DctTypeIII), uint64(DctNormOrtho))
	if err != nil {
		t.Fatalf("IDCT2DBytes failed: %v", err)
	}
	if len(r2dBytes) > len(c2dBytes) {
		t.Fatalf("warrant bound idct_2d violated")
	}
	assertClose(t, bytesToF32(r2dBytes), img, 1e-3)
}

func TestHostileInputsAndBounds(t *testing.T) {
	// CWE-20: NaN, +Inf, -Inf rejected everywhere.
	badVals := []float32{
		float32(math.NaN()),
		float32(math.Inf(1)),
		float32(math.Inf(-1)),
	}
	for _, bad := range badVals {
		for _, dt := range []DctType{DctTypeI, DctTypeII, DctTypeIII, DctTypeIV} {
			if _, err := DCT([]float32{1, bad, 3}, dt, DctNormOrtho); !errors.Is(err, ErrInvalidInput) {
				t.Fatalf("DCT %v did not reject %v", dt, bad)
			}
			if _, err := IDCT([]float32{1, bad, 3}, dt, DctNormOrtho); !errors.Is(err, ErrInvalidInput) {
				t.Fatalf("IDCT %v did not reject %v", dt, bad)
			}
		}
		if _, err := DCT2D([]float32{1, bad, 3, 4}, 2, 2, DctTypeII, DctNormOrtho); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("DCT2D did not reject %v", bad)
		}
		if _, err := IDCT2D([]float32{1, 2, bad, 4}, 2, 2, DctTypeIII, DctNormOrtho); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("IDCT2D did not reject %v", bad)
		}
	}

	// Contractive N=1 Ortho DCT-II / IDCT-III / DCT-IV must NOT spuriously overflow on 2e38.
	big := []float32{2.0e38}
	for _, dt := range []DctType{DctTypeII, DctTypeIV} {
		c, err := DCT(big, dt, DctNormOrtho)
		if err != nil {
			t.Fatalf("contractive N=1 %v failed: %v", dt, err)
		}
		assertClose(t, c, big, 1e-6)
		invType := dt
		if dt == DctTypeII {
			invType = DctTypeIII
		}
		r, err := IDCT(c, invType, DctNormOrtho)
		if err != nil {
			t.Fatalf("contractive N=1 IDCT %v failed: %v", invType, err)
		}
		assertClose(t, r, big, 1e-6)
	}

	// Genuine overflows fail closed without panic across DCT, IDCT, and 2D passes.
	if _, err := DCT([]float32{math.MaxFloat32}, DctTypeII, DctNormNone); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput on N=1 None overflow, got %v", err)
	}
	if _, err := DCT([]float32{math.MaxFloat32, math.MaxFloat32, math.MaxFloat32, math.MaxFloat32}, DctTypeII, DctNormOrtho); err == nil {
		t.Fatalf("expected error on 4x MaxFloat32 overflow")
	}
	if _, err := DCT([]float32{math.MaxFloat32, math.MaxFloat32, math.MaxFloat32, math.MaxFloat32}, DctTypeI, DctNormNone); err == nil {
		t.Fatalf("expected error on Type I MaxFloat32 overflow")
	}
	if _, err := DCT([]float32{math.MaxFloat32, math.MaxFloat32, math.MaxFloat32, math.MaxFloat32}, DctTypeIII, DctNormNone); err == nil {
		t.Fatalf("expected error on Type III MaxFloat32 overflow")
	}
	if _, err := DCT([]float32{math.MaxFloat32, math.MaxFloat32, math.MaxFloat32, math.MaxFloat32}, DctTypeIV, DctNormNone); err == nil {
		t.Fatalf("expected error on Type IV MaxFloat32 overflow")
	}
	if _, err := IDCT([]float32{math.MaxFloat32, math.MaxFloat32, math.MaxFloat32, math.MaxFloat32}, DctTypeII, DctNormNone); err == nil {
		t.Fatalf("expected error on IDCT Type II MaxFloat32 overflow")
	}
	if _, err := IDCT([]float32{math.MaxFloat32, math.MaxFloat32, math.MaxFloat32, math.MaxFloat32}, DctTypeIII, DctNormNone); err == nil {
		t.Fatalf("expected error on IDCT Type III MaxFloat32 overflow")
	}
	if _, err := IDCT([]float32{math.MaxFloat32, math.MaxFloat32, math.MaxFloat32, math.MaxFloat32}, DctTypeI, DctNormNone); err == nil {
		t.Fatalf("expected error on IDCT Type I MaxFloat32 overflow")
	}
	if _, err := IDCT([]float32{math.MaxFloat32, math.MaxFloat32, math.MaxFloat32, math.MaxFloat32}, DctTypeIV, DctNormNone); err == nil {
		t.Fatalf("expected error on IDCT Type IV MaxFloat32 overflow")
	}
	if _, err := DCT2D([]float32{math.MaxFloat32, math.MaxFloat32, math.MaxFloat32, math.MaxFloat32}, 2, 2, DctTypeII, DctNormNone); err == nil {
		t.Fatalf("expected error on 2D MaxFloat32 overflow")
	}
	// Column-pass overflow in DCT2D: each row of [1e38, 1e38] sums cleanly in row pass,
	// then column pass sums across rows and overflows float32.
	if _, err := DCT2D([]float32{1e38, 0, 1e38, 0}, 2, 2, DctTypeII, DctNormNone); err == nil {
		t.Fatalf("expected error on 2D column-pass overflow")
	}

	// Empty and invalid parameter errors.
	if _, err := DCT(nil, DctTypeII, DctNormOrtho); !errors.Is(err, ErrEmptyInput) {
		t.Fatalf("expected ErrEmptyInput, got %v", err)
	}
	if _, err := IDCT(nil, DctTypeIII, DctNormOrtho); !errors.Is(err, ErrEmptyInput) {
		t.Fatalf("expected ErrEmptyInput, got %v", err)
	}
	if _, err := DCT2D(nil, 8, 8, DctTypeII, DctNormOrtho); !errors.Is(err, ErrEmptyInput) {
		t.Fatalf("expected ErrEmptyInput for 2D empty image with valid dims, got %v", err)
	}
	if _, err := IDCT2D(nil, 8, 8, DctTypeIII, DctNormOrtho); !errors.Is(err, ErrEmptyInput) {
		t.Fatalf("expected ErrEmptyInput for 2D empty image with valid dims, got %v", err)
	}

	// Invalid type/norm/dims/length mismatches.
	for _, fn := range []func() error{
		func() error { _, err := DCT([]float32{1}, DctTypeI, DctNormOrtho); return err }, // N=1 < 2 for Type I (CWE-369)
		func() error { _, err := IDCT([]float32{1}, DctTypeI, DctNormOrtho); return err },
		func() error { _, err := DCT([]float32{1, 2}, DctType(99), DctNormOrtho); return err },
		func() error { _, err := DCT([]float32{1, 2}, DctTypeII, DctNorm(99)); return err },
		func() error { _, err := DCT2D([]float32{1, 2}, 1, 2, DctTypeI, DctNormOrtho); return err },
		func() error { _, err := DCT2D([]float32{1, 2}, 2, 2, DctType(99), DctNormOrtho); return err },
		func() error { _, err := DCT2D([]float32{1, 2, 3, 4}, 2, 2, DctTypeII, DctNorm(99)); return err },
		func() error { _, err := DCT2D(nil, 0, 8, DctTypeII, DctNormOrtho); return err },
		func() error { _, err := DCT2D(nil, 8, 0, DctTypeII, DctNormOrtho); return err },
		func() error { _, err := IDCT2D([]float32{1, 2}, 2, 2, DctTypeIII, DctNormOrtho); return err },
		func() error { _, err := DCT2D([]float32{1, 2}, MaxDCTLen+1, 2, DctTypeII, DctNormOrtho); return err },
		func() error { _, err := DCT2D([]float32{1, 2}, 2, MaxDCTLen+1, DctTypeII, DctNormOrtho); return err },
		func() error { _, err := DCT2D([]float32{1, 2}, math.MaxUint32, math.MaxUint32, DctTypeII, DctNormOrtho); return err },
		func() error { _, err := IDCT2D([]float32{1, 2}, math.MaxUint32, math.MaxUint32, DctTypeIII, DctNormOrtho); return err },
		func() error { _, err := DCT2D([]float32{1, 2}, 5000, 5000, DctTypeII, DctNormOrtho); return err },
	} {
		if err := fn(); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("expected ErrInvalidInput, got %v", err)
		}
	}

	// Subnormals and -0.0 flushed cleanly to +0.0.
	sub := float32(math.SmallestNonzeroFloat32) * 4.0
	negZero := float32(math.Copysign(0, -1))
	subSig := []float32{sub, -sub, sub * 2, negZero}
	for _, dt := range []DctType{DctTypeI, DctTypeII, DctTypeIII, DctTypeIV} {
		c, err := DCT(subSig, dt, DctNormOrtho)
		if err != nil {
			t.Fatalf("subnormal DCT %v failed: %v", dt, err)
		}
		assertNoDenormalsOrNegZero(t, c)
	}

	// CWE-400: oversized 1-D slices rejected before allocation.
	over1D := make([]float32, MaxDCTLen+1)
	if _, err := DCT(over1D, DctTypeII, DctNormOrtho); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for oversized 1D DCT, got %v", err)
	}
	if _, err := IDCT(over1D, DctTypeIII, DctNormOrtho); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for oversized 1D IDCT, got %v", err)
	}
	over1D = nil

	// Bluestein FFT bound exceeded -> ErrFFTError cleanly without OOM.
	nOverBluestein := (MaxDCTLen / 2) + 1
	overBS := make([]float32, nOverBluestein)
	if _, err := DCT(overBS, DctTypeII, DctNormOrtho); !errors.Is(err, ErrFFTError) {
		t.Fatalf("expected ErrFFTError for Bluestein > MaxDCTLen, got %v", err)
	}
	if _, err := DCT(overBS, DctTypeIV, DctNormOrtho); !errors.Is(err, ErrFFTError) {
		t.Fatalf("expected ErrFFTError for Type IV > MaxDCTLen/2, got %v", err)
	}
	overBS = nil
	overTypeI := make([]float32, (MaxDCTLen/2)+2)
	if _, err := DCT(overTypeI, DctTypeI, DctNormOrtho); !errors.Is(err, ErrFFTError) {
		t.Fatalf("expected ErrFFTError for Type I 2*(N-1) > MaxDCTLen, got %v", err)
	}
	overTypeI = nil

	// Internal helper negative/overflow checks.
	if _, ok := checkedMul(-1, 2); ok {
		t.Fatalf("checkedMul negative should fail")
	}
	if _, ok := checkedMul(math.MaxInt, 2); ok {
		t.Fatalf("checkedMul overflow should fail")
	}
	if n, ok := checkedMul(0, 5); !ok || n != 0 {
		t.Fatalf("checkedMul zero failed")
	}
	const maxPow2 = 1 << (bits.UintSize - 2)
	if got := nextPowerOfTwo(maxPow2); got != maxPow2 {
		t.Fatalf("nextPowerOfTwo(%d) = %d, want %d", maxPow2, got, maxPow2)
	}
	if nextPowerOfTwo(maxPow2+1) != 0 {
		t.Fatalf("nextPowerOfTwo(%d) overflow should return 0", maxPow2+1)
	}
	if nextPowerOfTwo(math.MaxInt) != 0 {
		t.Fatalf("nextPowerOfTwo(math.MaxInt) overflow should return 0")
	}
	if _, err := checkBluesteinConvLen(0); !errors.Is(err, ErrFFTError) {
		t.Fatalf("checkBluesteinConvLen(0) should fail")
	}
	if _, err := fftComplex([]float32{1, 2, 3}, false); !errors.Is(err, ErrFFTError) {
		t.Fatalf("fftComplex odd should fail")
	}
	if _, err := fftComplex(nil, false); !errors.Is(err, ErrFFTError) {
		t.Fatalf("fftComplex empty should fail")
	}
	overInternal := make([]float32, 2*(maxInternalFFTLen+1))
	if _, err := fftComplex(overInternal, false); !errors.Is(err, ErrFFTError) {
		t.Fatalf("fftComplex > maxInternalFFTLen should fail")
	}
	overInternal = nil
	overInternalSamples := make([]float32, maxInternalSamples+2)
	if _, err := fftComplex(overInternalSamples, false); !errors.Is(err, ErrFFTError) {
		t.Fatalf("fftComplex > maxInternalSamples should fail")
	}
	overInternalSamples = nil
	if _, err := bluesteinFFT([]float32{3.5, -1.25}, false); err != nil {
		t.Fatalf("bluesteinFFT N=1 should succeed: %v", err)
	}
	if _, err := bluesteinFFT([]float32{math.MaxFloat32, 0, math.MaxFloat32, 0, math.MaxFloat32, 0}, false); !errors.Is(err, ErrFFTError) {
		t.Fatalf("bluesteinFFT overflow should return ErrFFTError")
	}
}

func TestNextPowerOfTwo32And64BitRegression(t *testing.T) {
	const maxPow2 = 1 << (bits.UintSize - 2)
	cases := []struct {
		name string
		in   int
		want int
	}{
		{name: "negative", in: -8, want: 1},
		{name: "zero", in: 0, want: 1},
		{name: "one", in: 1, want: 1},
		{name: "two", in: 2, want: 2},
		{name: "three", in: 3, want: 4},
		{name: "max_pow2_minus_one", in: maxPow2 - 1, want: maxPow2},
		{name: "max_pow2_exact", in: maxPow2, want: maxPow2},
		{name: "max_pow2_plus_one_overflow", in: maxPow2 + 1, want: 0},
		{name: "max_int_overflow", in: math.MaxInt, want: 0},
	}
	for _, tc := range cases {
		tc := tc
		t.Run(tc.name, func(t *testing.T) {
			t.Parallel()
			if got := nextPowerOfTwo(tc.in); got != tc.want {
				t.Fatalf("nextPowerOfTwo(%d) = %d, want %d", tc.in, got, tc.want)
			}
		})
	}
}
