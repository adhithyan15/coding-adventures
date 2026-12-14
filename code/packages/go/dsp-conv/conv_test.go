package dspconv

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

func outerProduct(vKernel, hKernel []float32) []float32 {
	kh := len(vKernel)
	kw := len(hKernel)
	k := make([]float32, kh*kw)
	for r := 0; r < kh; r++ {
		for c := 0; c < kw; c++ {
			k[r*kw+c] = vKernel[r] * hKernel[c]
		}
	}
	return k
}

// ── BoundaryMode & ConvError metadata ───────────────────────────────────────

func TestBoundaryModeStringAndValid(t *testing.T) {
	cases := []struct {
		mode BoundaryMode
		want string
		ok   bool
	}{
		{BoundaryZero, "Zero", true},
		{BoundaryReplicate, "Replicate", true},
		{BoundaryReflect, "Reflect", true},
		{BoundaryWrap, "Wrap", true},
		{BoundaryMode(99), "BoundaryMode(99)", false},
	}
	for _, tc := range cases {
		if got := tc.mode.String(); got != tc.want {
			t.Fatalf("String() = %q, want %q", got, tc.want)
		}
		if got := tc.mode.IsValid(); got != tc.ok {
			t.Fatalf("IsValid() = %v, want %v", got, tc.ok)
		}
	}
}

func TestConvErrorFormattingAndUnwrap(t *testing.T) {
	var nilErr *ConvError
	if nilErr.Error() != "<nil>" {
		t.Fatalf("nil ConvError.Error() = %q", nilErr.Error())
	}
	if !errors.Is(nilErr, ErrInvalidInput) {
		t.Fatal("nil ConvError should unwrap to ErrInvalidInput")
	}

	e1 := &ConvError{Kind: ErrKindEmptySignal}
	if e1.Error() != ErrEmptySignal.Error() {
		t.Fatalf("Error() = %q, want %q", e1.Error(), ErrEmptySignal.Error())
	}
	e2 := &ConvError{Kind: ErrKindKernelTooLarge, Message: "3 > 2"}
	if e2.Error() != ErrKernelTooLarge.Error()+": 3 > 2" {
		t.Fatalf("Error() = %q", e2.Error())
	}
	if !errors.Is(e2, ErrKernelTooLarge) {
		t.Fatal("expected ErrKernelTooLarge unwrap")
	}
	if !errors.Is(&ConvError{Kind: ErrKindEmptyKernel}, ErrEmptyKernel) {
		t.Fatal("expected ErrEmptyKernel unwrap")
	}
	if !errors.Is(&ConvError{Kind: ErrKindImageSizeMismatch}, ErrImageSizeMismatch) {
		t.Fatal("expected ErrImageSizeMismatch unwrap")
	}
	if !errors.Is(&ConvError{Kind: ErrKindInvalidInput}, ErrInvalidInput) {
		t.Fatal("expected ErrInvalidInput unwrap")
	}
}

// ── Conv1D unit tests ───────────────────────────────────────────────────────

func TestConv1DRejectsEmptySignalAndKernel(t *testing.T) {
	if _, err := Conv1D(nil, []float32{1, 2}, BoundaryZero); !errors.Is(err, ErrEmptySignal) {
		t.Fatalf("expected ErrEmptySignal, got %v", err)
	}
	if _, err := Conv1D([]float32{1, 2}, nil, BoundaryZero); !errors.Is(err, ErrEmptyKernel) {
		t.Fatalf("expected ErrEmptyKernel, got %v", err)
	}
}

func TestConv1DOutputLengthMatchesSignalLength(t *testing.T) {
	for n := 1; n <= 8; n++ {
		for k := 1; k <= 5; k++ {
			sig := make([]float32, n)
			ker := make([]float32, k)
			for i := range sig {
				sig[i] = 1
			}
			for i := range ker {
				ker[i] = 1
			}
			out, err := Conv1D(sig, ker, BoundaryZero)
			if err != nil {
				t.Fatalf("n=%d k=%d: %v", n, k, err)
			}
			if len(out) != n {
				t.Fatalf("n=%d k=%d: got len %d", n, k, len(out))
			}
		}
	}
}

func TestConv1DIdentityAndCentredDelta(t *testing.T) {
	sig := []float32{1, 2, 3, 4, 5}
	for _, mode := range []BoundaryMode{BoundaryZero, BoundaryReplicate, BoundaryReflect, BoundaryWrap} {
		out, err := Conv1D(sig, []float32{1}, mode)
		if err != nil {
			t.Fatal(err)
		}
		assertClose(t, out, sig, 1e-7)
	}

	out, err := Conv1D(sig, []float32{0, 1, 0}, BoundaryZero)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, out, sig, 1e-7)
}

func TestConv1DBoundaryModes(t *testing.T) {
	// Zero mode
	out, err := Conv1D([]float32{1, 1, 1}, []float32{1, 1, 1}, BoundaryZero)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, out, []float32{2, 3, 2}, 1e-7)

	// Replicate mode
	out, err = Conv1D([]float32{1, 2, 3}, []float32{1, 1, 1}, BoundaryReplicate)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, out, []float32{4, 6, 8}, 1e-7)

	// Replicate constant signal passes through
	constSig := []float32{3, 3, 3, 3, 3, 3, 3, 3}
	out, err = Conv1D(constSig, []float32{0.25, 0.5, 0.25}, BoundaryReplicate)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, out, constSig, 1e-6)

	// Reflect mode
	out, err = Conv1D([]float32{10, 20, 30}, []float32{1, 1, 1}, BoundaryReflect)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, out, []float32{50, 60, 70}, 1e-7)

	// Reflect on n=1 signal (edge case avoiding period=0 division by zero)
	out, err = Conv1D([]float32{7}, []float32{1, 2, 1}, BoundaryReflect)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, out, []float32{28}, 1e-7)

	// Wrap mode
	out, err = Conv1D([]float32{1, 2, 3}, []float32{1, 1, 1}, BoundaryWrap)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, out, []float32{6, 6, 6}, 1e-7)

	// Wrap preserves periodicity
	per := []float32{1, 2, 3, 1, 2, 3}
	out, err = Conv1D(per, []float32{0.25, 0.5, 0.25}, BoundaryWrap)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, out[:3], out[3:], 1e-6)
}

func TestConv1DSymmetryAndSumPreservation(t *testing.T) {
	sig := []float32{1, 2, 3, 4, 5}
	ker := []float32{1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0}
	out, err := Conv1D(sig, ker, BoundaryWrap)
	if err != nil {
		t.Fatal(err)
	}
	var sumIn, sumOut float32
	for _, v := range sig {
		sumIn += v
	}
	for _, v := range out {
		sumOut += v
	}
	if !approxEq(sumIn, sumOut, 1e-6) {
		t.Fatalf("sumIn=%g != sumOut=%g", sumIn, sumOut)
	}

	sym := []float32{1, 3, 5, 3, 1}
	symOut, err := Conv1D(sym, []float32{0.2, 0.6, 0.2}, BoundaryReflect)
	if err != nil {
		t.Fatal(err)
	}
	for i := 0; i < len(symOut)/2; i++ {
		if !approxEq(symOut[i], symOut[len(symOut)-1-i], 1e-6) {
			t.Fatalf("asymmetry at %d: %g vs %g", i, symOut[i], symOut[len(symOut)-1-i])
		}
	}
}

// ── Conv2D unit tests ───────────────────────────────────────────────────────

func TestConv2DClosedFormAndBoundaryModes(t *testing.T) {
	img := make([]float32, 16)
	for i := range img {
		img[i] = float32(i) * 0.5
	}
	delta3 := []float32{0, 0, 0, 0, 1, 0, 0, 0, 0}
	for _, mode := range []BoundaryMode{BoundaryZero, BoundaryReplicate, BoundaryReflect, BoundaryWrap} {
		out1, err := Conv2D(img, []float32{1}, 4, 4, 1, 1, mode)
		if err != nil {
			t.Fatal(err)
		}
		assertClose(t, out1, img, 1e-7)

		out3, err := Conv2D(img, delta3, 4, 4, 3, 3, mode)
		if err != nil {
			t.Fatal(err)
		}
		assertClose(t, out3, img, 1e-7)
	}

	// 3x3 image corner differences across modes
	img3 := []float32{1, 2, 3, 4, 5, 6, 7, 8, 9}
	ones9 := []float32{1, 1, 1, 1, 1, 1, 1, 1, 1}
	outZ, err := Conv2D(img3, ones9, 3, 3, 3, 3, BoundaryZero)
	if err != nil {
		t.Fatal(err)
	}
	if !approxEq(outZ[0], 12, 1e-5) {
		t.Fatalf("Zero corner = %g, want 12", outZ[0])
	}
	outRep, err := Conv2D(img3, ones9, 3, 3, 3, 3, BoundaryReplicate)
	if err != nil {
		t.Fatal(err)
	}
	if !approxEq(outRep[0], 21, 1e-5) {
		t.Fatalf("Replicate corner = %g, want 21", outRep[0])
	}
	outRef, err := Conv2D(img3, ones9, 3, 3, 3, 3, BoundaryReflect)
	if err != nil {
		t.Fatal(err)
	}
	outWrap, err := Conv2D(img3, ones9, 3, 3, 3, 3, BoundaryWrap)
	if err != nil {
		t.Fatal(err)
	}
	corners := []float32{outZ[0], outRep[0], outRef[0], outWrap[0]}
	for i := 0; i < len(corners); i++ {
		for j := i + 1; j < len(corners); j++ {
			if approxEq(corners[i], corners[j], 1e-4) {
				t.Fatalf("modes %d and %d collided at corner %g", i, j, corners[i])
			}
		}
	}
}

// ── SepConv2D unit tests ────────────────────────────────────────────────────

func TestSepConv2DMatchesOuterProductConv2D(t *testing.T) {
	v := []float32{0.25, 0.5, 0.25}
	h := []float32{0.25, 0.5, 0.25}
	ker2 := outerProduct(v, h)

	const height, width = 7, 5
	img := make([]float32, height*width)
	for i := range img {
		img[i] = float32(math.Sin(float64(i)*0.13)) + 0.4
	}
	for _, mode := range []BoundaryMode{BoundaryZero, BoundaryReplicate, BoundaryReflect, BoundaryWrap} {
		viaSep, err := SepConv2D(img, h, v, height, width, mode)
		if err != nil {
			t.Fatal(err)
		}
		via2D, err := Conv2D(img, ker2, height, width, 3, 3, mode)
		if err != nil {
			t.Fatal(err)
		}
		assertClose(t, viaSep, via2D, 1e-5)
	}
}

func TestSepConv2DIdentityAndConstant(t *testing.T) {
	img := make([]float32, 30)
	for i := range img {
		img[i] = float32(i) * 0.1
	}
	out, err := SepConv2D(img, []float32{1}, []float32{1}, 5, 6, BoundaryReplicate)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, out, img, 1e-7)

	box, err := BoxBlurKernel(3)
	if err != nil {
		t.Fatal(err)
	}
	cimg := make([]float32, 25)
	for i := range cimg {
		cimg[i] = 3.5
	}
	cout, err := SepConv2D(cimg, box, box, 5, 5, BoundaryReplicate)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, cout, cimg, 1e-5)
}

// ── Kernels unit tests ──────────────────────────────────────────────────────

func TestGaussianAndBoxKernels(t *testing.T) {
	for _, tc := range []struct {
		sigma float32
		size  uint32
	}{
		{0.5, 3}, {1.0, 5}, {2.0, 9}, {3.0, 15},
	} {
		k, err := GaussianBlurKernel(tc.sigma, tc.size)
		if err != nil {
			t.Fatal(err)
		}
		var sum float32
		for _, v := range k {
			sum += v
		}
		if !approxEq(sum, 1.0, 1e-6) {
			t.Fatalf("sigma=%g size=%d sum=%g", tc.sigma, tc.size, sum)
		}
	}

	symK, err := GaussianBlurKernel(1.5, 11)
	if err != nil {
		t.Fatal(err)
	}
	for i := 0; i < len(symK)/2; i++ {
		if !approxEq(symK[i], symK[len(symK)-1-i], 1e-6) {
			t.Fatalf("Gaussian asymmetry at %d", i)
		}
	}
	if symK[len(symK)/2] <= symK[0] {
		t.Fatal("Gaussian peak not at centre")
	}

	for _, sz := range []uint32{1, 3, 5, 9} {
		bk, err := BoxBlurKernel(sz)
		if err != nil {
			t.Fatal(err)
		}
		var sum float32
		for _, v := range bk {
			sum += v
		}
		if !approxEq(sum, 1.0, 1e-6) {
			t.Fatalf("box size=%d sum=%g", sz, sum)
		}
	}
}

func TestSobelLaplacianSharpenKernels(t *testing.T) {
	sx := SobelXKernel()
	sy := SobelYKernel()
	lap := LaplacianKernel()
	for name, k := range map[string][]float32{"sobel_x": sx, "sobel_y": sy, "laplacian": lap} {
		if len(k) != 9 {
			t.Fatalf("%s len=%d", name, len(k))
		}
		var sum float32
		for _, v := range k {
			sum += v
		}
		if !approxEq(sum, 0, 1e-7) {
			t.Fatalf("%s sum=%g", name, sum)
		}
	}

	// Sobel-X responds strongly to a vertical step edge.
	img := make([]float32, 25)
	for i := range img {
		if i%5 >= 3 {
			img[i] = 1
		}
	}
	edges, err := Conv2D(img, sx, 5, 5, 3, 3, BoundaryReplicate)
	if err != nil {
		t.Fatal(err)
	}
	edgeResp := math.Abs(float64(edges[2*5+2]))
	flatResp := math.Abs(float64(edges[2*5]))
	if edgeResp <= 2.0 || edgeResp <= 3.0*math.Max(flatResp, 0.1) {
		t.Fatalf("unexpected Sobel-X edge=%g flat=%g", edgeResp, flatResp)
	}

	// Sharpen with amount=0 is identity, sums to 1 for any valid amount.
	sh0, err := SharpenKernel(0)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, sh0, []float32{0, 0, 0, 0, 1, 0, 0, 0, 0}, 1e-7)

	for _, amt := range []float32{0, 0.5, 1, 2} {
		sh, err := SharpenKernel(amt)
		if err != nil {
			t.Fatal(err)
		}
		var sum float32
		for _, v := range sh {
			sum += v
		}
		if !approxEq(sum, 1.0, 1e-6) {
			t.Fatalf("sharpen(%g) sum=%g", amt, sum)
		}
	}
}

// ── Warrant Bytes entry points ──────────────────────────────────────────────

func TestWarrantBytesOperationsAndParity(t *testing.T) {
	sig := []float32{1, 2, 3, 4, 5}
	ker := []float32{0.25, 0.5, 0.25}
	sigB := encodeFloat32LE(sig)
	kerB := encodeFloat32LE(ker)

	outB, err := Conv1DBytes(sigB, kerB, uint32(BoundaryReflect))
	if err != nil {
		t.Fatal(err)
	}
	got, err := decodeFloat32LE(outB, "out")
	if err != nil {
		t.Fatal(err)
	}
	want, err := Conv1D(sig, ker, BoundaryReflect)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, got, want, 1e-7)

	img := []float32{1, 2, 3, 4, 5, 6, 7, 8, 9}
	imgB := encodeFloat32LE(img)
	lapB := encodeFloat32LE(LaplacianKernel())
	out2B, err := Conv2DBytes(imgB, lapB, 3, 3, 3, 3, uint32(BoundaryReplicate))
	if err != nil {
		t.Fatal(err)
	}
	got2, err := decodeFloat32LE(out2B, "out2")
	if err != nil {
		t.Fatal(err)
	}
	want2, err := Conv2D(img, LaplacianKernel(), 3, 3, 3, 3, BoundaryReplicate)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, got2, want2, 1e-7)

	outSepB, err := SepConv2DBytes(imgB, kerB, kerB, 3, 3, uint32(BoundaryZero))
	if err != nil {
		t.Fatal(err)
	}
	gotSep, err := decodeFloat32LE(outSepB, "outSep")
	if err != nil {
		t.Fatal(err)
	}
	wantSep, err := SepConv2D(img, ker, ker, 3, 3, BoundaryZero)
	if err != nil {
		t.Fatal(err)
	}
	assertClose(t, gotSep, wantSep, 1e-7)
}
