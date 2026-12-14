package dspstft

import (
	"errors"
	"math"
	"testing"
)

func approxEq(a, b, tol float32) bool {
	aa := float32(math.Abs(float64(a)))
	bb := float32(math.Abs(float64(b)))
	scale := aa
	if bb > scale {
		scale = bb
	}
	if scale < 1.0 {
		scale = 1.0
	}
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

func TestWindowTypeAndErrorMetadata(t *testing.T) {
	cases := []struct {
		w    WindowType
		want string
		ok   bool
	}{
		{WindowRectangular, "Rectangular", true},
		{WindowHamming, "Hamming", true},
		{WindowHann, "Hann", true},
		{WindowBlackman, "Blackman", true},
		{WindowType(42), "WindowType(42)", false},
	}
	for _, tc := range cases {
		if got := tc.w.String(); got != tc.want {
			t.Fatalf("String() = %q, want %q", got, tc.want)
		}
		if got := tc.w.IsValid(); got != tc.ok {
			t.Fatalf("IsValid() = %v, want %v", got, tc.ok)
		}
	}

	var nilErr *StftError
	if nilErr.Error() != "<nil>" {
		t.Fatalf("nil StftError.Error() = %q", nilErr.Error())
	}
	if !errors.Is(nilErr, ErrInvalidParam) {
		t.Fatal("nil StftError should unwrap to ErrInvalidParam")
	}

	e1 := &StftError{Kind: ErrKindEmptySignal}
	if e1.Error() != ErrEmptySignal.Error() {
		t.Fatalf("Error() = %q", e1.Error())
	}
	e2 := &StftError{Kind: ErrKindFFT, Message: "bad length"}
	if e2.Error() != ErrFFT.Error()+": bad length" {
		t.Fatalf("Error() = %q", e2.Error())
	}
	if !errors.Is(&StftError{Kind: ErrKindSignalTooShort}, ErrSignalTooShort) {
		t.Fatal("expected ErrSignalTooShort unwrap")
	}
	if !errors.Is(&StftError{Kind: ErrKindInvalidSpectrogram}, ErrInvalidSpectrogram) {
		t.Fatal("expected ErrInvalidSpectrogram unwrap")
	}
	if !errors.Is(&StftError{Kind: ErrKindInvalidParam}, ErrInvalidParam) {
		t.Fatal("expected ErrInvalidParam unwrap")
	}
}

func TestWindowGeneration(t *testing.T) {
	w1, err := Window(WindowHann, 1)
	if err != nil || len(w1) != 1 || w1[0] != 1.0 {
		t.Fatalf("Window(Hann, 1) = (%v, %v)", w1, err)
	}
	for _, wt := range []WindowType{WindowRectangular, WindowHamming, WindowHann, WindowBlackman} {
		w, err := Window(wt, 64)
		if err != nil {
			t.Fatal(err)
		}
		if len(w) != 64 {
			t.Fatalf("len=%d", len(w))
		}
		for i := 0; i < len(w)/2; i++ {
			if !approxEq(w[i], w[len(w)-1-i], 1e-6) {
				t.Fatalf("window %v asymmetry at %d", wt, i)
			}
		}
	}
}

func TestStftOutputLengthAndClosedForm(t *testing.T) {
	for _, tc := range []struct {
		n    int
		nFFT uint32
		hop  uint32
	}{
		{128, 64, 32},
		{256, 128, 64},
		{1024, 256, 128},
		{100, 100, 1},
		{1024, 256, 256},
	} {
		sig := make([]float32, tc.n)
		out, err := Stft(sig, tc.nFFT, tc.hop, WindowRectangular)
		if err != nil {
			t.Fatal(err)
		}
		expectedFrames := 1 + (tc.n-int(tc.nFFT))/int(tc.hop)
		bins := int(tc.nFFT)/2 + 1
		if len(out) != expectedFrames*bins*2 {
			t.Fatalf("len=%d, want %d", len(out), expectedFrames*bins*2)
		}
	}

	// Rectangular window matches direct rfftScalar per frame.
	sig := make([]float32, 512)
	for i := range sig {
		sig[i] = float32(math.Sin(float64(i) * 0.1))
	}
	spec, err := Stft(sig, 64, 32, WindowRectangular)
	if err != nil {
		t.Fatal(err)
	}
	bins := 33
	for m := 0; m < 15; m++ {
		frame := sig[m*32 : m*32+64]
		want, err := rfftScalar(frame)
		if err != nil {
			t.Fatal(err)
		}
		got := spec[m*bins*2 : (m+1)*bins*2]
		assertClose(t, got, want, 1e-5)
	}
}

func TestStftConstantAndSinusoidPeak(t *testing.T) {
	// Constant signal concentrates in Hann mainlobe (bins 0..3).
	constSig := make([]float32, 1024)
	for i := range constSig {
		constSig[i] = 1.0
	}
	spec, err := Stft(constSig, 256, 128, WindowHann)
	if err != nil {
		t.Fatal(err)
	}
	dcMag := math.Hypot(float64(spec[0]), float64(spec[1]))
	if dcMag <= 100.0 {
		t.Fatalf("dcMag = %g, want > 100", dcMag)
	}
	for k := 4; k < 129; k++ {
		mag := math.Hypot(float64(spec[2*k]), float64(spec[2*k+1]))
		if mag >= dcMag*0.1 {
			t.Fatalf("sidelobe bin %d mag=%g >= 0.1*DC", k, mag)
		}
	}

	// 440 Hz sinusoid @ 44100 Hz, nFFT = 1024 -> peak at bin 10 or 11.
	const sr = 44100.0
	const freq = 440.0
	sinSig := make([]float32, 4096)
	for i := range sinSig {
		sinSig[i] = float32(math.Sin(2.0 * math.Pi * freq * float64(i) / sr))
	}
	sinSpec, err := Stft(sinSig, 1024, 256, WindowHann)
	if err != nil {
		t.Fatal(err)
	}
	bins := 513
	frame := sinSpec[5*bins*2 : 6*bins*2]
	peakBin := 0
	peakMag := -1.0
	for k := 0; k < bins; k++ {
		mag := math.Hypot(float64(frame[2*k]), float64(frame[2*k+1]))
		if mag > peakMag {
			peakMag = mag
			peakBin = k
		}
	}
	if peakBin != 10 && peakBin != 11 {
		t.Fatalf("peakBin = %d, want 10 or 11", peakBin)
	}
}

func TestIstftRoundTripCOLAAndNonPow2(t *testing.T) {
	sig := make([]float32, 2048)
	for i := range sig {
		x := float64(i)
		sig[i] = float32(math.Sin(x*0.05) + 0.3*math.Cos(x*0.02))
	}
	spec, err := Stft(sig, 256, 128, WindowHann)
	if err != nil {
		t.Fatal(err)
	}
	rec, err := Istft(spec, 256, 128, WindowHann, uint32(len(sig)))
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, rec[128:len(sig)-128], sig[128:len(sig)-128], 1e-3)

	// Non-power-of-two nFFT = 100, hop = 50 exercises Bluestein rfft + irfft.
	npSig := make([]float32, 600)
	for i := range npSig {
		npSig[i] = float32(math.Cos(float64(i) * 0.09))
	}
	npSpec, err := Stft(npSig, 100, 50, WindowHann)
	if err != nil {
		t.Fatal(err)
	}
	npRec, err := Istft(npSpec, 100, 50, WindowHann, uint32(len(npSig)))
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, npRec[100:len(npSig)-100], npSig[100:len(npSig)-100], 1e-3)
}

func TestSpectrogramAndLogSpectrogram(t *testing.T) {
	sig := make([]float32, 1024)
	for i := range sig {
		sig[i] = float32(math.Sin(float64(i) * 0.1))
	}
	pow, err := Spectrogram(sig, 256, 128, WindowHann)
	if err != nil {
		t.Fatal(err)
	}
	if len(pow) != 7*129 {
		t.Fatalf("len=%d", len(pow))
	}
	for _, v := range pow {
		if v < 0 || !isFinite32(v) {
			t.Fatalf("bad power %v", v)
		}
	}

	zeros := make([]float32, 1024)
	zLog, err := LogSpectrogram(zeros, 256, 128, WindowHann)
	if err != nil {
		t.Fatal(err)
	}
	wantLogEps := float32(math.Log(1e-10))
	for _, v := range zLog {
		if !approxEq(v, wantLogEps, 1e-4) {
			t.Fatalf("log(0+eps) = %g, want %g", v, wantLogEps)
		}
	}
}

func TestMelFilterbankSpectrogramAndMfcc(t *testing.T) {
	fb, err := MelFilterbank(40, 1024, 22050)
	if err != nil {
		t.Fatal(err)
	}
	bins := 1024/2 + 1
	if len(fb) != 40*bins {
		t.Fatalf("fb len=%d", len(fb))
	}
	for m := 0; m < 40; m++ {
		var sum float32
		for k := 0; k < bins; k++ {
			w := fb[m*bins+k]
			if w < 0 {
				t.Fatalf("negative filter weight %g", w)
			}
			sum += w
		}
		if !approxEq(sum, 1.0, 1e-5) {
			t.Fatalf("mel row %d sum = %g", m, sum)
		}
	}

	sig := make([]float32, 4096)
	for i := range sig {
		sig[i] = float32(math.Sin(float64(i) * 0.07))
	}
	melSpec, err := MelSpectrogram(sig, 512, 256, 40, 16000, WindowHann)
	if err != nil {
		t.Fatal(err)
	}
	expectedFrames := 1 + (len(sig)-512)/256
	if len(melSpec) != expectedFrames*40 {
		t.Fatalf("melSpec len=%d", len(melSpec))
	}
	for _, v := range melSpec {
		if v < 0 || !isFinite32(v) {
			t.Fatalf("bad mel bin %v", v)
		}
	}

	coeffs, err := Mfcc(sig, 512, 256, 40, 13, 16000, WindowHann)
	if err != nil {
		t.Fatal(err)
	}
	if len(coeffs) != expectedFrames*13 {
		t.Fatalf("mfcc len=%d", len(coeffs))
	}
	for _, v := range coeffs {
		if !isFinite32(v) {
			t.Fatalf("non-finite mfcc %v", v)
		}
	}

	// Non-power-of-two n_mels exercises Bluestein DCT-II path inside Mfcc.
	coeffs12, err := Mfcc(sig, 512, 256, 12, 6, 16000, WindowHann)
	if err != nil {
		t.Fatal(err)
	}
	if len(coeffs12) != expectedFrames*6 {
		t.Fatalf("mfcc12 len=%d", len(coeffs12))
	}
}

func TestMatrixHelpersAndLoweredGraph(t *testing.T) {
	sig := make([]float32, 256)
	for i := range sig {
		sig[i] = float32(math.Sin(float64(i) * 0.1))
	}
	cm, err := StftMatrix(sig, 32, 16, WindowHann)
	if err != nil {
		t.Fatal(err)
	}
	if cm.Frames != 15 || cm.Bins != 17 {
		t.Fatalf("unexpected shape (%d, %d)", cm.Frames, cm.Bins)
	}
	if _, _, ok := cm.At(-1, 0); ok {
		t.Fatal("OOB At(-1, 0) returned ok")
	}
	re, im, ok := cm.At(0, 0)
	if !ok || !isFinite32(re) || !isFinite32(im) {
		t.Fatalf("At(0,0) = (%g, %g, %v)", re, im, ok)
	}
	powMat, err := cm.Powers()
	if err != nil {
		t.Fatal(err)
	}
	magMat, err := cm.Magnitudes()
	if err != nil {
		t.Fatal(err)
	}
	p00, ok := powMat.At(0, 0)
	if !ok {
		t.Fatal("powMat.At(0,0) failed")
	}
	m00, ok := magMat.At(0, 0)
	if !ok {
		t.Fatal("magMat.At(0,0) failed")
	}
	if !approxEq(m00*m00, p00, 1e-5) {
		t.Fatalf("mag^2=%g != pow=%g", m00*m00, p00)
	}
	if _, ok := powMat.At(999, 0); ok {
		t.Fatal("OOB RealMatrix.At returned ok")
	}
	row0, ok := powMat.Row(0)
	if !ok || len(row0) != cm.Bins {
		t.Fatalf("Row(0) failed")
	}
	if _, ok := powMat.Row(-1); ok {
		t.Fatal("OOB Row(-1) returned ok")
	}

	rm, err := NewRealMatrix(2, 3, []float32{1, 2, 3, 4, 5, 6})
	if err != nil {
		t.Fatal(err)
	}
	v12, ok := rm.At(1, 2)
	if !ok || v12 != 6 {
		t.Fatalf("rm.At(1,2) = (%g, %v)", v12, ok)
	}

	// Graph building and runtime execution cross-validation.
	g, err := BuildStftGraph(256, 32, 16, WindowHann)
	if err != nil {
		t.Fatal(err)
	}
	if g.NumFrames != 15 || g.Bins != 17 || len(g.Nodes) == 0 {
		t.Fatalf("unexpected graph metadata: %+v", g)
	}
	for _, wt := range []WindowType{WindowRectangular, WindowHamming, WindowHann, WindowBlackman} {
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
}

func TestWarrantBytesOperationsAndParity(t *testing.T) {
	sig := make([]float32, 256)
	for i := range sig {
		sig[i] = float32(math.Sin(float64(i) * 0.15))
	}
	sigB := encodeFloat32LE(sig)

	specB, err := StftBytes(sigB, 64, 32, uint32(WindowHann))
	if err != nil {
		t.Fatal(err)
	}
	specGot, err := decodeFloat32LE(specB, ErrKindInvalidSpectrogram, "spec")
	if err != nil {
		t.Fatal(err)
	}
	specWant, err := Stft(sig, 64, 32, WindowHann)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, specGot, specWant, 0)

	recB, err := IstftBytes(specB, 64, 32, uint32(WindowHann), uint32(len(sig)))
	if err != nil {
		t.Fatal(err)
	}
	recGot, err := decodeFloat32LE(recB, ErrKindInvalidParam, "rec")
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, recGot[64:len(sig)-64], sig[64:len(sig)-64], 1e-3)

	powB, err := SpectrogramBytes(sigB, 64, 32, uint32(WindowHann))
	if err != nil {
		t.Fatal(err)
	}
	powGot, err := decodeFloat32LE(powB, ErrKindInvalidParam, "pow")
	if err != nil {
		t.Fatal(err)
	}
	powWant, err := Spectrogram(sig, 64, 32, WindowHann)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, powGot, powWant, 0)

	logB, err := LogSpectrogramBytes(sigB, 64, 32, uint32(WindowHann))
	if err != nil {
		t.Fatal(err)
	}
	logGot, err := decodeFloat32LE(logB, ErrKindInvalidParam, "log")
	if err != nil {
		t.Fatal(err)
	}
	logWant, err := LogSpectrogram(sig, 64, 32, WindowHann)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, logGot, logWant, 0)
}
