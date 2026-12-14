package dspcomplex

import (
	"bytes"
	"encoding/binary"
	"errors"
	"fmt"
	"math"
	"slices"
	"strings"
	"testing"
)

type splitMix64 struct {
	state uint64
}

func (s *splitMix64) nextUint64() uint64 {
	s.state += 0x9e3779b97f4a7c15
	z := s.state
	z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9
	z = (z ^ (z >> 27)) * 0x94d049bb133111eb
	return z ^ (z >> 31)
}

func sampleF32(rng *splitMix64) float32 {
	u := rng.nextUint64()
	mantissa := float32(u&0x00ffffff) / float32(0x01000000)
	return (mantissa * 2.0) - 1.0
}

func packF32LE(vals []float32) []byte {
	out := make([]byte, len(vals)*4)
	for i, v := range vals {
		binary.LittleEndian.PutUint32(out[i*4:i*4+4], math.Float32bits(v))
	}
	return out
}

func TestConstructorsAndProjections(t *testing.T) {
	c, err := FromReal([]float32{1.0, 2.0, 3.0})
	if err != nil {
		t.Fatal(err)
	}
	if c.Len() != 3 || c.IsEmpty() {
		t.Fatalf("unexpected Len/IsEmpty: %d %v", c.Len(), c.IsEmpty())
	}
	if !slices.Equal(c.Real(), []float32{1.0, 2.0, 3.0}) {
		t.Fatalf("Real = %v", c.Real())
	}
	if !slices.Equal(c.Imag(), []float32{0.0, 0.0, 0.0}) {
		t.Fatalf("Imag = %v", c.Imag())
	}

	c2, err := FromRealImag([]float32{1.0, 2.0, 3.0}, []float32{4.0, 5.0, 6.0})
	if err != nil {
		t.Fatal(err)
	}
	if !slices.Equal(c2.Real(), []float32{1.0, 2.0, 3.0}) || !slices.Equal(c2.Imag(), []float32{4.0, 5.0, 6.0}) {
		t.Fatalf("FromRealImag mismatch")
	}

	// Defensive copying on AsInterleaved / IntoInterleaved / FromInterleaved.
	orig := []float32{1.0, 2.0, 3.0, 4.0}
	c3, err := FromInterleaved(orig)
	if err != nil {
		t.Fatal(err)
	}
	orig[0] = 999.0
	gotInter := c3.AsInterleaved()
	if !slices.Equal(gotInter, []float32{1.0, 2.0, 3.0, 4.0}) {
		t.Fatalf("FromInterleaved aliased caller slice: %v", gotInter)
	}
	gotInter[1] = 888.0
	if !slices.Equal(c3.IntoInterleaved(), []float32{1.0, 2.0, 3.0, 4.0}) {
		t.Fatalf("AsInterleaved aliased internal buffer")
	}

	// Empty and zero-value tensors are well-defined.
	empty, err := TryFromReal(nil)
	if err != nil {
		t.Fatal(err)
	}
	var zeroTensor ComplexTensor
	for _, ct := range []ComplexTensor{empty, zeroTensor} {
		if ct.Len() != 0 || !ct.IsEmpty() {
			t.Fatalf("empty tensor invalid")
		}
		if len(ct.Real()) != 0 || len(ct.Imag()) != 0 || len(ct.Magnitude()) != 0 || len(ct.Phase()) != 0 || len(ct.AsInterleaved()) != 0 {
			t.Fatalf("empty accessors must be empty")
		}
		if !ct.Equal(empty) {
			t.Fatalf("empty and zero tensors must be Equal")
		}
	}
}

func TestMagnitudePhaseConjugateAndInterop(t *testing.T) {
	c, err := FromRealImag([]float32{3.0, -3.0, 0.0, 1.0}, []float32{4.0, -4.0, 0.0, 0.0})
	if err != nil {
		t.Fatal(err)
	}
	if !slices.Equal(c.Magnitude(), []float32{5.0, 5.0, 0.0, 1.0}) {
		t.Fatalf("Magnitude = %v", c.Magnitude())
	}

	angles, err := FromRealImag([]float32{1.0, 0.0, -1.0, 0.0}, []float32{0.0, 1.0, 0.0, -1.0})
	if err != nil {
		t.Fatal(err)
	}
	p := angles.Phase()
	pi := float32(math.Pi)
	wantP := []float32{0.0, pi / 2.0, pi, -pi / 2.0}
	for i := range wantP {
		if math.Abs(float64(p[i]-wantP[i])) > 1e-6 {
			t.Fatalf("Phase[%d] = %v, want %v", i, p[i], wantP[i])
		}
	}

	z, err := FromRealImag([]float32{1.0, 2.0, 3.0}, []float32{-4.0, 5.0, 0.0})
	if err != nil {
		t.Fatal(err)
	}
	conj := z.Conjugate()
	if !slices.Equal(conj.Real(), []float32{1.0, 2.0, 3.0}) || !slices.Equal(conj.Imag(), []float32{4.0, -5.0, 0.0}) {
		t.Fatalf("Conjugate mismatch: re=%v im=%v", conj.Real(), conj.Imag())
	}
	// Ensure zero imaginary component never becomes -0.0.
	if math.Signbit(float64(conj.Imag()[2])) {
		t.Fatalf("Conjugate produced -0.0 imaginary component")
	}
	if !conj.Conjugate().Equal(z) {
		t.Fatalf("double conjugation is not identity")
	}

	// Matrix-IR interop & String truncation.
	largeReal := make([]float32, 1000)
	ct, err := FromReal(largeReal)
	if err != nil {
		t.Fatal(err)
	}
	shape := ct.MatrixShape()
	if !slices.Equal(shape.Dims, []uint32{1000, 2}) || ct.MatrixDType() != DTypeF32 {
		t.Fatalf("unexpected MatrixShape/DType: %+v %v", shape, ct.MatrixDType())
	}
	s := ct.String()
	if !strings.Contains(s, "1000") || len(s) >= 200 {
		t.Fatalf("unexpected String() truncation: %q", s)
	}
	smallStr := z.String()
	if !strings.Contains(smallStr, "(1, -4)") {
		t.Fatalf("unexpected small String(): %q", smallStr)
	}
}

func TestWarrantBytesOperationsAndClaims(t *testing.T) {
	re := []float32{1.0, -2.5, 0.0}
	im := []float32{3.0, 4.0, float32(math.Copysign(0.0, -1))}
	reBytes := packF32LE(re)
	imBytes := packF32LE(im)

	// from_real(real: Bytes) -> output <= 2 * len(real)
	fromRealOut, err := FromRealBytes(reBytes)
	if err != nil {
		t.Fatal(err)
	}
	if len(fromRealOut) != 2*len(reBytes) {
		t.Fatalf("FromRealBytes length = %d, want %d", len(fromRealOut), 2*len(reBytes))
	}

	// from_real_imag(real: Bytes, imag: Bytes) -> output <= 2 * len(real)
	fromRIOut, err := FromRealImagBytes(reBytes, imBytes)
	if err != nil {
		t.Fatal(err)
	}
	if len(fromRIOut) != 2*len(reBytes) {
		t.Fatalf("FromRealImagBytes length = %d, want %d", len(fromRIOut), 2*len(reBytes))
	}

	// conjugate(tensor: Bytes) -> output <= len(tensor), and twice is identity.
	conj1, err := ConjugateBytes(fromRIOut)
	if err != nil {
		t.Fatal(err)
	}
	if len(conj1) != len(fromRIOut) {
		t.Fatalf("ConjugateBytes length mismatch")
	}
	conj2, err := ConjugateBytes(conj1)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(conj2, fromRIOut) {
		t.Fatalf("ConjugateBytes twice was not byte-identical")
	}

	// Warrant error contracts on Bytes operations.
	if _, err := FromRealImagBytes([]byte{0, 0, 0, 0}, []byte{0, 0}); !errors.Is(err, ErrLengthMismatch) {
		t.Fatalf("expected ErrLengthMismatch, got %v", err)
	}
	if _, err := FromRealBytes([]byte{1, 2, 3}); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for unaligned real bytes, got %v", err)
	}
	if _, err := FromRealImagBytes([]byte{1, 2, 3}, []byte{1, 2, 3}); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for unaligned real/imag bytes, got %v", err)
	}
	if _, err := ConjugateBytes([]byte{1, 2, 3}); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for unaligned tensor bytes, got %v", err)
	}
	if _, err := ConjugateBytes(packF32LE([]float32{1.0, 2.0, 3.0})); !errors.Is(err, ErrOddInterleavedLength) {
		t.Fatalf("expected ErrOddInterleavedLength, got %v", err)
	}
	if _, err := FromRealBytes(packF32LE([]float32{float32(math.NaN())})); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for NaN bytes, got %v", err)
	}
	if _, err := FromRealImagBytes(packF32LE([]float32{1.0}), packF32LE([]float32{float32(math.Inf(1))})); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for Inf bytes, got %v", err)
	}
	if _, err := ConjugateBytes(packF32LE([]float32{1.0, float32(math.NaN())})); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for NaN in ConjugateBytes, got %v", err)
	}
}

func TestHostileInputsAndZeroCVEBounds(t *testing.T) {
	// CWE-20: NaN, +Inf, -Inf rejected across all constructors.
	badVals := []float32{float32(math.NaN()), float32(math.Inf(1)), float32(math.Inf(-1))}
	for _, bad := range badVals {
		if _, err := TryFromReal([]float32{1.0, bad, 3.0}); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("TryFromReal(%v) err=%v", bad, err)
		}
		if _, err := FromReal([]float32{bad}); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("FromReal(%v) err=%v", bad, err)
		}
		if _, err := FromRealImag([]float32{1.0, bad}, []float32{0.0, 0.0}); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("FromRealImag(re=%v) err=%v", bad, err)
		}
		if _, err := FromRealImag([]float32{1.0, 2.0}, []float32{0.0, bad}); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("FromRealImag(im=%v) err=%v", bad, err)
		}
		if _, err := FromInterleaved([]float32{1.0, 2.0, bad, 4.0}); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("FromInterleaved(%v) err=%v", bad, err)
		}
	}

	// Length mismatch & odd interleaved length.
	if _, err := FromRealImag([]float32{1.0, 2.0}, []float32{3.0}); !errors.Is(err, ErrLengthMismatch) {
		t.Fatalf("expected ErrLengthMismatch, got %v", err)
	}
	if _, err := FromInterleaved([]float32{1.0, 2.0, 3.0}); !errors.Is(err, ErrOddInterleavedLength) {
		t.Fatalf("expected ErrOddInterleavedLength, got %v", err)
	}

	// Large finite pairs (1e20 and MaxFloat32) must produce finite magnitude, never +Inf.
	large := float32(1.0e20)
	lt, err := FromRealImag([]float32{large, math.MaxFloat32}, []float32{large, math.MaxFloat32})
	if err != nil {
		t.Fatal(err)
	}
	lm := lt.Magnitude()
	for i, m := range lm {
		if math.IsNaN(float64(m)) || math.IsInf(float64(m), 0) {
			t.Fatalf("Magnitude[%d] non-finite: %v", i, m)
		}
	}
	expectedLarge := float64(large) * math.Sqrt2
	if math.Abs(float64(lm[0])-expectedLarge)/expectedLarge > 1e-6 {
		t.Fatalf("Magnitude(1e20, 1e20) = %v, want %v", lm[0], expectedLarge)
	}
	if lm[1] != math.MaxFloat32 {
		t.Fatalf("Magnitude(MaxFloat32, MaxFloat32) = %v, want MaxFloat32", lm[1])
	}

	// Subnormal / denormal FTZ and -0.0 -> +0.0 DSP outputs.
	sub := float32(1e-35)
	subT, err := FromRealImag([]float32{sub, -0.0}, []float32{sub, -0.0})
	if err != nil {
		t.Fatal(err)
	}
	subMag := subT.Magnitude()
	if subMag[0] != 0.0 || math.Signbit(float64(subMag[0])) {
		t.Fatalf("expected FTZ +0.0 for sub-1e-30 magnitude, got %v", subMag[0])
	}
	subPhase := subT.Phase()
	for i, ph := range subPhase {
		if math.IsNaN(float64(ph)) || math.IsInf(float64(ph), 0) || math.Signbit(float64(ph)) && ph == 0 {
			t.Fatalf("Phase[%d] invalid: %v", i, ph)
		}
	}
	if flushOutput32(float32(math.NaN())) != 0.0 {
		t.Fatal("flushOutput32 failed on NaN")
	}

	// CWE-400: MaxSamples and Max*Bytes caps enforced upfront.
	overReal := make([]float32, MaxSamples+1)
	if _, err := TryFromReal(overReal); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for MaxSamples+1 real, got %v", err)
	}
	overImag := make([]float32, MaxSamples+1)
	if _, err := FromRealImag(overReal, overImag); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for MaxSamples+1 real_imag, got %v", err)
	}
	overReal = nil
	overImag = nil

	overInter := make([]float32, (MaxSamples+1)*2)
	if _, err := FromInterleaved(overInter); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for MaxSamples+1 interleaved, got %v", err)
	}
	overInter = nil

	overRealBytes := make([]byte, MaxRealBytes+1)
	if _, err := FromRealBytes(overRealBytes); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for MaxRealBytes+1, got %v", err)
	}
	if _, err := FromRealImagBytes(overRealBytes, overRealBytes); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for MaxRealBytes+1 real_imag, got %v", err)
	}
	overRealBytes = nil

	overInterBytes := make([]byte, MaxInterleavedBytes+1)
	if _, err := FromInterleavedBytes(overInterBytes); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for MaxInterleavedBytes+1, got %v", err)
	}

	// Nil *ComplexError & errors.As check.
	var nilErr *ComplexError
	if nilErr.Error() != "" || nilErr.Unwrap() != nil {
		t.Fatalf("nil *ComplexError behaved unexpectedly")
	}
	_, ceErr := FromInterleaved([]float32{1.0})
	var ce *ComplexError
	if !errors.As(ceErr, &ce) || ce.Error() == "" {
		t.Fatalf("errors.As(*ComplexError) failed: %v", ceErr)
	}
}

func TestPBTSplitMix64RoundTripAndPolarInvariants(t *testing.T) {
	rng := &splitMix64{state: 0xabcd123456789ef0}
	for iter := 0; iter < 100; iter++ {
		n := int(rng.nextUint64()%64) + 1
		re := make([]float32, n)
		im := make([]float32, n)
		for i := 0; i < n; i++ {
			re[i] = sampleF32(rng) * 100.0
			im[i] = sampleF32(rng) * 100.0
		}

		tensor, err := FromRealImag(re, im)
		if err != nil {
			t.Fatalf("iter %d: %v", iter, err)
		}
		if tensor.Len() != n || !slices.Equal(tensor.Real(), re) || !slices.Equal(tensor.Imag(), im) {
			t.Fatalf("iter %d component round-trip failed", iter)
		}

		// Interleaved float32 and bytes round-trips.
		raw := tensor.AsInterleaved()
		rebuilt, err := FromInterleaved(raw)
		if err != nil || !rebuilt.Equal(tensor) {
			t.Fatalf("iter %d interleaved round-trip failed: %v", iter, err)
		}
		rawBytes := tensor.ToInterleavedBytes()
		rebuiltBytes, err := FromInterleavedBytes(rawBytes)
		if err != nil || !rebuiltBytes.Equal(tensor) {
			t.Fatalf("iter %d bytes round-trip failed: %v", iter, err)
		}

		// Conjugation involution & magnitude preservation.
		conj := tensor.Conjugate()
		if !conj.Conjugate().Equal(tensor) || !slices.Equal(conj.Real(), tensor.Real()) {
			t.Fatalf("iter %d conjugation invariant failed", iter)
		}

		mag := tensor.Magnitude()
		conjMag := conj.Magnitude()
		phase := tensor.Phase()
		for i := 0; i < n; i++ {
			if math.IsNaN(float64(mag[i])) || math.IsInf(float64(mag[i]), 0) || mag[i] < 0 {
				t.Fatalf("iter %d invalid magnitude[%d]=%v", iter, i, mag[i])
			}
			scale := math.Max(float64(mag[i]), 1.0)
			if math.Abs(float64(mag[i]-conjMag[i])) > 1e-6*scale {
				t.Fatalf("iter %d |conj(z)| != |z|: %v vs %v", iter, mag[i], conjMag[i])
			}
			recRe := float64(mag[i]) * math.Cos(float64(phase[i]))
			recIm := float64(mag[i]) * math.Sin(float64(phase[i]))
			if math.Abs(recRe-float64(re[i])) > 1e-4*scale || math.Abs(recIm-float64(im[i])) > 1e-4*scale {
				t.Fatalf("iter %d polar reconstruction failed at %d", iter, i)
			}
		}
	}
}

func TestConcurrentComplexTensorAccessRace(t *testing.T) {
	tensor, err := FromRealImag([]float32{3.0, 0.0, -1.0, 5.0}, []float32{4.0, 1.0, 0.0, -12.0})
	if err != nil {
		t.Fatal(err)
	}

	const workers = 16
	t.Run("workers", func(t *testing.T) {
		for w := 0; w < workers; w++ {
			id := w
			t.Run(fmt.Sprintf("worker_%d", id), func(t *testing.T) {
				t.Parallel()
				for iter := 0; iter < 50; iter++ {
					r := tensor.Real()
					r[0] = float32(id) // Mutate caller copy only.
					_ = tensor.Imag()
					_ = tensor.Magnitude()
					_ = tensor.Phase()
					_ = tensor.Conjugate()
					_ = tensor.ToInterleavedBytes()
					_ = tensor.String()
				}
			})
		}
	})
	if tensor.Real()[0] != 3.0 {
		t.Fatalf("concurrent mutation leaked into ComplexTensor")
	}
}
