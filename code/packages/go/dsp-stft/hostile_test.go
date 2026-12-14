package dspstft

import (
	"errors"
	"fmt"
	"math"
	"math/bits"
	"testing"
)

func TestHostileCWE20NonFiniteAndDomainErrors(t *testing.T) {
	nan := float32(math.NaN())
	posInf := float32(math.Inf(1))
	negInf := float32(math.Inf(-1))

	for _, bad := range []float32{nan, posInf, negInf} {
		if _, err := Stft([]float32{1, bad}, 2, 1, WindowHann); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("Stft bad %v -> %v", bad, err)
		}
		if _, err := Istft([]float32{1, bad, 0, 0}, 2, 1, WindowHann, 4); !errors.Is(err, ErrInvalidSpectrogram) {
			t.Fatalf("Istft bad %v -> %v", bad, err)
		}
		if _, err := Spectrogram([]float32{1, bad}, 2, 1, WindowHann); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("Spectrogram bad %v -> %v", bad, err)
		}
		if _, err := LogSpectrogram([]float32{1, bad}, 2, 1, WindowHann); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("LogSpectrogram bad %v -> %v", bad, err)
		}
		if _, err := MelSpectrogram([]float32{1, bad}, 2, 1, 4, 16000, WindowHann); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("MelSpectrogram bad %v -> %v", bad, err)
		}
		if _, err := Mfcc([]float32{1, bad}, 2, 1, 4, 2, 16000, WindowHann); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("Mfcc bad %v -> %v", bad, err)
		}
		if _, err := StftViaRuntime([]float32{1, bad}, 2, 1, WindowHann); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("StftViaRuntime bad %v -> %v", bad, err)
		}
		if _, err := MelFilterbank(40, 512, bad); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("MelFilterbank bad %v -> %v", bad, err)
		}
		if _, err := HzToMel(bad); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("HzToMel bad %v -> %v", bad, err)
		}
		if _, err := MelToHz(bad); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("MelToHz bad %v -> %v", bad, err)
		}
	}

	if _, err := HzToMel(-1); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("HzToMel(-1) -> %v", err)
	}
	if _, err := MelToHz(-1); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("MelToHz(-1) -> %v", err)
	}
	if _, err := MelToHz(1000000); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("MelToHz overflow -> %v", err)
	}

	// Invalid WindowType values rejected cleanly without panic
	if _, err := Window(WindowType(99), 8); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Window invalid -> %v", err)
	}
	if _, err := Stft([]float32{1, 2, 3, 4}, 4, 2, WindowType(99)); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Stft invalid window -> %v", err)
	}
	if _, err := Istft([]float32{1, 0, 0, 0, 0, 0}, 4, 2, WindowType(99), 4); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Istft invalid window -> %v", err)
	}
	if _, err := BuildStftGraph(4, 4, 2, WindowType(99)); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("BuildStftGraph invalid window -> %v", err)
	}
}

func TestHostileCWE20SubnormalSampleRateAndPowerOverflow(t *testing.T) {
	negZero := float32(math.Copysign(0, -1))
	for _, tinySR := range []float32{0, negZero, -16000, math.SmallestNonzeroFloat32, 1e-40} {
		if _, err := MelFilterbank(40, 512, tinySR); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("MelFilterbank(%e) accepted", tinySR)
		}
		if _, err := MelSpectrogram(make([]float32, 512), 512, 256, 40, tinySR, WindowHann); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("MelSpectrogram(%e) accepted", tinySR)
		}
	}

	hot := make([]float32, 64)
	for i := range hot {
		hot[i] = 1e20
	}
	if _, err := Spectrogram(hot, 64, 32, WindowRectangular); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Spectrogram overflow -> %v", err)
	}
	if _, err := LogSpectrogram(hot, 64, 32, WindowRectangular); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("LogSpectrogram overflow -> %v", err)
	}
	if _, err := MelSpectrogram(hot, 64, 32, 16, 16000, WindowRectangular); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("MelSpectrogram overflow -> %v", err)
	}
	if _, err := Mfcc(hot, 64, 32, 16, 8, 16000, WindowRectangular); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Mfcc overflow -> %v", err)
	}
}

func TestHostileCWE190AndCWE400CapsBeforeAllocation(t *testing.T) {
	if _, err := Stft(nil, 64, 32, WindowHann); !errors.Is(err, ErrEmptySignal) {
		t.Fatalf("Stft empty -> %v", err)
	}
	if _, err := Istft(nil, 64, 32, WindowHann, 64); !errors.Is(err, ErrInvalidSpectrogram) {
		t.Fatalf("Istft empty -> %v", err)
	}
	if _, err := Stft(make([]float32, 32), 64, 16, WindowHann); !errors.Is(err, ErrSignalTooShort) {
		t.Fatalf("Stft short -> %v", err)
	}
	if _, err := Stft(make([]float32, 64), 0, 32, WindowHann); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Stft nFFT=0 -> %v", err)
	}
	if _, err := Stft(make([]float32, 64), 64, 0, WindowHann); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Stft hop=0 -> %v", err)
	}
	if _, err := Stft(make([]float32, 64), MaxFFTLen+1, 32, WindowHann); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Stft nFFT>Max -> %v", err)
	}
	if _, err := Window(WindowHann, 0); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Window(0) -> %v", err)
	}
	if _, err := Window(WindowHann, MaxFFTLen+1); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Window(>Max) -> %v", err)
	}

	if _, err := Istft(make([]float32, 66), 0, 32, WindowHann, 64); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Istft nFFT=0 -> %v", err)
	}
	if _, err := Istft(make([]float32, 66), 64, 0, WindowHann, 64); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Istft hop=0 -> %v", err)
	}
	if _, err := Istft(make([]float32, 66), 64, 32, WindowHann, 0); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Istft outLen=0 -> %v", err)
	}
	if _, err := Istft(make([]float32, 66), MaxFFTLen+1, 32, WindowHann, 64); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Istft nFFT>Max -> %v", err)
	}
	if _, err := Istft(make([]float32, 66), 64, 32, WindowHann, MaxSamples+1); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Istft outLen>Max -> %v", err)
	}
	if _, err := Istft(make([]float32, 100), 64, 32, WindowHann, 64); !errors.Is(err, ErrInvalidSpectrogram) {
		t.Fatalf("Istft misaligned -> %v", err)
	}
	oversized := make([]float32, MaxSamples+1)
	if _, err := Istft(oversized, 64, 32, WindowHann, 64); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Istft oversized -> %v", err)
	}
	if _, err := Stft(oversized, 64, 32, WindowHann); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Stft oversized -> %v", err)
	}
	if _, err := StftViaRuntime(oversized, 64, 32, WindowHann); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("StftViaRuntime oversized -> %v", err)
	}

	// Mel / MFCC bounds
	if _, err := MelFilterbank(0, 64, 16000); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("MelFilterbank nMels=0 -> %v", err)
	}
	if _, err := MelFilterbank(64, 0, 16000); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("MelFilterbank nFFT=0 -> %v", err)
	}
	if _, err := MelFilterbank(MaxSamples+1, 64, 16000); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("MelFilterbank nMels>Max -> %v", err)
	}
	if _, err := MelSpectrogram(make([]float32, 1024), 65536, 32768, 1000, 16000, WindowHann); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("MelSpectrogram oversized fb -> %v", err)
	}
	if _, err := Mfcc(make([]float32, 64), 64, 32, 16, 0, 16000, WindowHann); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Mfcc nMFCC=0 -> %v", err)
	}
	if _, err := Mfcc(make([]float32, 64), 64, 32, 16, 17, 16000, WindowHann); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Mfcc nMFCC>nMels -> %v", err)
	}

	// Graph caps
	if _, err := BuildStftGraph(0, 64, 32, WindowHann); !errors.Is(err, ErrEmptySignal) {
		t.Fatalf("BuildStftGraph len=0 -> %v", err)
	}
	if _, err := BuildStftGraph(math.MaxUint32, 64, 32, WindowHann); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("BuildStftGraph u32::MAX -> %v", err)
	}
	if _, err := BuildStftGraph(MaxFrames+10, 2, 1, WindowHann); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("BuildStftGraph >MaxFrames -> %v", err)
	}
	if _, err := BuildStftGraph(1<<25, 2, 1, WindowRectangular); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("BuildStftGraph op product -> %v", err)
	}
	if _, err := BuildStftGraph(128, 50, 25, WindowHann); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("BuildStftGraph non-pow2 -> %v", err)
	}
	if _, err := BuildStftGraph(128, 1, 1, WindowHann); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("BuildStftGraph nFFT=1 -> %v", err)
	}
	if _, err := BuildStftGraph(32, 64, 16, WindowHann); !errors.Is(err, ErrSignalTooShort) {
		t.Fatalf("BuildStftGraph short -> %v", err)
	}

	// Matrix validation
	if _, err := NewRealMatrix(0, 4, nil); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("NewRealMatrix 0 rows -> %v", err)
	}
	if _, err := NewRealMatrix(1<<20, 1<<20, nil); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("NewRealMatrix overflow -> %v", err)
	}
	if _, err := NewRealMatrix(2, 2, []float32{1, 2}); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("NewRealMatrix mismatch -> %v", err)
	}
	if _, err := NewRealMatrix(1, 1, []float32{float32(math.NaN())}); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("NewRealMatrix NaN -> %v", err)
	}
	var nilCM *ComplexMatrix
	if _, err := nilCM.Powers(); !errors.Is(err, ErrInvalidSpectrogram) {
		t.Fatalf("nilCM.Powers -> %v", err)
	}
	badCM := &ComplexMatrix{Frames: 1, Bins: 1, Data: []float32{1}}
	if _, err := badCM.Powers(); !errors.Is(err, ErrInvalidSpectrogram) {
		t.Fatalf("badCM.Powers -> %v", err)
	}
	hotCM := &ComplexMatrix{Frames: 1, Bins: 1, Data: []float32{1e20, 1e20}}
	if _, err := hotCM.Magnitudes(); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("hotCM.Magnitudes overflow -> %v", err)
	}
	if _, ok := checkedMul(-1, 2); ok {
		t.Fatal("negative checkedMul should fail")
	}
	if _, ok := checkedMul(math.MaxInt, 2); ok {
		t.Fatal("overflow checkedMul should fail")
	}

	// Matrix bounds/overflow regression tests (Round-1 audit PoCs).
	half := 1 << (bits.UintSize / 2)
	if re, im, ok := (&ComplexMatrix{Frames: 1, Bins: 1, Data: []float32{1}}).At(0, 0); ok || re != 0 || im != 0 {
		t.Fatalf("short ComplexMatrix.At should fail closed, got (%v, %v, %v)", re, im, ok)
	}
	if row, ok := (&RealMatrix{Rows: 1, Cols: -1}).Row(0); ok || row != nil {
		t.Fatalf("negative Cols Row should fail closed, got (%v, %v)", row, ok)
	}
	if v, ok := (&RealMatrix{Rows: half + 1, Cols: half, Data: []float32{42}}).At(half, 0); ok || v != 0 {
		t.Fatalf("overflow RealMatrix.At aliased OOB: (%v, %v)", v, ok)
	}
	if row, ok := (&RealMatrix{Rows: half + 1, Cols: half, Data: []float32{42}}).Row(half); ok || row != nil {
		t.Fatalf("overflow RealMatrix.Row aliased OOB: (%v, %v)", row, ok)
	}
	if re, im, ok := (&ComplexMatrix{Frames: half + 1, Bins: half, Data: []float32{42, 7}}).At(half, 0); ok || re != 0 || im != 0 {
		t.Fatalf("overflow ComplexMatrix.At aliased OOB: (%v, %v, %v)", re, im, ok)
	}
	if _, ok := (&RealMatrix{}).At(0, 0); ok {
		t.Fatal("zero RealMatrix.At should fail closed")
	}
	if _, ok := (&RealMatrix{Rows: 1, Cols: 2, Data: []float32{1}}).At(0, 1); ok {
		t.Fatal("short Data RealMatrix.At should fail closed")
	}
	if _, ok := (&RealMatrix{Rows: 1, Cols: 2, Data: []float32{1}}).Row(0); ok {
		t.Fatal("short Data RealMatrix.Row should fail closed")
	}
	if _, ok := (&RealMatrix{Rows: 2, Cols: math.MaxInt, Data: []float32{1}}).At(1, 1); ok {
		t.Fatal("addition-overflow RealMatrix.At should fail closed")
	}
	if _, ok := (&RealMatrix{Rows: 2, Cols: math.MaxInt, Data: []float32{1}}).Row(1); ok {
		t.Fatal("addition-overflow RealMatrix.Row should fail closed")
	}
	if _, _, ok := (&ComplexMatrix{}).At(0, 0); ok {
		t.Fatal("zero ComplexMatrix.At should fail closed")
	}
	if _, _, ok := (&ComplexMatrix{Frames: 2, Bins: math.MaxInt, Data: []float32{1, 2}}).At(1, 1); ok {
		t.Fatal("addition-overflow ComplexMatrix.At should fail closed")
	}
	if _, _, ok := (&ComplexMatrix{Frames: 1, Bins: math.MaxInt, Data: []float32{1, 2}}).At(0, math.MaxInt/2+1); ok {
		t.Fatal("2x-overflow ComplexMatrix.At should fail closed")
	}
}

func TestHostileWarrantBytesContract(t *testing.T) {
	if _, err := StftBytes(nil, 64, 32, 0); !errors.Is(err, ErrEmptySignal) {
		t.Fatalf("StftBytes empty -> %v", err)
	}
	if _, err := StftBytes([]byte{1, 2, 3}, 64, 32, 0); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("StftBytes misaligned -> %v", err)
	}
	if _, err := StftBytes([]byte{0, 0, 0, 0}, 64, 32, 99); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("StftBytes bad window -> %v", err)
	}
	if _, err := IstftBytes(nil, 64, 32, 0, 64); !errors.Is(err, ErrInvalidSpectrogram) {
		t.Fatalf("IstftBytes empty -> %v", err)
	}
	if _, err := IstftBytes([]byte{1, 2, 3}, 64, 32, 0, 64); !errors.Is(err, ErrInvalidSpectrogram) {
		t.Fatalf("IstftBytes misaligned -> %v", err)
	}
	if _, err := IstftBytes([]byte{0, 0, 0, 0}, 64, 32, 99, 64); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("IstftBytes bad window -> %v", err)
	}
	if _, err := SpectrogramBytes(nil, 64, 32, 0); !errors.Is(err, ErrEmptySignal) {
		t.Fatalf("SpectrogramBytes empty -> %v", err)
	}
	if _, err := SpectrogramBytes([]byte{1, 2}, 64, 32, 0); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("SpectrogramBytes misaligned -> %v", err)
	}
	if _, err := SpectrogramBytes([]byte{0, 0, 0, 0}, 64, 32, 99); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("SpectrogramBytes bad window -> %v", err)
	}
	if _, err := LogSpectrogramBytes(nil, 64, 32, 0); !errors.Is(err, ErrEmptySignal) {
		t.Fatalf("LogSpectrogramBytes empty -> %v", err)
	}
	if _, err := LogSpectrogramBytes([]byte{1, 2}, 64, 32, 0); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("LogSpectrogramBytes misaligned -> %v", err)
	}
	if _, err := LogSpectrogramBytes([]byte{0, 0, 0, 0}, 64, 32, 99); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("LogSpectrogramBytes bad window -> %v", err)
	}

	// Oversized byte buffers (> MaxSignalBytes) and inner errors
	bigSigB := make([]byte, MaxSignalBytes+4)
	nanB := encodeFloat32LE([]float32{float32(math.NaN()), 1.0})
	if _, err := StftBytes(bigSigB, 64, 32, 0); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("StftBytes >MaxSignalBytes -> %v", err)
	}
	if _, err := StftBytes(nanB, 2, 1, 0); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("StftBytes NaN -> %v", err)
	}
	if _, err := IstftBytes(bigSigB, 64, 32, 0, 64); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("IstftBytes >MaxSignalBytes -> %v", err)
	}
	if _, err := IstftBytes(nanB, 2, 1, 0, 4); !errors.Is(err, ErrInvalidSpectrogram) {
		t.Fatalf("IstftBytes NaN -> %v", err)
	}
	if _, err := SpectrogramBytes(bigSigB, 64, 32, 0); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("SpectrogramBytes >MaxSignalBytes -> %v", err)
	}
	if _, err := SpectrogramBytes(nanB, 2, 1, 0); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("SpectrogramBytes NaN -> %v", err)
	}
	if _, err := LogSpectrogramBytes(bigSigB, 64, 32, 0); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("LogSpectrogramBytes >MaxSignalBytes -> %v", err)
	}
	if _, err := LogSpectrogramBytes(nanB, 2, 1, 0); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("LogSpectrogramBytes NaN -> %v", err)
	}
}

func TestHostileInternalFFTAndEdgeCases(t *testing.T) {
	// Direct edge-case tests for embedded FFT, Bluestein, rfft, irfft, dct2Ortho
	nan := float32(math.NaN())
	if _, err := fftScalar([]float32{1}, true); !errors.Is(err, ErrFFT) {
		t.Fatalf("fftScalar odd len -> %v", err)
	}
	if _, err := fftScalar(make([]float32, 6), true); !errors.Is(err, ErrFFT) {
		t.Fatalf("fftScalar non-pow2 -> %v", err)
	}
	if _, err := fftScalar([]float32{nan, 0}, true); !errors.Is(err, ErrFFT) {
		t.Fatalf("fftScalar NaN -> %v", err)
	}
	if _, err := fftScalar([]float32{math.MaxFloat32, 0, math.MaxFloat32, 0}, true); !errors.Is(err, ErrFFT) {
		t.Fatalf("fftScalar overflow -> %v", err)
	}
	if _, err := fftScalar(make([]float32, MaxSamples+2), true); !errors.Is(err, ErrFFT) {
		t.Fatalf("fftScalar >MaxSamples -> %v", err)
	}

	// Bluestein edge cases: n=1, n>MaxFFTLen/2 non-pow2, odd len, NaN, overflow
	if b1, err := bluesteinScalar([]float32{3.5, -1.25}, true); err != nil || b1[0] != 3.5 || b1[1] != -1.25 {
		t.Fatalf("bluesteinScalar n=1 -> (%v, %v)", b1, err)
	}
	if _, err := checkBluesteinConvLen(0); !errors.Is(err, ErrFFT) {
		t.Fatalf("checkBluesteinConvLen(0) -> %v", err)
	}
	if _, err := checkBluesteinConvLen((MaxFFTLen / 2) + 1); !errors.Is(err, ErrFFT) {
		t.Fatalf("checkBluesteinConvLen > MaxFFTLen -> %v", err)
	}
	if _, err := bluesteinScalar([]float32{1}, true); !errors.Is(err, ErrFFT) {
		t.Fatalf("bluesteinScalar odd -> %v", err)
	}
	if _, err := bluesteinScalar([]float32{nan, 0, 1, 0, 2, 0}, true); !errors.Is(err, ErrFFT) {
		t.Fatalf("bluesteinScalar NaN -> %v", err)
	}
	if _, err := bluesteinScalar([]float32{math.MaxFloat32, 0, math.MaxFloat32, 0, math.MaxFloat32, 0}, true); !errors.Is(err, ErrFFT) {
		t.Fatalf("bluesteinScalar overflow -> %v", err)
	}
	if _, err := bluesteinScalar(make([]float32, MaxSamples+2), true); !errors.Is(err, ErrFFT) {
		t.Fatalf("bluesteinScalar >MaxSamples -> %v", err)
	}

	// rfftScalar & irfftScalar edge cases
	if _, err := rfftScalar(nil); !errors.Is(err, ErrFFT) {
		t.Fatalf("rfftScalar empty -> %v", err)
	}
	if _, err := rfftScalar(make([]float32, MaxFFTLen+1)); !errors.Is(err, ErrFFT) {
		t.Fatalf("rfftScalar >MaxFFTLen -> %v", err)
	}
	if _, err := rfftScalar([]float32{nan}); !errors.Is(err, ErrFFT) {
		t.Fatalf("rfftScalar NaN -> %v", err)
	}
	if _, err := rfftScalar(make([]float32, (MaxFFTLen/2)+1)); !errors.Is(err, ErrFFT) {
		t.Fatalf("rfftScalar non-pow2 conv overflow -> %v", err)
	}
	if _, err := irfftScalar([]float32{1, 0}, 0); !errors.Is(err, ErrFFT) {
		t.Fatalf("irfftScalar outLen=0 -> %v", err)
	}
	if _, err := irfftScalar([]float32{1, 0}, MaxFFTLen+1); !errors.Is(err, ErrFFT) {
		t.Fatalf("irfftScalar >MaxFFTLen -> %v", err)
	}
	if _, err := irfftScalar([]float32{1}, 1); !errors.Is(err, ErrFFT) {
		t.Fatalf("irfftScalar odd spec -> %v", err)
	}
	if _, err := irfftScalar([]float32{nan, 0}, 1); !errors.Is(err, ErrFFT) {
		t.Fatalf("irfftScalar NaN -> %v", err)
	}
	if _, err := irfftScalar([]float32{1, 0, 2, 0}, 4); !errors.Is(err, ErrFFT) {
		t.Fatalf("irfftScalar bin count mismatch -> %v", err)
	}
	if _, err := irfftScalar(make([]float32, (((MaxFFTLen/2)+1)/2+1)*2), uint32((MaxFFTLen/2)+1)); !errors.Is(err, ErrFFT) {
		t.Fatalf("irfftScalar non-pow2 conv overflow -> %v", err)
	}

	// dct2Ortho edge cases
	if _, err := dct2Ortho(nil); !errors.Is(err, ErrFFT) {
		t.Fatalf("dct2Ortho empty -> %v", err)
	}
	if _, err := dct2Ortho(make([]float32, MaxFFTLen+1)); !errors.Is(err, ErrFFT) {
		t.Fatalf("dct2Ortho >MaxFFTLen -> %v", err)
	}
	if _, err := dct2Ortho([]float32{nan}); !errors.Is(err, ErrFFT) {
		t.Fatalf("dct2Ortho NaN -> %v", err)
	}
	if _, err := dct2Ortho([]float32{math.MaxFloat32, math.MaxFloat32, math.MaxFloat32, math.MaxFloat32}); !errors.Is(err, ErrFFT) {
		t.Fatalf("dct2Ortho overflow -> %v", err)
	}

	// Stft / Istft / Mel / Graph additional edge cases
	if out, err := Stft([]float32{1, 2, 3, 4}, 2, math.MaxUint32, WindowHann); err != nil || len(out) != 4 {
		t.Fatalf("Stft huge hop -> (%v, %v)", out, err)
	}
	if _, err := Stft(make([]float32, MaxFrames+2), 2, 1, WindowRectangular); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Stft >MaxFrames -> %v", err)
	}
	if _, err := Istft(make([]float32, 4*(MaxFrames+1)), 2, 1, WindowRectangular, 4); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Istft >MaxFrames -> %v", err)
	}
	// Istft with more frames than fit in outputLength (exercises frameStartGlobal >= outLen64)
	if rec, err := Istft([]float32{1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0}, 2, 2, WindowRectangular, 3); err != nil || len(rec) != 3 {
		t.Fatalf("Istft truncated outputLength -> (%v, %v)", rec, err)
	}
	if _, err := MelFilterbank(40, MaxFFTLen+1, 16000); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("MelFilterbank nFFT>MaxFFTLen -> %v", err)
	}
	if fbBig, err := MelFilterbank(40, 512, math.MaxFloat32); err != nil || len(fbBig) != 40*257 {
		t.Fatalf("MelFilterbank MaxFloat32 sr -> (%d, %v)", len(fbBig), err)
	}
	if _, err := MelFilterbank(1000, 65536, 16000); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("MelFilterbank >MaxSamples -> %v", err)
	}
	// Stft outLen > MaxSamples and Bluestein >MaxFFTLen inside Stft/Istft
	if _, err := Stft(make([]float32, 1<<20), 1024, 1, WindowRectangular); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("Stft outLen > MaxSamples -> %v", err)
	}
	if _, err := Stft(make([]float32, 600000), 600000, 1, WindowRectangular); !errors.Is(err, ErrFFT) {
		t.Fatalf("Stft Bluestein conv > MaxFFTLen -> %v", err)
	}
	if _, err := Stft([]float32{math.MaxFloat32, math.MaxFloat32}, 2, 1, WindowRectangular); !errors.Is(err, ErrFFT) {
		t.Fatalf("Stft FFT overflow -> %v", err)
	}
	if _, err := Istft([]float32{math.MaxFloat32, 0, math.MaxFloat32, 0}, 2, 1, WindowRectangular, 2); !errors.Is(err, ErrFFT) {
		t.Fatalf("Istft irfft overflow -> %v", err)
	}
	// With nFFT=16, WindowHann, DC = 0.9*MaxFloat32: irfft gives frame[1] = 0.9/16*MaxFloat32,
	// and edge sample 1 has small w[1] (~0.043), so dividing by norm[1]=w[1]^2 overflows to +Inf.
	bigFrame := make([]float32, 18)
	bigFrame[0] = math.MaxFloat32 * 0.9
	if _, err := Istft(bigFrame, 16, 8, WindowHann, 16); !errors.Is(err, ErrInvalidSpectrogram) {
		t.Fatalf("Istft OLA overflow -> %v", err)
	}
	if _, err := MelSpectrogram(make([]float32, 40000), 2, 1, 1024, 16000, WindowRectangular); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("MelSpectrogram outLen > MaxSamples -> %v", err)
	}
	if _, err := StftViaRuntime([]float32{math.MaxFloat32, math.MaxFloat32}, 2, 1, WindowRectangular); !errors.Is(err, ErrFFT) {
		t.Fatalf("StftViaRuntime FFT overflow -> %v", err)
	}
	if _, err := (&ComplexMatrix{Frames: MaxSamples, Bins: 2}).Powers(); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("ComplexMatrix.Powers >MaxSamples -> %v", err)
	}
	if _, err := BuildStftGraph(128, 0, 16, WindowHann); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("BuildStftGraph nFFT=0 -> %v", err)
	}
	if _, err := BuildStftGraph(128, MaxFFTLen+1, 16, WindowHann); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("BuildStftGraph nFFT>Max -> %v", err)
	}
	if _, err := BuildStftGraph(128, 16, 0, WindowHann); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("BuildStftGraph hop=0 -> %v", err)
	}
	if _, err := StftViaRuntime(nil, 16, 8, WindowHann); !errors.Is(err, ErrEmptySignal) {
		t.Fatalf("StftViaRuntime empty -> %v", err)
	}
	if _, err := StftMatrix(nil, 16, 8, WindowHann); !errors.Is(err, ErrEmptySignal) {
		t.Fatalf("StftMatrix empty -> %v", err)
	}
	if prod, ok := checkedMul(0, 100); !ok || prod != 0 {
		t.Fatalf("checkedMul(0, 100) = (%d, %v)", prod, ok)
	}
}

func TestHostileFTZCanonicalZeroAndCWE674Iterative(t *testing.T) {
	negZero := float32(math.Copysign(0, -1))
	tiny := make([]float32, 64)
	for i := range tiny {
		if i%2 == 0 {
			tiny[i] = negZero
		} else {
			tiny[i] = 1e-35
		}
	}
	spec, err := Stft(tiny, 32, 16, WindowHann)
	if err != nil {
		t.Fatal(err)
	}
	for i, v := range spec {
		if !isFinite32(v) {
			t.Fatalf("non-finite spec[%d]", i)
		}
		if v == 0 && math.Float32bits(v) != 0 {
			t.Fatalf("spec[%d] is -0.0", i)
		}
	}

	// Large iterative STFT/ISTFT (CWE-674)
	large := make([]float32, 16384)
	for i := range large {
		large[i] = float32(math.Sin(float64(i) * 0.01))
	}
	lSpec, err := Stft(large, 256, 128, WindowHann)
	if err != nil {
		t.Fatal(err)
	}
	lRec, err := Istft(lSpec, 256, 128, WindowHann, uint32(len(large)))
	if err != nil || len(lRec) != len(large) {
		t.Fatalf("iterative Istft failed: err=%v len=%d", err, len(lRec))
	}
}

func TestConcurrentGoroutinesRaceFree(t *testing.T) {
	sig := make([]float32, 512)
	for i := range sig {
		sig[i] = float32(math.Sin(float64(i) * 0.08))
	}
	const workers = 8
	t.Run("workers", func(t *testing.T) {
		for w := 0; w < workers; w++ {
			id := w
			t.Run(fmt.Sprintf("worker_%d", id), func(t *testing.T) {
				t.Parallel()
				wt := WindowType(id % 4)
				for iter := 0; iter < 15; iter++ {
					spec, err := Stft(sig, 64, 32, wt)
					if err != nil {
						t.Fatalf("worker %d Stft err: %v", id, err)
					}
					if _, err := Istft(spec, 64, 32, wt, uint32(len(sig))); err != nil {
						t.Fatalf("worker %d Istft err: %v", id, err)
					}
					if _, err := Mfcc(sig, 64, 32, 16, 8, 16000, wt); err != nil {
						t.Fatalf("worker %d Mfcc err: %v", id, err)
					}
					if _, err := StftViaRuntime(sig, 64, 32, wt); err != nil {
						t.Fatalf("worker %d StftViaRuntime err: %v", id, err)
					}
				}
			})
		}
	})
}
