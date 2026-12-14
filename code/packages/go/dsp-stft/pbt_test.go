package dspstft

import (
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

func (r *splitMix64) bounded(limit uint64) uint64 {
	if limit == 0 {
		return 0
	}
	return r.nextU64() % limit
}

func (r *splitMix64) sampleF32() float32 {
	u := r.nextU64()
	mantissa := float32(u&0x00ffffff) / float32(0x01000000)
	return mantissa*2.0 - 1.0
}

func TestPBTStftIstftCOLARoundTrip(t *testing.T) {
	rng := newSplitMix64(0xD505_1111_2222_3333)
	for _, nFFT := range []uint32{32, 64, 128} {
		hop := nFFT / 2
		for iter := 0; iter < 10; iter++ {
			n := int(nFFT) * (3 + int(rng.bounded(6)))
			sig := make([]float32, n)
			for i := range sig {
				sig[i] = rng.sampleF32()
			}
			spec, err := Stft(sig, nFFT, hop, WindowHann)
			if err != nil {
				t.Fatal(err)
			}
			rec, err := Istft(spec, nFFT, hop, WindowHann, uint32(n))
			if err != nil {
				t.Fatal(err)
			}
			if len(rec) != n {
				t.Fatalf("len=%d, want %d", len(rec), n)
			}
			pad := int(nFFT)
			for i := pad; i < n-pad; i++ {
				if math.Abs(float64(rec[i]-sig[i])) >= 1e-3 {
					t.Fatalf("COLA mismatch at %d: %g vs %g", i, rec[i], sig[i])
				}
			}
		}
	}
}

func TestPBTSpectrogramMelAndMfccInvariants(t *testing.T) {
	rng := newSplitMix64(0xD505_4444_5555_6666)
	for iter := 0; iter < 20; iter++ {
		const nFFT uint32 = 64
		const hop uint32 = 32
		const nMels uint32 = 12
		const nMFCC uint32 = 6
		sr := float32(8000.0) + float32(rng.bounded(40000))
		n := 128 + int(rng.bounded(256))
		sig := make([]float32, n)
		for i := range sig {
			sig[i] = rng.sampleF32()
		}
		expectedFrames := 1 + (n-int(nFFT))/int(hop)
		bins := int(nFFT)/2 + 1

		powSpec, err := Spectrogram(sig, nFFT, hop, WindowHann)
		if err != nil {
			t.Fatal(err)
		}
		if len(powSpec) != expectedFrames*bins {
			t.Fatalf("powSpec len=%d", len(powSpec))
		}
		for _, v := range powSpec {
			if !isFinite32(v) || v < 0 {
				t.Fatalf("bad powSpec value %v", v)
			}
		}

		logSpec, err := LogSpectrogram(sig, nFFT, hop, WindowHann)
		if err != nil {
			t.Fatal(err)
		}
		if len(logSpec) != len(powSpec) {
			t.Fatalf("logSpec len=%d", len(logSpec))
		}
		for _, v := range logSpec {
			if !isFinite32(v) {
				t.Fatalf("non-finite logSpec %v", v)
			}
		}

		melSpec, err := MelSpectrogram(sig, nFFT, hop, nMels, sr, WindowHann)
		if err != nil {
			t.Fatal(err)
		}
		if len(melSpec) != expectedFrames*int(nMels) {
			t.Fatalf("melSpec len=%d", len(melSpec))
		}
		for _, v := range melSpec {
			if !isFinite32(v) || v < 0 {
				t.Fatalf("bad melSpec %v", v)
			}
		}

		coeffs, err := Mfcc(sig, nFFT, hop, nMels, nMFCC, sr, WindowHann)
		if err != nil {
			t.Fatal(err)
		}
		if len(coeffs) != expectedFrames*int(nMFCC) {
			t.Fatalf("mfcc len=%d", len(coeffs))
		}
		for _, v := range coeffs {
			if !isFinite32(v) {
				t.Fatalf("non-finite mfcc %v", v)
			}
		}
	}
}

func TestPBTHzMelRoundTripAndFilterbankWeights(t *testing.T) {
	rng := newSplitMix64(0xD505_7777_8888_9999)
	for iter := 0; iter < 100; iter++ {
		hz := float32(rng.nextU64()&0xFFFF) * 0.3
		mel, err := HzToMel(hz)
		if err != nil {
			t.Fatal(err)
		}
		back, err := MelToHz(mel)
		if err != nil {
			t.Fatal(err)
		}
		tol := hz
		if tol < 1.0 {
			tol = 1.0
		}
		tol *= 1e-4
		if float32(math.Abs(float64(hz-back))) > tol {
			t.Fatalf("hz->mel->hz mismatch: %g -> %g -> %g", hz, mel, back)
		}
	}

	fb, err := MelFilterbank(24, 512, 16000)
	if err != nil {
		t.Fatal(err)
	}
	if len(fb) != 24*257 {
		t.Fatalf("fb len=%d", len(fb))
	}
	for _, w := range fb {
		if !isFinite32(w) || w < 0 {
			t.Fatalf("bad weight %v", w)
		}
	}
}

func TestPBTMatrixRuntimeAndBluesteinParity(t *testing.T) {
	rng := newSplitMix64(0xD505_AAAA_BBBB_CCCC)
	for _, wt := range []WindowType{WindowRectangular, WindowHamming, WindowHann, WindowBlackman} {
		sig := make([]float32, 64)
		for i := range sig {
			sig[i] = rng.sampleF32()
		}
		scalar, err := Stft(sig, 32, 16, wt)
		if err != nil {
			t.Fatal(err)
		}
		viaRT, err := StftViaRuntime(sig, 32, 16, wt)
		if err != nil {
			t.Fatal(err)
		}
		assertClose(t, viaRT, scalar, 1e-4)
	}

	// Non-power-of-two nFFT (Bluestein path) round-trip
	for _, nFFT := range []uint32{24, 50, 75} {
		hop := nFFT / 2
		n := int(nFFT) * 6
		sig := make([]float32, n)
		for i := range sig {
			sig[i] = rng.sampleF32()
		}
		spec, err := Stft(sig, nFFT, hop, WindowHann)
		if err != nil {
			t.Fatal(err)
		}
		rec, err := Istft(spec, nFFT, hop, WindowHann, uint32(n))
		if err != nil {
			t.Fatal(err)
		}
		assertClose(t, rec[int(nFFT):n-int(nFFT)], sig[int(nFFT):n-int(nFFT)], 1e-3)
	}
}
