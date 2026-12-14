package dspfft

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
	// dsp-fft.warrant empty rejections.
	for _, fn := range []func() error{
		func() error { _, err := FFTBytes(nil, false); return err },
		func() error { _, err := FFTBytes([]byte{}, true); return err },
		func() error { _, err := IFFTBytes(nil); return err },
		func() error { _, err := RFFTBytes(nil); return err },
		func() error { _, err := IRFFTBytes(nil, 4); return err },
		func() error { _, err := IRFFTBytes(make([]byte, 8), 0); return err },
		func() error { _, err := IRFFTBytes(make([]byte, 8), MaxFFTLen+1); return err },
	} {
		if err := fn(); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("expected ErrInvalidInput, got %v", err)
		}
	}

	// dsp-fft.warrant byte-length > 67108864 / 134217728 rejections (without huge allocations
	// where possible; allocate exact boundary+1 for real signal).
	overReal := make([]byte, MaxRealSignalBytes+1)
	if err := func() error { _, err := FFTBytes(overReal, false); return err }(); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for oversized FFTBytes signal, got %v", err)
	}
	if err := func() error { _, err := RFFTBytes(overReal); return err }(); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for oversized RFFTBytes signal, got %v", err)
	}
	overReal = nil

	overComplex := make([]byte, MaxComplexBytes+1)
	if err := func() error { _, err := IFFTBytes(overComplex); return err }(); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for oversized IFFTBytes spectrum, got %v", err)
	}
	if err := func() error { _, err := IRFFTBytes(overComplex, 4); return err }(); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for oversized IRFFTBytes half_spectrum, got %v", err)
	}
	overComplex = nil

	// Warrant error propagation on invalid FFT/IFFT/RFFT/IRFFT payloads.
	nanBytes := f32ToBytes([]float32{1, float32(math.NaN()), 2, 0})
	for _, fn := range []func() error{
		func() error { _, err := FFTBytes(nanBytes, false); return err },
		func() error { _, err := IFFTBytes(nanBytes); return err },
		func() error { _, err := RFFTBytes(nanBytes); return err },
		func() error { _, err := IRFFTBytes(nanBytes, 2); return err },
		func() error { _, err := IRFFTBytes(f32ToBytes([]float32{1, 0, 2, 0}), 8); return err },
		func() error {
			// N > MaxFFTLen inside IFFTBytes (16 MiB = 2M complex elements -> N > 1<<20).
			bigSpec := make([]byte, (MaxFFTLen+1)*8)
			_, err := IFFTBytes(bigSpec)
			return err
		},
	} {
		if err := fn(); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("expected ErrInvalidInput on warrant error propagation, got %v", err)
		}
	}

	// Unaligned byte slices rejected cleanly.
	for _, fn := range []func() error{
		func() error { _, err := FFTBytes([]byte{1, 2, 3}, false); return err },
		func() error { _, err := IFFTBytes([]byte{1, 2, 3, 4}); return err },
		func() error { _, err := RFFTBytes([]byte{1, 2}); return err },
		func() error { _, err := IRFFTBytes([]byte{1, 2, 3, 4}, 2); return err },
	} {
		if err := fn(); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("expected ErrInvalidInput for unaligned bytes, got %v", err)
		}
	}

	// Round-trip via warrant byte ops & output length bounds check.
	for _, n := range []int{1, 2, 3, 7, 8, 13, 16} {
		sig := make([]float32, n)
		for i := range sig {
			sig[i] = float32(i)*0.25 - 0.5
		}
		sigBytes := f32ToBytes(sig)

		specBytes, err := FFTBytes(sigBytes, false)
		if err != nil {
			t.Fatalf("FFTBytes N=%d failed: %v", n, err)
		}
		if len(specBytes) > 2*len(sigBytes) {
			t.Fatalf("warrant bound fft violated: out=%d > 2*in=%d", len(specBytes), 2*len(sigBytes))
		}
		recBytes, err := IFFTBytes(specBytes)
		if err != nil {
			t.Fatalf("IFFTBytes N=%d failed: %v", n, err)
		}
		if len(recBytes) > len(specBytes) {
			t.Fatalf("warrant bound ifft violated: out=%d > in=%d", len(recBytes), len(specBytes))
		}
		recCT, err := NewComplexFromInterleaved(bytesToF32(recBytes))
		if err != nil {
			t.Fatal(err)
		}
		assertClose(t, recCT.Real(), sig, 1e-4)

		halfBytes, err := RFFTBytes(sigBytes)
		if err != nil {
			t.Fatalf("RFFTBytes N=%d failed: %v", n, err)
		}
		if len(halfBytes) > len(sigBytes)+8 {
			t.Fatalf("warrant bound rfft violated: out=%d > in+8=%d", len(halfBytes), len(sigBytes)+8)
		}
		recRBytes, err := IRFFTBytes(halfBytes, uint64(n))
		if err != nil {
			t.Fatalf("IRFFTBytes N=%d failed: %v", n, err)
		}
		if len(recRBytes) > 4*n {
			t.Fatalf("warrant bound irfft violated: out=%d > 4*N=%d", len(recRBytes), 4*n)
		}
		assertClose(t, bytesToF32(recRBytes), sig, 1e-4)
	}
}

func TestHostileInputsAndBounds(t *testing.T) {
	// CWE-20: NaN, +Inf, -Inf rejected everywhere without panic.
	badVals := []float32{
		float32(math.NaN()),
		float32(math.Inf(1)),
		float32(math.Inf(-1)),
	}
	for _, bad := range badVals {
		if _, err := FFT([]float32{1, bad, 3, 4}, false); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("FFT real did not reject %v", bad)
		}
		if _, err := FFT([]float32{1, 0, bad, 0}, true); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("FFT complex did not reject %v", bad)
		}
		if _, err := FFTScalar([]float32{1, 0, bad, 0}); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("FFTScalar did not reject %v", bad)
		}
		if _, err := IFFTScalar([]float32{1, 0, bad, 0}); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("IFFTScalar did not reject %v", bad)
		}
		if _, err := BluesteinScalar([]float32{1, 0, bad, 0, 2, 0}, Forward); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("BluesteinScalar did not reject %v", bad)
		}
		if _, err := RFFT([]float32{1, bad, 3}); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("RFFT did not reject %v", bad)
		}
		if _, err := IRFFTScalar([]float32{1, bad, 2, 0}, 2); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("IRFFTScalar did not reject %v", bad)
		}
		if _, err := NewComplexFromReal([]float32{bad}); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("NewComplexFromReal did not reject %v", bad)
		}
		if _, err := NewComplexFromRealImag([]float32{1}, []float32{bad}); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("NewComplexFromRealImag did not reject %v", bad)
		}
		if _, err := NewComplexFromInterleaved([]float32{1, bad}); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("NewComplexFromInterleaved did not reject %v", bad)
		}
		if _, err := ApplyWindow([]float32{1, bad}, WindowHann); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("ApplyWindow did not reject %v", bad)
		}
	}

	// Overflow to non-finite during butterfly / Bluestein chirp sums fails closed.
	hugeReal := []float32{math.MaxFloat32, math.MaxFloat32, math.MaxFloat32, math.MaxFloat32}
	if _, err := FFT(hugeReal, false); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput on overflow FFT real, got %v", err)
	}
	if _, err := RFFT(hugeReal); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput on overflow RFFT, got %v", err)
	}
	hugeComplex := []float32{math.MaxFloat32, 0, math.MaxFloat32, 0}
	if _, err := FFTScalar(hugeComplex); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput on overflow FFTScalar, got %v", err)
	}
	hugeNonPow2 := []float32{math.MaxFloat32, 0, math.MaxFloat32, 0, math.MaxFloat32, 0}
	if _, err := BluesteinScalar(hugeNonPow2, Forward); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput on overflow BluesteinScalar, got %v", err)
	}
	if _, err := FFT(hugeNonPow2, true); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput on overflow non-pow2 complex FFT, got %v", err)
	}
	if _, err := FFT([]float32{math.MaxFloat32, math.MaxFloat32, math.MaxFloat32}, false); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput on overflow non-pow2 real FFT, got %v", err)
	}
	if _, err := RFFT([]float32{math.MaxFloat32, math.MaxFloat32, math.MaxFloat32}); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput on overflow non-pow2 RFFT, got %v", err)
	}
	if _, err := IFFT(ComplexTensor{interleaved: []float32{1, float32(math.NaN()), 2, 0}}); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput on NaN ComplexTensor IFFT, got %v", err)
	}
	if _, err := IFFT(ComplexTensor{interleaved: hugeNonPow2}); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput on overflow non-pow2 IFFT, got %v", err)
	}
	if _, err := IRFFTScalar([]float32{math.MaxFloat32, 0, math.MaxFloat32, 0, math.MaxFloat32, 0}, 4); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput on overflow IRFFTScalar, got %v", err)
	}
	// Overflow in Bluestein post-chirp (small enough not to overflow pre-chirp/conv, large enough to overflow final *).
	nearMax := []float32{2.0e38, 0, 2.0e38, 0, 2.0e38, 0}
	if _, err := BluesteinScalar(nearMax, Forward); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput on nearMax BluesteinScalar, got %v", err)
	}

	// Non-pow2 error on FFTScalar / IFFTScalar.
	if _, err := FFTScalar([]float32{1, 0, 2, 0, 3, 0}); !errors.Is(err, ErrNotPowerOfTwo) {
		t.Fatalf("expected ErrNotPowerOfTwo, got %v", err)
	}
	if _, err := IFFTScalar([]float32{1, 0, 2, 0, 3, 0}); !errors.Is(err, ErrNotPowerOfTwo) {
		t.Fatalf("expected ErrNotPowerOfTwo, got %v", err)
	}

	// Odd interleaved lengths and empty inputs fail closed.
	for _, fn := range []func() error{
		func() error { _, err := FFT(nil, false); return err },
		func() error { _, err := FFT(nil, true); return err },
		func() error { _, err := FFTScalar(nil); return err },
		func() error { _, err := IFFTScalar(nil); return err },
		func() error { _, err := BluesteinScalar(nil, Forward); return err },
		func() error { _, err := RFFT(nil); return err },
		func() error { _, err := IRFFTScalar(nil, 0); return err },
		func() error { _, err := IFFT(ComplexTensor{}); return err },
		func() error { _, err := IRFFT(ComplexTensor{}, 0); return err },
		func() error { _, err := FFT([]float32{1, 2, 3}, true); return err },
		func() error { _, err := FFTScalar([]float32{1, 2, 3}); return err },
		func() error { _, err := BluesteinScalar([]float32{1, 2, 3}, Forward); return err },
		func() error { _, err := IRFFTScalar([]float32{1, 0, 2}, 2); return err },
		func() error { _, err := IRFFTScalar([]float32{0, 0, 0, 0, 0, 0, 0, 0}, 8); return err },
		func() error { _, err := NewComplexFromRealImag([]float32{1}, []float32{1, 2}); return err },
		func() error { _, err := NewComplexFromInterleaved([]float32{1, 2, 3}); return err },
		func() error { _, err := GenerateWindow(0, WindowHann); return err },
		func() error { _, err := GenerateWindow(MaxFFTLen+1, WindowHann); return err },
		func() error { _, err := GenerateWindow(4, WindowType(99)); return err },
		func() error { _, err := ApplyWindow(nil, WindowHann); return err },
		func() error { _, err := FFTWithNorm([]float32{1, 2}, false, NormMode(99)); return err },
		func() error { _, err := IFFTWithNorm(ComplexTensor{}, NormMode(99)); return err },
		func() error { _, err := FFTScalarWithNorm([]float32{1, 0}, NormMode(99)); return err },
		func() error { _, err := IFFTScalarWithNorm([]float32{1, 0}, NormMode(99)); return err },
		func() error { _, err := BluesteinScalarWithNorm([]float32{1, 0}, Direction(99), NormBackward); return err },
		func() error { _, err := BluesteinScalarWithNorm([]float32{1, 0}, Forward, NormMode(99)); return err },
		func() error { _, err := RFFTWithNorm([]float32{1}, NormMode(99)); return err },
		func() error { _, err := IRFFTWithNorm(ComplexTensor{}, 1, NormMode(99)); return err },
	} {
		if err := fn(); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("expected ErrInvalidInput, got %v", err)
		}
	}

	// Subnormals and -0.0 flushed cleanly to +0.0 without NaN.
	sub := float32(math.SmallestNonzeroFloat32) * 4.0
	negZero := float32(math.Copysign(0, -1))
	subSig := []float32{sub, -sub, sub * 2, negZero}
	spec, err := FFT(subSig, false)
	if err != nil {
		t.Fatalf("subnormal FFT failed: %v", err)
	}
	assertNoDenormalsOrNegZero(t, spec.AsInterleaved())
	back, err := IFFT(spec)
	if err != nil {
		t.Fatalf("subnormal IFFT failed: %v", err)
	}
	assertNoDenormalsOrNegZero(t, back.AsInterleaved())

	// CWE-400 & CWE-190: MaxFFTLen+1 and Bluestein convolution length > MaxFFTLen rejected before allocation.
	overFFT := make([]float32, MaxFFTLen+1)
	if _, err := FFT(overFFT, false); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for FFT real > MaxFFTLen, got %v", err)
	}
	if _, err := RFFT(overFFT); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for RFFT > MaxFFTLen, got %v", err)
	}
	if _, err := ApplyWindow(overFFT, WindowHann); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for ApplyWindow > MaxFFTLen, got %v", err)
	}
	if _, err := IRFFTScalar([]float32{1, 0}, uint32(MaxFFTLen+1)); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for IRFFTScalar > MaxFFTLen, got %v", err)
	}
	overFFT = nil

	overComplexLen := make([]float32, 2*(MaxFFTLen+1))
	if _, err := FFTScalar(overComplexLen); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for FFTScalar > MaxFFTLen, got %v", err)
	}
	if _, err := IFFTScalar(overComplexLen); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for IFFTScalar > MaxFFTLen, got %v", err)
	}
	if _, err := FFT(overComplexLen, true); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for FFT complex > MaxFFTLen, got %v", err)
	}
	if _, err := BluesteinScalar(overComplexLen, Forward); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for BluesteinScalar > MaxFFTLen, got %v", err)
	}
	overComplexLen = nil

	// ComplexTensor oversized checks (> MaxSamples).
	overSamples := make([]float32, MaxSamples+1)
	if _, err := NewComplexFromReal(overSamples); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for NewComplexFromReal > MaxSamples, got %v", err)
	}
	if _, err := NewComplexFromRealImag(overSamples, overSamples); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for NewComplexFromRealImag > MaxSamples, got %v", err)
	}
	overSamples = nil

	overInterleaved := make([]float32, 2*(MaxSamples+1))
	if _, err := NewComplexFromInterleaved(overInterleaved); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for NewComplexFromInterleaved > MaxSamples, got %v", err)
	}
	if _, err := FFT(overInterleaved, true); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for FFT complex > MaxSamples, got %v", err)
	}
	if _, err := FFTScalar(overInterleaved); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for FFTScalar > MaxSamples, got %v", err)
	}
	if _, err := BluesteinScalar(overInterleaved, Forward); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for BluesteinScalar > MaxSamples, got %v", err)
	}
	if _, err := IFFT(ComplexTensor{interleaved: overInterleaved}); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for IFFT > MaxSamples, got %v", err)
	}
	overInterleaved = nil

	nOver := (MaxFFTLen / 2) + 1
	sigRealOver := make([]float32, nOver)
	if _, err := FFT(sigRealOver, false); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for Bluestein real overflow, got %v", err)
	}
	if _, err := RFFT(sigRealOver); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for RFFT Bluestein overflow, got %v", err)
	}
	sigRealOver = nil

	halfOver := make([]float32, (nOver/2+1)*2)
	if _, err := IRFFTScalar(halfOver, uint32(nOver)); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for IRFFT Bluestein overflow, got %v", err)
	}
	halfOver = nil

	sigComplexOver := make([]float32, 2*nOver)
	if _, err := BluesteinScalar(sigComplexOver, Forward); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for BluesteinScalar overflow, got %v", err)
	}
	sigComplexOver = nil

	if _, ok := checkedMul(-1, 2); ok {
		t.Fatalf("checkedMul should reject negative input")
	}
	if _, ok := checkedMul(math.MaxInt, 2); ok {
		t.Fatalf("checkedMul should reject overflow")
	}
	if n, ok := checkedMul(0, 5); !ok || n != 0 {
		t.Fatalf("checkedMul(0, 5) failed")
	}
	const maxPow2 = 1 << (bits.UintSize - 2)
	if got := nextPowerOfTwo(maxPow2); got != maxPow2 {
		t.Fatalf("nextPowerOfTwo(%d) = %d, want %d", maxPow2, got, maxPow2)
	}
	if nextPowerOfTwo(maxPow2+1) != 0 {
		t.Fatalf("nextPowerOfTwo(%d) should reject overflow", maxPow2+1)
	}
	if nextPowerOfTwo(math.MaxInt) != 0 {
		t.Fatalf("nextPowerOfTwo(math.MaxInt) should reject overflow")
	}
	if nextPowerOfTwo(0) != 1 {
		t.Fatalf("nextPowerOfTwo(0) should be 1")
	}
	if _, err := checkBluesteinConvLen(0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("checkBluesteinConvLen(0) should fail")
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
