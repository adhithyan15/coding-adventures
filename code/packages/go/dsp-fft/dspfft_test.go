package dspfft

import (
	"errors"
	"fmt"
	"math"
	"testing"
)

// splitMix64 is a deterministic 64-bit PRNG matching code/packages/go/test-bootstrap/prng.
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

func naiveDFT(signal []float32, dir Direction) []float32 {
	n := len(signal) / 2
	sign := -1.0
	scale := 1.0
	if dir == Inverse {
		sign = 1.0
		scale = 1.0 / float64(n)
	}
	out := make([]float32, 2*n)
	for k := 0; k < n; k++ {
		var sr, si float64
		for nn := 0; nn < n; nn++ {
			theta := sign * 2.0 * math.Pi * float64(k) * float64(nn) / float64(n)
			wi, wr := math.Sincos(theta)
			xr := float64(signal[2*nn])
			xi := float64(signal[2*nn+1])
			sr += wr*xr - wi*xi
			si += wr*xi + wi*xr
		}
		out[2*k] = float32(sr * scale)
		out[2*k+1] = float32(si * scale)
	}
	return out
}

func TestComplexTensorOperations(t *testing.T) {
	ct, err := NewComplexFromReal([]float32{1, 2, 3})
	if err != nil {
		t.Fatalf("NewComplexFromReal failed: %v", err)
	}
	if ct.Len() != 3 || ct.IsEmpty() {
		t.Fatalf("unexpected Len=%d IsEmpty=%v", ct.Len(), ct.IsEmpty())
	}
	assertClose(t, ct.Real(), []float32{1, 2, 3}, 1e-7)
	assertClose(t, ct.Imag(), []float32{0, 0, 0}, 1e-7)
	if ct.MatrixShape() != [2]uint32{3, 2} {
		t.Fatalf("unexpected MatrixShape: %v", ct.MatrixShape())
	}

	// Verify AsInterleaved returns a defensive copy.
	inter := ct.AsInterleaved()
	inter[0] = 999
	if ct.Real()[0] != 1 {
		t.Fatalf("AsInterleaved mutated internal state")
	}

	ri, err := NewComplexFromRealImag([]float32{3, -3, 0, 1}, []float32{4, -4, 0, 0})
	if err != nil {
		t.Fatalf("NewComplexFromRealImag failed: %v", err)
	}
	assertClose(t, ri.Magnitude(), []float32{5, 5, 0, 1}, 1e-6)

	ph, err := NewComplexFromRealImag([]float32{1, 0, -1, 0}, []float32{0, 1, 0, -1})
	if err != nil {
		t.Fatalf("NewComplexFromRealImag phase failed: %v", err)
	}
	assertClose(t, ph.Phase(), []float32{0, float32(math.Pi / 2), float32(math.Pi), float32(-math.Pi / 2)}, 1e-6)

	conj := ri.Conjugate()
	assertClose(t, conj.Imag(), []float32{-4, 4, 0, 0}, 1e-7)
	if !conj.Conjugate().Equal(ri) {
		t.Fatalf("double conjugate must equal original")
	}
	if ri.Equal(ct) {
		t.Fatalf("different length tensors must not be equal")
	}
	if ri.Equal(conj) {
		t.Fatalf("tensor and non-real conjugate must not be equal")
	}

	empty, err := NewComplexFromReal(nil)
	if err != nil || !empty.IsEmpty() || empty.Len() != 0 {
		t.Fatalf("empty ComplexTensor failed: %v", err)
	}
}

func TestRadix2KnownVectorsAndRoundTrip(t *testing.T) {
	// Impulse -> all ones.
	n := 8
	impulse := make([]float32, 2*n)
	impulse[0] = 1
	spec, err := FFTScalar(impulse)
	if err != nil {
		t.Fatalf("FFTScalar impulse failed: %v", err)
	}
	assertNoDenormalsOrNegZero(t, spec)
	for k := 0; k < n; k++ {
		if !approxEq(spec[2*k], 1, 1e-6) || !approxEq(spec[2*k+1], 0, 1e-6) {
			t.Fatalf("impulse bin %d = (%g, %g)", k, spec[2*k], spec[2*k+1])
		}
	}

	// DC -> [N, 0, ...].
	dc := make([]float32, 2*n)
	for i := 0; i < n; i++ {
		dc[2*i] = 1
	}
	dcSpec, err := FFTScalar(dc)
	if err != nil {
		t.Fatalf("FFTScalar DC failed: %v", err)
	}
	if !approxEq(dcSpec[0], float32(n), 1e-5) {
		t.Fatalf("DC bin 0 = %g, want %d", dcSpec[0], n)
	}
	for k := 1; k < n; k++ {
		if !approxEq(dcSpec[2*k], 0, 1e-4) || !approxEq(dcSpec[2*k+1], 0, 1e-4) {
			t.Fatalf("DC bin %d = (%g, %g)", k, dcSpec[2*k], dcSpec[2*k+1])
		}
	}

	// Pure cosine concentrates in bins k0 and N-k0.
	nCos := 16
	k0 := 3
	cosSig := make([]float32, 2*nCos)
	for i := 0; i < nCos; i++ {
		cosSig[2*i] = float32(math.Cos(2.0 * math.Pi * float64(k0) * float64(i) / float64(nCos)))
	}
	cosSpec, err := FFTScalar(cosSig)
	if err != nil {
		t.Fatalf("FFTScalar cosine failed: %v", err)
	}
	half := float32(nCos) / 2
	for k := 0; k < nCos; k++ {
		mag := float32(math.Hypot(float64(cosSpec[2*k]), float64(cosSpec[2*k+1])))
		if k == k0 || k == nCos-k0 {
			if math.Abs(float64(mag-half)) > 1e-3 {
				t.Fatalf("cosine bin %d mag = %g, want %g", k, mag, half)
			}
		} else if mag > 1e-3 {
			t.Fatalf("cosine bin %d mag = %g, want ~0", k, mag)
		}
	}

	// Sweep N = 1, 2, 4, ..., 1024.
	for _, logN := range []int{0, 1, 2, 4, 6, 8, 10} {
		sz := 1 << logN
		orig := make([]float32, 2*sz)
		for i := 0; i < sz; i++ {
			orig[2*i] = float32(math.Sin(float64(i) * 0.1))
			orig[2*i+1] = float32(math.Cos(float64(i) * 0.07))
		}
		fwd, err := FFTScalar(orig)
		if err != nil {
			t.Fatalf("FFTScalar N=%d failed: %v", sz, err)
		}
		inv, err := IFFTScalar(fwd)
		if err != nil {
			t.Fatalf("IFFTScalar N=%d failed: %v", sz, err)
		}
		assertClose(t, inv, orig, 1e-3)
	}
}

func TestBluesteinAndPublicAPI(t *testing.T) {
	// N=1 identity.
	n1 := []float32{3.5, -1.25}
	for _, dir := range []Direction{Forward, Inverse} {
		got, err := BluesteinScalar(n1, dir)
		if err != nil {
			t.Fatalf("BluesteinScalar N=1 dir=%v failed: %v", dir, err)
		}
		assertClose(t, got, n1, 1e-7)
	}

	// Non-power-of-two sizes against naive DFT.
	for _, n := range []int{3, 5, 6, 7, 11, 12} {
		sig := make([]float32, 2*n)
		for i := 0; i < n; i++ {
			sig[2*i] = float32(math.Sin(float64(i)*0.4)) + 0.25
			sig[2*i+1] = float32(math.Cos(float64(i)*0.3)) - 0.1
		}
		got, err := BluesteinScalar(sig, Forward)
		if err != nil {
			t.Fatalf("BluesteinScalar N=%d failed: %v", n, err)
		}
		want := naiveDFT(sig, Forward)
		assertClose(t, got, want, 1e-4)

		inv, err := BluesteinScalar(got, Inverse)
		if err != nil {
			t.Fatalf("BluesteinScalar Inverse N=%d failed: %v", n, err)
		}
		assertClose(t, inv, sig, 1e-4)
	}

	// Public FFT/IFFT dispatch across real & complex, pow2 & non-pow2.
	for _, realSig := range [][]float32{
		{3.25},
		{1, 0, 0, 0},
		{1, 2, 3},
		{1, 2, 3, 4, 5},
		{1, 2, 3, 4, 5, 6, 7, 8},
	} {
		ct, err := FFT(realSig, false)
		if err != nil {
			t.Fatalf("FFT real len=%d failed: %v", len(realSig), err)
		}
		back, err := IFFT(ct)
		if err != nil {
			t.Fatalf("IFFT len=%d failed: %v", len(realSig), err)
		}
		assertClose(t, back.Real(), realSig, 1e-4)
		assertNoDenormalsOrNegZero(t, ct.AsInterleaved())
		assertNoDenormalsOrNegZero(t, back.AsInterleaved())
	}
}

func TestRFFTAndIRFFT(t *testing.T) {
	for n := 1; n <= 20; n++ {
		sig := make([]float32, n)
		for i := 0; i < n; i++ {
			sig[i] = float32(math.Sin(float64(i)*0.23)) + float32(i)*0.05
		}
		half, err := RFFT(sig)
		if err != nil {
			t.Fatalf("RFFT N=%d failed: %v", n, err)
		}
		if half.Len() != n/2+1 {
			t.Fatalf("RFFT N=%d bins=%d, want %d", n, half.Len(), n/2+1)
		}
		rec, err := IRFFT(half, uint32(n))
		if err != nil {
			t.Fatalf("IRFFT N=%d failed: %v", n, err)
		}
		assertClose(t, rec, sig, 1e-3)
		assertNoDenormalsOrNegZero(t, rec)
	}
}

func TestNormalizationModesAndWindows(t *testing.T) {
	sig := []float32{1.0, -0.5, 2.25, 0.75, -1.5, 0.25, 3.0}
	for _, norm := range []NormMode{NormBackward, NormForward, NormOrtho} {
		if !norm.Valid() || norm.String() == "" {
			t.Fatalf("unexpected NormMode metadata: %v", norm)
		}
		spec, err := FFTWithNorm(sig, false, norm)
		if err != nil {
			t.Fatalf("FFTWithNorm %v failed: %v", norm, err)
		}
		rec, err := IFFTWithNorm(spec, norm)
		if err != nil {
			t.Fatalf("IFFTWithNorm %v failed: %v", norm, err)
		}
		assertClose(t, rec.Real(), sig, 1e-4)

		half, err := RFFTWithNorm(sig, norm)
		if err != nil {
			t.Fatalf("RFFTWithNorm %v failed: %v", norm, err)
		}
		recR, err := IRFFTWithNorm(half, uint32(len(sig)), norm)
		if err != nil {
			t.Fatalf("IRFFTWithNorm %v failed: %v", norm, err)
		}
		assertClose(t, recR, sig, 1e-4)

		// Ortho preserves L2 energy directly.
		if norm == NormOrtho {
			var eTime, eFreq float64
			for _, x := range sig {
				eTime += float64(x) * float64(x)
			}
			inter := spec.AsInterleaved()
			for i := 0; i < len(sig); i++ {
				re := float64(inter[2*i])
				im := float64(inter[2*i+1])
				eFreq += re*re + im*im
			}
			if math.Abs(eTime-eFreq) > 1e-3 {
				t.Fatalf("Ortho Parseval mismatch: time=%g freq=%g", eTime, eFreq)
			}
		}
	}

	// Complex input with NormForward/NormOrtho on power-of-2.
	cSig := []float32{1, 2, 3, 4, 5, 6, 7, 8}
	for _, norm := range []NormMode{NormBackward, NormForward, NormOrtho} {
		sp, err := FFTWithNorm(cSig, true, norm)
		if err != nil {
			t.Fatalf("complex FFTWithNorm %v failed: %v", norm, err)
		}
		bk, err := IFFTWithNorm(sp, norm)
		if err != nil {
			t.Fatalf("complex IFFTWithNorm %v failed: %v", norm, err)
		}
		assertClose(t, bk.AsInterleaved(), cSig, 1e-4)
	}

	// Windowing: N=1 and N=8 across all window types.
	for _, wt := range []WindowType{WindowRectangular, WindowHann, WindowHamming, WindowBlackman} {
		if !wt.Valid() || wt.String() == "" {
			t.Fatalf("unexpected WindowType: %v", wt)
		}
		w1, err := GenerateWindow(1, wt)
		if err != nil {
			t.Fatalf("GenerateWindow N=1 %v failed: %v", wt, err)
		}
		assertClose(t, w1, []float32{1}, 1e-7)

		w8, err := GenerateWindow(8, wt)
		if err != nil {
			t.Fatalf("GenerateWindow N=8 %v failed: %v", wt, err)
		}
		// Symmetry check: w[i] == w[N-1-i].
		for i := 0; i < 4; i++ {
			if !approxEq(w8[i], w8[7-i], 1e-6) {
				t.Fatalf("window %v not symmetric at %d: %g vs %g", wt, i, w8[i], w8[7-i])
			}
		}
		app, err := ApplyWindow([]float32{1, 1, 1, 1, 1, 1, 1, 1}, wt)
		if err != nil {
			t.Fatalf("ApplyWindow %v failed: %v", wt, err)
		}
		assertClose(t, app, w8, 1e-6)
		assertNoDenormalsOrNegZero(t, app)
	}
}

func TestPBTSplitMix64(t *testing.T) {
	rng := newSplitMix64(0x123456789abcdef0)
	for _, n := range []int{1, 2, 3, 4, 5, 7, 8, 11, 16, 23, 32, 64, 100, 128} {
		cSig := make([]float32, 2*n)
		for i := range cSig {
			cSig[i] = sampleF32(rng)
		}
		spec, err := FFT(cSig, true)
		if err != nil {
			t.Fatalf("PBT FFT complex N=%d failed: %v", n, err)
		}
		back, err := IFFT(spec)
		if err != nil {
			t.Fatalf("PBT IFFT complex N=%d failed: %v", n, err)
		}
		assertClose(t, back.AsInterleaved(), cSig, 1e-4)

		rSig := make([]float32, n)
		for i := range rSig {
			rSig[i] = sampleF32(rng)
		}
		specR, err := FFT(rSig, false)
		if err != nil {
			t.Fatalf("PBT FFT real N=%d failed: %v", n, err)
		}
		backR, err := IFFT(specR)
		if err != nil {
			t.Fatalf("PBT IFFT real N=%d failed: %v", n, err)
		}
		assertClose(t, backR.Real(), rSig, 1e-4)

		half, err := RFFT(rSig)
		if err != nil {
			t.Fatalf("PBT RFFT N=%d failed: %v", n, err)
		}
		recR, err := IRFFT(half, uint32(n))
		if err != nil {
			t.Fatalf("PBT IRFFT N=%d failed: %v", n, err)
		}
		assertClose(t, recR, rSig, 1e-4)

		// Parseval's theorem: sum |x[n]|^2 == (1/N) * sum |X[k]|^2.
		var timeEnergy, freqEnergy float64
		for _, x := range rSig {
			timeEnergy += float64(x) * float64(x)
		}
		inter := specR.AsInterleaved()
		for k := 0; k < n; k++ {
			re := float64(inter[2*k])
			im := float64(inter[2*k+1])
			freqEnergy += re*re + im*im
		}
		freqEnergy /= float64(n)
		scale := math.Max(timeEnergy, 1.0)
		if math.Abs(timeEnergy-freqEnergy) > scale*1e-3 {
			t.Fatalf("Parseval mismatch N=%d: time=%g freq=%g", n, timeEnergy, freqEnergy)
		}
	}

	// Cross-check Bluestein vs Radix-2 on pow2.
	for _, n := range []int{2, 4, 8, 16} {
		sig := make([]float32, 2*n)
		for i := range sig {
			sig[i] = sampleF32(rng)
		}
		r2, err := FFTScalar(sig)
		if err != nil {
			t.Fatal(err)
		}
		bs, err := BluesteinScalar(sig, Forward)
		if err != nil {
			t.Fatal(err)
		}
		assertClose(t, r2, bs, 1e-4)
	}
}

func TestConcurrentRaceSafety(t *testing.T) {
	const workers = 16
	const iters = 25
	t.Run("workers", func(t *testing.T) {
		for w := 0; w < workers; w++ {
			id := w
			t.Run(fmt.Sprintf("worker_%d", id), func(t *testing.T) {
				t.Parallel()
				rng := newSplitMix64(uint64(id+1) * 0x9e3779b97f4a7c15)
				sizes := []int{4, 7, 16, 23}
				for iter := 0; iter < iters; iter++ {
					n := sizes[iter%len(sizes)]
					sig := make([]float32, n)
					for i := range sig {
						sig[i] = sampleF32(rng)
					}
					win, err := ApplyWindow(sig, WindowHann)
					if err != nil {
						t.Fatalf("worker %d ApplyWindow failed: %v", id, err)
					}
					spec, err := FFT(win, false)
					if err != nil {
						t.Fatalf("worker %d FFT failed: %v", id, err)
					}
					back, err := IFFT(spec)
					if err != nil {
						t.Fatalf("worker %d IFFT failed: %v", id, err)
					}
					if back.Len() != n {
						t.Fatalf("worker %d len mismatch: %d != %d", id, back.Len(), n)
					}
					half, err := RFFT(sig)
					if err != nil {
						t.Fatalf("worker %d RFFT failed: %v", id, err)
					}
					rec, err := IRFFT(half, uint32(n))
					if err != nil {
						t.Fatalf("worker %d IRFFT failed: %v", id, err)
					}
					if len(rec) != n {
						t.Fatalf("worker %d irfft len mismatch", id)
					}
				}
			})
		}
	})
}

func TestErrorMetadata(t *testing.T) {
	var nilErr *FftError
	if nilErr.Error() != "<nil>" || nilErr.Is(ErrInvalidInput) {
		t.Fatalf("nil FftError behaved unexpectedly")
	}
	e0 := errInvalid("bad")
	if !errors.Is(e0, ErrInvalidInput) || errors.Is(e0, errors.New("other")) || e0.Error() == "" {
		t.Fatalf("errInvalid metadata mismatch")
	}
	e1 := errNotPow2(3)
	if !errors.Is(e1, ErrNotPowerOfTwo) || errors.Is(e1, ErrInvalidInput) {
		t.Fatalf("errNotPow2 Is mismatch")
	}
	if e1.Error() == "" {
		t.Fatalf("empty error string")
	}
	var fe *FftError
	if !errors.As(e1, &fe) || fe.Length != 3 {
		t.Fatalf("errors.As failed for FftError")
	}
	if Direction(99).Valid() || Direction(99).String() == "" || Forward.String() == "" || Inverse.String() == "" {
		t.Fatalf("Direction metadata mismatch")
	}
	if NormMode(99).Valid() || NormMode(99).String() == "" {
		t.Fatalf("NormMode metadata mismatch")
	}
	if WindowType(99).Valid() || WindowType(99).String() == "" {
		t.Fatalf("WindowType metadata mismatch")
	}
}

func TestComplexTensorMagnitudeOverflowClampRegression(t *testing.T) {
	t.Run("hypot_exceeds_max_float32", func(t *testing.T) {
		t.Parallel()
		ct, err := NewComplexFromRealImag(
			[]float32{3e38, -3e38, math.MaxFloat32, 3, 1e-35},
			[]float32{3e38, 3e38, math.MaxFloat32, 4, 1e-35},
		)
		if err != nil {
			t.Fatalf("NewComplexFromRealImag failed: %v", err)
		}
		mags := ct.Magnitude()
		want := []float32{math.MaxFloat32, math.MaxFloat32, math.MaxFloat32, 5, 0}
		if len(mags) != len(want) {
			t.Fatalf("len(mags) = %d, want %d", len(mags), len(want))
		}
		for i := range want {
			if math.IsInf(float64(mags[i]), 0) || math.IsNaN(float64(mags[i])) {
				t.Fatalf("mags[%d] = %v, expected finite", i, mags[i])
			}
			if mags[i] != want[i] {
				t.Fatalf("mags[%d] = %g, want %g", i, mags[i], want[i])
			}
		}
	})

	t.Run("non_finite_internal_lanes", func(t *testing.T) {
		t.Parallel()
		ct := ComplexTensor{
			interleaved: []float32{
				float32(math.NaN()), 1,
				float32(math.Inf(1)), 0,
			},
		}
		mags := ct.Magnitude()
		if mags[0] != 0 || math.Float32bits(mags[0]) != 0 {
			t.Fatalf("NaN lane Magnitude = %g (bits %#x), want +0.0", mags[0], math.Float32bits(mags[0]))
		}
		if mags[1] != math.MaxFloat32 {
			t.Fatalf("Inf lane Magnitude = %g, want %g", mags[1], float32(math.MaxFloat32))
		}
	})
}
