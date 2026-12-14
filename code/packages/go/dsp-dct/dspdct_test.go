package dspdct

import (
	"errors"
	"fmt"
	"math"
	"testing"
)

type splitMix64 struct {
	state uint64
}

func newSplitMix64(seed uint64) *splitMix64 {
	return &splitMix64{state: seed}
}

func (r *splitMix64) nextU64() uint64 {
	r.state += 0x9e3779b97f4a7c15
	z := r.state
	z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9
	z = (z ^ (z >> 27)) * 0x94d049bb133111eb
	return z ^ (z >> 31)
}

func sampleF32(rng *splitMix64) float32 {
	u := rng.nextU64()
	mantissa := float32(u&0x00ffffff) / float32(0x01000000)
	return mantissa*2.0 - 1.0
}

func approxEq(a, b, tol float32) bool {
	scale := float32(math.Max(math.Max(math.Abs(float64(a)), math.Abs(float64(b))), 1.0))
	return float32(math.Abs(float64(a-b))) <= scale*tol
}

func assertClose(t *testing.T, got, want []float32, tol float32) {
	t.Helper()
	if len(got) != len(want) {
		t.Fatalf("length mismatch: got %d, want %d", len(got), len(want))
	}
	for i := range got {
		if !approxEq(got[i], want[i], tol) {
			t.Fatalf("mismatch at %d: got %g, want %g (tol %g)", i, got[i], want[i], tol)
		}
	}
}

func assertNoDenormalsOrNegZero(t *testing.T, buf []float32) {
	t.Helper()
	for i, v := range buf {
		if !isFinite32(v) {
			t.Fatalf("non-finite value at %d: %v", i, v)
		}
		if math.Float32bits(v) == 0x80000000 {
			t.Fatalf("negative zero found at %d", i)
		}
		if v != 0 && math.Abs(float64(v)) < DenormalThreshold {
			t.Fatalf("denormal below FTZ threshold at %d: %g", i, v)
		}
	}
}

// Naive O(N^2) mathematical oracles for DCT-I, II, III, IV.

func naiveDCTI(x []float32, norm DctNorm) []float32 {
	n := len(x)
	out := make([]float32, n)
	denom := float64(n - 1)
	for k := 0; k < n; k++ {
		if norm == DctNormOrtho {
			var acc float64
			for nn := 0; nn < n; nn++ {
				cn := 1.0
				if nn == 0 || nn == n-1 {
					cn = 1.0 / math.Sqrt2
				}
				acc += cn * float64(x[nn]) * math.Cos(math.Pi*float64(nn)*float64(k)/denom)
			}
			ck := 1.0
			if k == 0 || k == n-1 {
				ck = 1.0 / math.Sqrt2
			}
			out[k] = float32(math.Sqrt(2.0/denom) * ck * acc)
		} else {
			signEnd := 1.0
			if k%2 == 1 {
				signEnd = -1.0
			}
			acc := float64(x[0]) + signEnd*float64(x[n-1])
			for nn := 1; nn < n-1; nn++ {
				acc += 2.0 * float64(x[nn]) * math.Cos(math.Pi*float64(nn)*float64(k)/denom)
			}
			out[k] = float32(acc)
		}
	}
	return out
}

func naiveDCTII(x []float32, norm DctNorm) []float32 {
	n := len(x)
	nF := float64(n)
	out := make([]float32, n)
	for k := 0; k < n; k++ {
		var acc float64
		for nn := 0; nn < n; nn++ {
			acc += float64(x[nn]) * math.Cos(math.Pi*float64(k)*(2.0*float64(nn)+1.0)/(2.0*nF))
		}
		val := 2.0 * acc
		if norm == DctNormOrtho {
			if k == 0 {
				val *= math.Sqrt(1.0 / (4.0 * nF))
			} else {
				val *= math.Sqrt(1.0 / (2.0 * nF))
			}
		}
		out[k] = float32(val)
	}
	return out
}

func naiveDCTIII(x []float32, norm DctNorm) []float32 {
	n := len(x)
	nF := float64(n)
	out := make([]float32, n)
	for k := 0; k < n; k++ {
		if norm == DctNormOrtho {
			acc := float64(x[0]) / math.Sqrt(nF)
			s := math.Sqrt(2.0 / nF)
			for nn := 1; nn < n; nn++ {
				acc += s * float64(x[nn]) * math.Cos(math.Pi*float64(nn)*(2.0*float64(k)+1.0)/(2.0*nF))
			}
			out[k] = float32(acc)
		} else {
			acc := float64(x[0])
			for nn := 1; nn < n; nn++ {
				acc += 2.0 * float64(x[nn]) * math.Cos(math.Pi*float64(nn)*(2.0*float64(k)+1.0)/(2.0*nF))
			}
			out[k] = float32(acc)
		}
	}
	return out
}

func naiveDCTIV(x []float32, norm DctNorm) []float32 {
	n := len(x)
	nF := float64(n)
	out := make([]float32, n)
	for k := 0; k < n; k++ {
		var acc float64
		for nn := 0; nn < n; nn++ {
			acc += float64(x[nn]) * math.Cos(math.Pi*(2.0*float64(k)+1.0)*(2.0*float64(nn)+1.0)/(4.0*nF))
		}
		if norm == DctNormOrtho {
			out[k] = float32(math.Sqrt(2.0/nF) * acc)
		} else {
			out[k] = float32(2.0 * acc)
		}
	}
	return out
}

func naiveDCT2DII(image []float32, height, width int, norm DctNorm) []float32 {
	hF := float64(height)
	wF := float64(width)
	out := make([]float32, height*width)
	for kr := 0; kr < height; kr++ {
		for kc := 0; kc < width; kc++ {
			var acc float64
			for nr := 0; nr < height; nr++ {
				for nc := 0; nc < width; nc++ {
					tr := math.Pi * float64(kr) * (2.0*float64(nr) + 1.0) / (2.0 * hF)
					tc := math.Pi * float64(kc) * (2.0*float64(nc) + 1.0) / (2.0 * wF)
					acc += float64(image[nr*width+nc]) * math.Cos(tr) * math.Cos(tc)
				}
			}
			val := 4.0 * acc
			if norm == DctNormOrtho {
				sr := math.Sqrt(1.0 / (2.0 * hF))
				if kr == 0 {
					sr = math.Sqrt(1.0 / (4.0 * hF))
				}
				sc := math.Sqrt(1.0 / (2.0 * wF))
				if kc == 0 {
					sc = math.Sqrt(1.0 / (4.0 * wF))
				}
				val *= sr * sc
			}
			out[kr*width+kc] = float32(val)
		}
	}
	return out
}

func Test1DKnownVectorsAndNaiveParity(t *testing.T) {
	// Impulse DCT-II -> 2 cos(pi*k/(2N)).
	n := 8
	imp := make([]float32, n)
	imp[0] = 1
	gotImp, err := DCT(imp, DctTypeII, DctNormNone)
	if err != nil {
		t.Fatal(err)
	}
	for k := 0; k < n; k++ {
		want := float32(2.0 * math.Cos(math.Pi*float64(k)/(2.0*float64(n))))
		if !approxEq(gotImp[k], want, 1e-5) {
			t.Fatalf("impulse bin %d: got %g, want %g", k, gotImp[k], want)
		}
	}

	// DC DCT-II None & Ortho (pow2 and non-pow2).
	for _, sz := range []int{3, 8, 16} {
		dc := make([]float32, sz)
		for i := range dc {
			dc[i] = 1
		}
		cNone, err := DCT(dc, DctTypeII, DctNormNone)
		if err != nil {
			t.Fatal(err)
		}
		if !approxEq(cNone[0], float32(2*sz), 1e-4) {
			t.Fatalf("DC None N=%d bin 0 = %g", sz, cNone[0])
		}
		for k := 1; k < sz; k++ {
			if !approxEq(cNone[k], 0, 1e-3) {
				t.Fatalf("DC None N=%d bin %d = %g", sz, k, cNone[k])
			}
		}

		cOrtho, err := DCT(dc, DctTypeII, DctNormOrtho)
		if err != nil {
			t.Fatal(err)
		}
		if !approxEq(cOrtho[0], float32(math.Sqrt(float64(sz))), 1e-5) {
			t.Fatalf("DC Ortho N=%d bin 0 = %g", sz, cOrtho[0])
		}
	}

	// Parity against naive mathematical oracles for Types I, II, III, IV across pow2 and non-pow2.
	for _, sz := range []int{1, 2, 3, 4, 5, 7, 8, 12, 16, 23} {
		sig := make([]float32, sz)
		for i := range sig {
			sig[i] = float32(math.Sin(float64(i)*0.7-1.1)) + 0.15
		}

		for _, norm := range []DctNorm{DctNormNone, DctNormOrtho} {
			// Type II
			gotII, err := DCT(sig, DctTypeII, norm)
			if err != nil {
				t.Fatalf("DCT-II N=%d norm=%v: %v", sz, norm, err)
			}
			assertClose(t, gotII, naiveDCTII(sig, norm), 1e-4)
			assertNoDenormalsOrNegZero(t, gotII)

			// Type III
			gotIII, err := DCT(sig, DctTypeIII, norm)
			if err != nil {
				t.Fatalf("DCT-III N=%d norm=%v: %v", sz, norm, err)
			}
			assertClose(t, gotIII, naiveDCTIII(sig, norm), 1e-4)

			// Type IV
			gotIV, err := DCT(sig, DctTypeIV, norm)
			if err != nil {
				t.Fatalf("DCT-IV N=%d norm=%v: %v", sz, norm, err)
			}
			assertClose(t, gotIV, naiveDCTIV(sig, norm), 1e-4)

			// Type I (N >= 2)
			if sz >= 2 {
				gotI, err := DCT(sig, DctTypeI, norm)
				if err != nil {
					t.Fatalf("DCT-I N=%d norm=%v: %v", sz, norm, err)
				}
				assertClose(t, gotI, naiveDCTI(sig, norm), 1e-4)
			}
		}
	}
}

func Test1DRoundTripsAllTypes(t *testing.T) {
	for _, sz := range []int{1, 2, 3, 5, 8, 16, 31, 64} {
		sig := make([]float32, sz)
		for i := range sig {
			sig[i] = float32(math.Sin(float64(i)*0.5-float64(sz)*0.25)) + 0.3
		}
		for _, norm := range []DctNorm{DctNormNone, DctNormOrtho} {
			// II -> III
			c2, err := DCT(sig, DctTypeII, norm)
			if err != nil {
				t.Fatal(err)
			}
			r2, err := IDCT(c2, DctTypeIII, norm)
			if err != nil {
				t.Fatal(err)
			}
			assertClose(t, r2, sig, 1e-3)

			// III -> II (under Ortho)
			if norm == DctNormOrtho {
				c3, err := DCT(sig, DctTypeIII, norm)
				if err != nil {
					t.Fatal(err)
				}
				r3, err := IDCT(c3, DctTypeII, norm)
				if err != nil {
					t.Fatal(err)
				}
				assertClose(t, r3, sig, 1e-3)
			}

			// IV -> IV
			c4, err := DCT(sig, DctTypeIV, norm)
			if err != nil {
				t.Fatal(err)
			}
			r4, err := IDCT(c4, DctTypeIV, norm)
			if err != nil {
				t.Fatal(err)
			}
			assertClose(t, r4, sig, 1e-3)

			// I -> I (N >= 2)
			if sz >= 2 {
				c1, err := DCT(sig, DctTypeI, norm)
				if err != nil {
					t.Fatal(err)
				}
				r1, err := IDCT(c1, DctTypeI, norm)
				if err != nil {
					t.Fatal(err)
				}
				assertClose(t, r1, sig, 1e-3)
			}
		}
	}
}

func Test2DTransformsAndNaiveOracle(t *testing.T) {
	// 8x8 constant DC block -> 256 at (0,0), 0 elsewhere.
	dc8 := make([]float32, 64)
	for i := range dc8 {
		dc8[i] = 1
	}
	coeffs, err := DCT2D(dc8, 8, 8, DctTypeII, DctNormNone)
	if err != nil {
		t.Fatal(err)
	}
	if !approxEq(coeffs[0], 256, 1e-3) {
		t.Fatalf("8x8 DC coeff[0] = %g, want 256", coeffs[0])
	}
	for i := 1; i < len(coeffs); i++ {
		if !approxEq(coeffs[i], 0, 1e-3) {
			t.Fatalf("8x8 DC coeff[%d] = %g, want 0", i, coeffs[i])
		}
	}

	// 4x4 None and 8x8 Ortho vs naive 2D oracle.
	img4 := make([]float32, 16)
	for i := range img4 {
		img4[i] = float32(math.Sin(float64(i)*0.3 - 0.5))
	}
	got4, err := DCT2D(img4, 4, 4, DctTypeII, DctNormNone)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, got4, naiveDCT2DII(img4, 4, 4, DctNormNone), 1e-4)

	img8 := make([]float32, 64)
	for i := range img8 {
		img8[i] = float32(math.Cos(float64(i) * 0.07))
	}
	got8, err := DCT2D(img8, 8, 8, DctTypeII, DctNormOrtho)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, got8, naiveDCT2DII(img8, 8, 8, DctNormOrtho), 1e-4)

	// 2D round-trips for Types I, II/III, IV on non-square and non-pow2 shapes.
	for _, dim := range [][2]uint32{{3, 5}, {8, 8}, {8, 16}} {
		h, w := dim[0], dim[1]
		img := make([]float32, h*w)
		for i := range img {
			img[i] = float32(math.Sin(float64(i)*0.1)) + 0.3
		}
		c2, err := DCT2D(img, h, w, DctTypeII, DctNormOrtho)
		if err != nil {
			t.Fatal(err)
		}
		r2, err := IDCT2D(c2, h, w, DctTypeIII, DctNormOrtho)
		if err != nil {
			t.Fatal(err)
		}
		assertClose(t, r2, img, 1e-3)

		c1, err := DCT2D(img, h, w, DctTypeI, DctNormOrtho)
		if err != nil {
			t.Fatal(err)
		}
		r1, err := IDCT2D(c1, h, w, DctTypeI, DctNormOrtho)
		if err != nil {
			t.Fatal(err)
		}
		assertClose(t, r1, img, 1e-3)

		c4, err := DCT2D(img, h, w, DctTypeIV, DctNormOrtho)
		if err != nil {
			t.Fatal(err)
		}
		r4, err := IDCT2D(c4, h, w, DctTypeIV, DctNormOrtho)
		if err != nil {
			t.Fatal(err)
		}
		assertClose(t, r4, img, 1e-3)
	}
}

func TestPBTSplitMix64(t *testing.T) {
	rng := newSplitMix64(0xa1b2c3d4e5f60718)
	for _, n := range []int{1, 2, 3, 4, 5, 7, 8, 12, 16, 23, 31, 32, 64, 100} {
		sig := make([]float32, n)
		for i := range sig {
			sig[i] = sampleF32(rng)
		}

		// Parseval energy conservation + roundtrip for Ortho II/III, IV, and I.
		var eTime float64
		for _, x := range sig {
			eTime += float64(x) * float64(x)
		}
		checkEnergy := func(label string, coeffs []float32) {
			var eFreq float64
			for _, c := range coeffs {
				eFreq += float64(c) * float64(c)
			}
			scale := math.Max(eTime, 1.0)
			if math.Abs(eTime-eFreq) > scale*1e-3 {
				t.Fatalf("%s N=%d energy mismatch: time=%g freq=%g", label, n, eTime, eFreq)
			}
		}

		c2, err := DCT(sig, DctTypeII, DctNormOrtho)
		if err != nil {
			t.Fatal(err)
		}
		checkEnergy("DCT-II", c2)
		r2, err := IDCT(c2, DctTypeIII, DctNormOrtho)
		if err != nil {
			t.Fatal(err)
		}
		assertClose(t, r2, sig, 1e-3)

		c4, err := DCT(sig, DctTypeIV, DctNormOrtho)
		if err != nil {
			t.Fatal(err)
		}
		checkEnergy("DCT-IV", c4)
		r4, err := IDCT(c4, DctTypeIV, DctNormOrtho)
		if err != nil {
			t.Fatal(err)
		}
		assertClose(t, r4, sig, 1e-3)

		if n >= 2 {
			c1, err := DCT(sig, DctTypeI, DctNormOrtho)
			if err != nil {
				t.Fatal(err)
			}
			checkEnergy("DCT-I", c1)
			r1, err := IDCT(c1, DctTypeI, DctNormOrtho)
			if err != nil {
				t.Fatal(err)
			}
			assertClose(t, r1, sig, 1e-3)
		}
	}

	// 2D PBT roundtrip & Parseval energy conservation.
	for _, dim := range [][2]uint32{{1, 1}, {2, 2}, {3, 4}, {4, 4}, {5, 3}, {8, 8}, {7, 6}} {
		h, w := dim[0], dim[1]
		img := make([]float32, int(h)*int(w))
		var eTime float64
		for i := range img {
			img[i] = sampleF32(rng)
			eTime += float64(img[i]) * float64(img[i])
		}
		c2d, err := DCT2D(img, h, w, DctTypeII, DctNormOrtho)
		if err != nil {
			t.Fatal(err)
		}
		r2d, err := IDCT2D(c2d, h, w, DctTypeIII, DctNormOrtho)
		if err != nil {
			t.Fatal(err)
		}
		assertClose(t, r2d, img, 1e-3)

		var eFreq float64
		for _, c := range c2d {
			eFreq += float64(c) * float64(c)
		}
		if math.Abs(eTime-eFreq) > math.Max(eTime, 1.0)*1e-3 {
			t.Fatalf("2D energy mismatch %dx%d: time=%g freq=%g", h, w, eTime, eFreq)
		}
	}
}

func TestConcurrentRaceSafety(t *testing.T) {
	const workers = 16
	const iters = 20
	t.Run("workers", func(t *testing.T) {
		for w := 0; w < workers; w++ {
			id := w
			t.Run(fmt.Sprintf("worker_%d", id), func(t *testing.T) {
				t.Parallel()
				rng := newSplitMix64(uint64(id+1) * 0x9e3779b97f4a7c15)
				for iter := 0; iter < iters; iter++ {
					n := 4 + (iter % 9)
					sig := make([]float32, n)
					for i := range sig {
						sig[i] = sampleF32(rng)
					}
					c2, err := DCT(sig, DctTypeII, DctNormOrtho)
					if err != nil {
						t.Fatalf("worker %d DCT failed: %v", id, err)
					}
					if _, err := IDCT(c2, DctTypeIII, DctNormOrtho); err != nil {
						t.Fatalf("worker %d IDCT failed: %v", id, err)
					}
					c4, err := DCT(sig, DctTypeIV, DctNormOrtho)
					if err != nil {
						t.Fatalf("worker %d DCT-IV failed: %v", id, err)
					}
					if _, err := IDCT(c4, DctTypeIV, DctNormOrtho); err != nil {
						t.Fatalf("worker %d IDCT-IV failed: %v", id, err)
					}
					img := make([]float32, 16)
					for i := range img {
						img[i] = sampleF32(rng)
					}
					c2d, err := DCT2D(img, 4, 4, DctTypeII, DctNormOrtho)
					if err != nil {
						t.Fatalf("worker %d DCT2D failed: %v", id, err)
					}
					if _, err := IDCT2D(c2d, 4, 4, DctTypeIII, DctNormOrtho); err != nil {
						t.Fatalf("worker %d IDCT2D failed: %v", id, err)
					}
				}
			})
		}
	})
}

func TestErrorAndEnumMetadata(t *testing.T) {
	var nilErr *DctError
	if nilErr.Error() != "<nil>" || nilErr.Is(ErrInvalidInput) {
		t.Fatalf("nil DctError behaved unexpectedly")
	}
	e1 := errEmpty()
	if !errors.Is(e1, ErrEmptyInput) || errors.Is(e1, ErrInvalidInput) || e1.Error() == "" {
		t.Fatalf("errEmpty metadata mismatch")
	}
	e2 := errFFT("boom")
	if !errors.Is(e2, ErrFFTError) || e2.Error() == "" {
		t.Fatalf("errFFT metadata mismatch")
	}
	e3 := errInvalid("bad")
	if !errors.Is(e3, ErrInvalidInput) || errors.Is(e3, errors.New("other")) || e3.Error() == "" {
		t.Fatalf("errInvalid metadata mismatch")
	}
	for _, dt := range []DctType{DctTypeI, DctTypeII, DctTypeIII, DctTypeIV} {
		if !dt.Valid() || dt.String() == "" {
			t.Fatalf("DctType %d invalid", dt)
		}
	}
	if DctType(99).Valid() || DctType(99).String() == "" {
		t.Fatalf("DctType(99) metadata mismatch")
	}
	for _, dn := range []DctNorm{DctNormNone, DctNormOrtho} {
		if !dn.Valid() || dn.String() == "" {
			t.Fatalf("DctNorm %d invalid", dn)
		}
	}
	if DctNorm(99).Valid() || DctNorm(99).String() == "" {
		t.Fatalf("DctNorm(99) metadata mismatch")
	}
}
