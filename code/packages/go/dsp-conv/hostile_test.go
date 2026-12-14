package dspconv

import (
	"errors"
	"fmt"
	"math"
	"testing"
)

func TestHostileCWE20NonFiniteAndDomainErrors(t *testing.T) {
	nan := float32(math.NaN())
	posInf := float32(math.Inf(1))
	negInf := float32(math.Inf(-1))

	for _, bad := range []float32{nan, posInf, negInf} {
		if _, err := Conv1D([]float32{1, bad, 2}, []float32{1}, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("Conv1D bad signal %v -> %v", bad, err)
		}
		if _, err := Conv1D([]float32{1, 2}, []float32{bad}, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("Conv1D bad kernel %v -> %v", bad, err)
		}
		if _, err := Conv2D([]float32{1, bad, 2, 3}, []float32{1}, 2, 2, 1, 1, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("Conv2D bad image %v -> %v", bad, err)
		}
		if _, err := Conv2D([]float32{1, 2, 3, 4}, []float32{bad}, 2, 2, 1, 1, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("Conv2D bad kernel %v -> %v", bad, err)
		}
		if _, err := SepConv2D([]float32{1, bad, 2, 3}, []float32{1}, []float32{1}, 2, 2, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("SepConv2D bad image %v -> %v", bad, err)
		}
		if _, err := SepConv2D([]float32{1, 2, 3, 4}, []float32{bad}, []float32{1}, 2, 2, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("SepConv2D bad hkernel %v -> %v", bad, err)
		}
		if _, err := SepConv2D([]float32{1, 2, 3, 4}, []float32{1}, []float32{bad}, 2, 2, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("SepConv2D bad vkernel %v -> %v", bad, err)
		}
		if _, err := GaussianBlurKernel(bad, 3); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("GaussianBlurKernel bad sigma %v -> %v", bad, err)
		}
		if _, err := SharpenKernel(bad); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("SharpenKernel bad amount %v -> %v", bad, err)
		}
	}

	// Invalid BoundaryMode values rejected without panic
	if _, err := Conv1D([]float32{1}, []float32{1}, BoundaryMode(9)); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("invalid mode Conv1D -> %v", err)
	}
	if _, err := Conv2D([]float32{1}, []float32{1}, 1, 1, 1, 1, BoundaryMode(9)); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("invalid mode Conv2D -> %v", err)
	}
	if _, err := SepConv2D([]float32{1}, []float32{1}, []float32{1}, 1, 1, BoundaryMode(9)); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("invalid mode SepConv2D -> %v", err)
	}
}

func TestHostileCWE20SubnormalAndOverflowKernels(t *testing.T) {
	negZero := float32(math.Copysign(0, -1))
	for _, tiny := range []float32{0, negZero, -1, 1e-45, 1e-40, math.SmallestNonzeroFloat32, 1e-25} {
		if _, err := GaussianBlurKernel(tiny, 5); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("tiny/non-pos sigma %e accepted: %v", tiny, err)
		}
	}
	if _, err := GaussianBlurKernel(math.MaxFloat32, 5); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("MaxFloat32 sigma accepted: %v", err)
	}
	for _, badSize := range []uint32{0, 2, 4, 100} {
		if _, err := GaussianBlurKernel(1.0, badSize); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("bad Gaussian size %d accepted: %v", badSize, err)
		}
	}
	if _, err := BoxBlurKernel(0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("BoxBlurKernel(0) accepted: %v", err)
	}

	for _, bigAmt := range []float32{1e38, -1e38, math.MaxFloat32, -math.MaxFloat32} {
		if _, err := SharpenKernel(bigAmt); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("overflowing sharpen amount %e accepted: %v", bigAmt, err)
		}
	}
}

func TestHostileCWE20FiniteOutputOverflowRejected(t *testing.T) {
	if _, err := Conv1D([]float32{math.MaxFloat32, math.MaxFloat32}, []float32{2, 2}, BoundaryReplicate); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected Conv1D overflow rejection, got %v", err)
	}
	if _, err := Conv1D([]float32{math.MaxFloat32, -math.MaxFloat32}, []float32{2, 2}, BoundaryWrap); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected Conv1D NaN-cancellation rejection, got %v", err)
	}
	if _, err := Conv2D([]float32{math.MaxFloat32, math.MaxFloat32, math.MaxFloat32, math.MaxFloat32}, []float32{2}, 2, 2, 1, 1, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected Conv2D overflow rejection, got %v", err)
	}
	if _, err := SepConv2D([]float32{math.MaxFloat32, math.MaxFloat32, math.MaxFloat32, math.MaxFloat32}, []float32{2}, []float32{2}, 2, 2, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected SepConv2D overflow rejection, got %v", err)
	}
	if _, err := SepConv2D([]float32{math.MaxFloat32, math.MaxFloat32, math.MaxFloat32, math.MaxFloat32}, []float32{1}, []float32{2, 2}, 2, 2, BoundaryReplicate); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected SepConv2D vertical overflow rejection, got %v", err)
	}
}

func TestHostileCWE190DimensionOverflowAndMismatches(t *testing.T) {
	if _, err := Conv2D([]float32{1}, []float32{1}, math.MaxUint32, math.MaxUint32, 1, 1, BoundaryZero); err == nil {
		t.Fatal("expected overflow rejection")
	}
	if _, err := Conv2D([]float32{1}, []float32{1}, 1, 1, math.MaxUint32, math.MaxUint32, BoundaryZero); err == nil {
		t.Fatal("expected kernel overflow rejection")
	}
	if _, err := SepConv2D([]float32{1}, []float32{1}, []float32{1}, math.MaxUint32, math.MaxUint32, BoundaryZero); err == nil {
		t.Fatal("expected SepConv2D overflow rejection")
	}

	if _, err := Conv2D(nil, []float32{1}, 0, 4, 1, 1, BoundaryZero); !errors.Is(err, ErrImageSizeMismatch) {
		t.Fatalf("expected ErrImageSizeMismatch, got %v", err)
	}
	if _, err := Conv2D(nil, []float32{1}, 5000, 5000, 1, 1, BoundaryZero); !errors.Is(err, ErrImageSizeMismatch) {
		t.Fatalf("expected ErrImageSizeMismatch, got %v", err)
	}
	if _, err := SepConv2D(nil, []float32{1}, []float32{1}, 5000, 5000, BoundaryZero); !errors.Is(err, ErrImageSizeMismatch) {
		t.Fatalf("expected ErrImageSizeMismatch, got %v", err)
	}
	if _, err := Conv2D([]float32{1, 1, 1, 1, 1, 1, 1, 1, 1}, nil, 3, 3, 3, 3, BoundaryZero); !errors.Is(err, ErrEmptyKernel) {
		t.Fatalf("expected ErrEmptyKernel, got %v", err)
	}
	if _, err := SepConv2D([]float32{1, 1, 1, 1}, nil, []float32{1}, 2, 2, BoundaryZero); !errors.Is(err, ErrEmptyKernel) {
		t.Fatalf("expected ErrEmptyKernel, got %v", err)
	}
	if _, err := Conv2D([]float32{1, 1, 1, 1, 1}, []float32{1}, 2, 3, 1, 1, BoundaryZero); !errors.Is(err, ErrImageSizeMismatch) {
		t.Fatalf("expected ErrImageSizeMismatch, got %v", err)
	}
	if _, err := Conv2D([]float32{1, 1, 1, 1}, []float32{1, 1, 1}, 2, 2, 2, 2, BoundaryZero); !errors.Is(err, ErrImageSizeMismatch) {
		t.Fatalf("expected ErrImageSizeMismatch, got %v", err)
	}
	if _, err := SepConv2D([]float32{1, 1, 1, 1, 1}, []float32{1}, []float32{1}, 2, 3, BoundaryZero); !errors.Is(err, ErrImageSizeMismatch) {
		t.Fatalf("expected ErrImageSizeMismatch, got %v", err)
	}
	if _, err := Conv2D([]float32{1, 1, 1, 1}, make([]float32, 9), 2, 2, 3, 3, BoundaryZero); !errors.Is(err, ErrKernelTooLarge) {
		t.Fatalf("expected ErrKernelTooLarge, got %v", err)
	}
	if _, err := SepConv2D([]float32{1, 1, 1, 1}, []float32{1, 1, 1}, []float32{1}, 2, 2, BoundaryZero); !errors.Is(err, ErrKernelTooLarge) {
		t.Fatalf("expected ErrKernelTooLarge for hKernel, got %v", err)
	}
	if _, err := SepConv2D([]float32{1, 1, 1, 1}, []float32{1}, []float32{1, 1, 1}, 2, 2, BoundaryZero); !errors.Is(err, ErrKernelTooLarge) {
		t.Fatalf("expected ErrKernelTooLarge for vKernel, got %v", err)
	}
	if _, ok := checkedMul(-1, 2); ok {
		t.Fatal("negative checkedMul should fail")
	}
	if prod, ok := checkedMul(0, 100); !ok || prod != 0 {
		t.Fatalf("0*100 checkedMul got (%d, %v)", prod, ok)
	}
	if _, ok := checkedMul(math.MaxInt, 2); ok {
		t.Fatal("overflow checkedMul should fail")
	}
}

func TestHostileCWE400CapsBeforeAllocation(t *testing.T) {
	if _, err := GaussianBlurKernel(1.0, MaxKernelLen+1); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput, got %v", err)
	}
	if _, err := BoxBlurKernel(MaxKernelLen + 1); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput, got %v", err)
	}
	if _, err := Conv2D([]float32{1, 1, 1, 1}, []float32{1}, 10000, 10000, 1, 1, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput, got %v", err)
	}
	if _, err := SepConv2D([]float32{1, 1, 1, 1}, []float32{1}, []float32{1}, 10000, 10000, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput, got %v", err)
	}

	bigKer := make([]float32, MaxKernelLen+1)
	if _, err := Conv1D([]float32{1}, bigKer, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput, got %v", err)
	}
	if _, err := Conv2D([]float32{1}, bigKer, 1, 1, 1, 1, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput, got %v", err)
	}
	if _, err := SepConv2D([]float32{1}, bigKer, []float32{1}, 1, 1, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput, got %v", err)
	}

	bigSig := make([]float32, MaxSamples+1)
	if _, err := Conv1D(bigSig, []float32{1}, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput, got %v", err)
	}
	if _, err := Conv2D(bigSig, []float32{1}, 1, 1, 1, 1, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput, got %v", err)
	}
	if _, err := SepConv2D(bigSig, []float32{1}, []float32{1}, 1, 1, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput, got %v", err)
	}
}

func TestHostileWarrantBytesContract(t *testing.T) {
	// Empty & misaligned byte slices
	if _, err := Conv1DBytes(nil, []byte{0, 0, 0, 0}, 0); !errors.Is(err, ErrEmptySignal) {
		t.Fatalf("Conv1DBytes empty sig -> %v", err)
	}
	if _, err := Conv1DBytes([]byte{0, 0, 0, 0}, nil, 0); !errors.Is(err, ErrEmptyKernel) {
		t.Fatalf("Conv1DBytes empty ker -> %v", err)
	}
	if _, err := Conv1DBytes([]byte{1, 2, 3}, []byte{0, 0, 0, 0}, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("Conv1DBytes misaligned sig -> %v", err)
	}
	if _, err := Conv1DBytes([]byte{0, 0, 0, 0}, []byte{1, 2, 3}, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("Conv1DBytes misaligned ker -> %v", err)
	}
	if _, err := Conv1DBytes([]byte{0, 0, 0, 0}, []byte{0, 0, 0, 0}, 99); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("Conv1DBytes bad mode -> %v", err)
	}
	if _, err := Conv2DBytes(nil, []byte{0, 0, 0, 0}, 1, 1, 1, 1, 0); !errors.Is(err, ErrImageSizeMismatch) {
		t.Fatalf("Conv2DBytes empty img -> %v", err)
	}
	if _, err := Conv2DBytes([]byte{0, 0, 0, 0}, nil, 1, 1, 1, 1, 0); !errors.Is(err, ErrEmptyKernel) {
		t.Fatalf("Conv2DBytes empty ker -> %v", err)
	}
	if _, err := Conv2DBytes([]byte{0, 0, 0, 0}, []byte{0, 0, 0, 0}, 1, 1, 1, 1, 99); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("Conv2DBytes bad mode -> %v", err)
	}
	if _, err := Conv2DBytes([]byte{1, 2}, []byte{0, 0, 0, 0}, 1, 1, 1, 1, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("Conv2DBytes misaligned img -> %v", err)
	}
	if _, err := Conv2DBytes([]byte{0, 0, 0, 0}, []byte{1, 2}, 1, 1, 1, 1, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("Conv2DBytes misaligned ker -> %v", err)
	}
	if _, err := SepConv2DBytes(nil, []byte{0, 0, 0, 0}, []byte{0, 0, 0, 0}, 1, 1, 0); !errors.Is(err, ErrImageSizeMismatch) {
		t.Fatalf("SepConv2DBytes empty img -> %v", err)
	}
	if _, err := SepConv2DBytes([]byte{0, 0, 0, 0}, nil, []byte{0, 0, 0, 0}, 1, 1, 0); !errors.Is(err, ErrEmptyKernel) {
		t.Fatalf("SepConv2DBytes empty hk -> %v", err)
	}
	if _, err := SepConv2DBytes([]byte{0, 0, 0, 0}, []byte{0, 0, 0, 0}, []byte{0, 0, 0, 0}, 1, 1, 99); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("SepConv2DBytes bad mode -> %v", err)
	}
	if _, err := SepConv2DBytes([]byte{1, 2}, []byte{0, 0, 0, 0}, []byte{0, 0, 0, 0}, 1, 1, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("SepConv2DBytes misaligned img -> %v", err)
	}
	if _, err := SepConv2DBytes([]byte{0, 0, 0, 0}, []byte{1, 2}, []byte{0, 0, 0, 0}, 1, 1, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("SepConv2DBytes misaligned hk -> %v", err)
	}
	if _, err := SepConv2DBytes([]byte{0, 0, 0, 0}, []byte{0, 0, 0, 0}, []byte{1, 2}, 1, 1, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("SepConv2DBytes misaligned vk -> %v", err)
	}

	// Oversized byte buffers (> MaxSignalBytes / > MaxKernelBytes) and inner errors
	bigSigB := make([]byte, MaxSignalBytes+4)
	bigKerB := make([]byte, MaxKernelBytes+4)
	nanB := encodeFloat32LE([]float32{float32(math.NaN())})
	if _, err := Conv1DBytes(bigSigB, []byte{0, 0, 0, 0}, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("Conv1DBytes >MaxSignalBytes -> %v", err)
	}
	if _, err := Conv1DBytes([]byte{0, 0, 0, 0}, bigKerB, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("Conv1DBytes >MaxKernelBytes -> %v", err)
	}
	if _, err := Conv1DBytes(nanB, []byte{0, 0, 0, 0}, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("Conv1DBytes NaN -> %v", err)
	}
	if _, err := Conv2DBytes(bigSigB, []byte{0, 0, 0, 0}, 1, 1, 1, 1, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("Conv2DBytes >MaxSignalBytes -> %v", err)
	}
	if _, err := Conv2DBytes([]byte{0, 0, 0, 0}, bigKerB, 1, 1, 1, 1, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("Conv2DBytes >MaxKernelBytes -> %v", err)
	}
	if _, err := Conv2DBytes(nanB, []byte{0, 0, 0, 0}, 1, 1, 1, 1, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("Conv2DBytes NaN -> %v", err)
	}
	if _, err := SepConv2DBytes(bigSigB, []byte{0, 0, 0, 0}, []byte{0, 0, 0, 0}, 1, 1, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("SepConv2DBytes >MaxSignalBytes -> %v", err)
	}
	if _, err := SepConv2DBytes([]byte{0, 0, 0, 0}, bigKerB, []byte{0, 0, 0, 0}, 1, 1, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("SepConv2DBytes >MaxKernelBytes hk -> %v", err)
	}
	if _, err := SepConv2DBytes([]byte{0, 0, 0, 0}, []byte{0, 0, 0, 0}, bigKerB, 1, 1, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("SepConv2DBytes >MaxKernelBytes vk -> %v", err)
	}
	if _, err := SepConv2DBytes(nanB, []byte{0, 0, 0, 0}, []byte{0, 0, 0, 0}, 1, 1, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("SepConv2DBytes NaN -> %v", err)
	}
	// Conv2D dimension > MaxSamples / MaxKernelLen individually
	if _, err := Conv2D([]float32{1}, []float32{1}, MaxSamples+1, 1, 1, 1, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("Conv2D height > MaxSamples -> %v", err)
	}
	if _, err := Conv2D([]float32{1}, []float32{1}, 1, 1, MaxKernelLen+1, 1, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("Conv2D kh > MaxKernelLen -> %v", err)
	}
	if _, err := SepConv2D([]float32{1}, []float32{1}, []float32{1}, MaxSamples+1, 1, BoundaryZero); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("SepConv2D height > MaxSamples -> %v", err)
	}
	// extendIndex invalid mode default branch
	if idx, ok := extendIndex(-1, 4, BoundaryMode(99)); ok || idx != 0 {
		t.Fatalf("extendIndex invalid mode got (%d, %v)", idx, ok)
	}
}

func TestHostileFTZAndCanonicalZero(t *testing.T) {
	negZero := float32(math.Copysign(0, -1))
	out, err := Conv1D([]float32{negZero, 1e-35, -1e-35}, []float32{1.0}, BoundaryZero)
	if err != nil {
		t.Fatal(err)
	}
	for i, v := range out {
		if math.Float32bits(v) != 0 {
			t.Fatalf("sample %d bits = 0x%08x, want +0.0 (0x00000000)", i, math.Float32bits(v))
		}
	}

	out2, err := Conv2D([]float32{negZero, 1e-35, -1e-35, negZero}, []float32{1.0}, 2, 2, 1, 1, BoundaryZero)
	if err != nil {
		t.Fatal(err)
	}
	for i, v := range out2 {
		if math.Float32bits(v) != 0 {
			t.Fatalf("2d pixel %d bits = 0x%08x, want +0.0", i, math.Float32bits(v))
		}
	}

	sh, err := SharpenKernel(negZero)
	if err != nil {
		t.Fatal(err)
	}
	for i, v := range sh {
		if v == 0 && math.Float32bits(v) != 0 {
			t.Fatalf("sharpen[%d] is -0.0", i)
		}
	}
}

func TestHostileCWE674IterativeLargeKernelAndSignal(t *testing.T) {
	sig := make([]float32, 8192)
	for i := range sig {
		sig[i] = 0.25
	}
	ker := make([]float32, 257)
	for i := range ker {
		ker[i] = 1.0 / 257.0
	}
	out, err := Conv1D(sig, ker, BoundaryReplicate)
	if err != nil {
		t.Fatal(err)
	}
	if len(out) != 8192 {
		t.Fatalf("got len %d", len(out))
	}
	for i, v := range out {
		if !isFinite32(v) {
			t.Fatalf("non-finite at %d", i)
		}
	}
}

func TestConcurrentGoroutinesRaceFree(t *testing.T) {
	sig := make([]float32, 128)
	for i := range sig {
		sig[i] = float32(math.Sin(float64(i) * 0.1))
	}
	img := make([]float32, 64)
	for i := range img {
		img[i] = float32(i) * 0.25
	}
	gk, err := GaussianBlurKernel(1.0, 3)
	if err != nil {
		t.Fatal(err)
	}
	sx := SobelXKernel()

	const workers = 8
	t.Run("workers", func(t *testing.T) {
		for w := 0; w < workers; w++ {
			id := w
			t.Run(fmt.Sprintf("worker_%d", id), func(t *testing.T) {
				t.Parallel()
				mode := BoundaryMode(id % 4)
				for iter := 0; iter < 20; iter++ {
					if out1, err := Conv1D(sig, gk, mode); err != nil || len(out1) != len(sig) {
						t.Fatalf("worker %d Conv1D err=%v len=%d", id, err, len(out1))
					}
					if out2, err := Conv2D(img, sx, 8, 8, 3, 3, mode); err != nil || len(out2) != len(img) {
						t.Fatalf("worker %d Conv2D err=%v len=%d", id, err, len(out2))
					}
					if outSep, err := SepConv2D(img, gk, gk, 8, 8, mode); err != nil || len(outSep) != len(img) {
						t.Fatalf("worker %d SepConv2D err=%v len=%d", id, err, len(outSep))
					}
				}
			})
		}
	})
}
