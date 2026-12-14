package dspwavelets

import (
	"encoding/binary"
	"errors"
	"math"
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
	// Empty Byte buffer rejections -> ErrEmptySignal for signal/coeffs/image, ErrInvalidParam for scales.
	for _, fn := range []func() error{
		func() error { _, err := DWT1DBytes(nil, 0, 1, 0); return err },
		func() error { _, err := DWT1DBytes([]byte{}, 0, 1, 0); return err },
		func() error { _, err := IDWT1DBytes(nil, 0, 1, 0, 4); return err },
		func() error { _, err := DWT2DBytes(nil, 2, 2, 0, 1, 4); return err },
		func() error { _, err := IDWT2DBytes(nil, 2, 2, 0, 1, 4); return err },
		func() error { _, err := CWTBytes(nil, f32ToBytes([]float32{1}), 7); return err },
	} {
		if err := fn(); !errors.Is(err, ErrEmptySignal) {
			t.Fatalf("expected ErrEmptySignal, got %v", err)
		}
	}

	// Empty scales -> ErrInvalidParam.
	if _, err := CWTBytes(f32ToBytes([]float32{1, 2, 3, 4}), nil, 7); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("expected ErrInvalidParam for nil scales, got %v", err)
	}
	if _, err := CWTBytes(f32ToBytes([]float32{1, 2, 3, 4}), []byte{}, 7); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("expected ErrInvalidParam for empty scales, got %v", err)
	}

	// Oversized byte caps (> 67108864 for signals/coeffs/images, > 4096 for scales).
	overBytes := make([]byte, MaxSignalBytes+1)
	overScales := make([]byte, MaxScalesBytes+1)
	for _, fn := range []func() error{
		func() error { _, err := DWT1DBytes(overBytes, 0, 1, 0); return err },
		func() error { _, err := IDWT1DBytes(overBytes, 0, 1, 0, 4); return err },
		func() error { _, err := DWT2DBytes(overBytes, 2, 2, 0, 1, 4); return err },
		func() error { _, err := IDWT2DBytes(overBytes, 2, 2, 0, 1, 4); return err },
		func() error { _, err := CWTBytes(overBytes, f32ToBytes([]float32{1}), 7); return err },
		func() error { _, err := CWTBytes(f32ToBytes([]float32{1, 2}), overScales, 7); return err },
	} {
		if err := fn(); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("expected ErrInvalidParam for oversized bytes, got %v", err)
		}
	}
	overBytes = nil
	overScales = nil

	// Warrant parameter bounds (levels, output_length, n_rows, n_cols, wavelet Nat, boundary Nat).
	validSig := f32ToBytes([]float32{1, 2, 3, 4, 5, 6, 7, 8})
	validImg := f32ToBytes([]float32{1, 2, 3, 4})
	validScales := f32ToBytes([]float32{1, 2})
	for _, fn := range []func() error{
		// levels == 0 or > 31
		func() error { _, err := DWT1DBytes(validSig, 0, 0, 0); return err },
		func() error { _, err := DWT1DBytes(validSig, 0, 32, 0); return err },
		func() error { _, err := IDWT1DBytes(validSig, 0, 0, 0, 8); return err },
		func() error { _, err := IDWT1DBytes(validSig, 0, 32, 0, 8); return err },
		func() error { _, err := DWT2DBytes(validImg, 2, 2, 0, 0, 4); return err },
		func() error { _, err := DWT2DBytes(validImg, 2, 2, 0, 32, 4); return err },
		func() error { _, err := IDWT2DBytes(validImg, 2, 2, 0, 0, 4); return err },
		func() error { _, err := IDWT2DBytes(validImg, 2, 2, 0, 32, 4); return err },
		// output_length == 0 or > MaxSamples
		func() error { _, err := IDWT1DBytes(validSig, 0, 1, 0, 0); return err },
		func() error { _, err := IDWT1DBytes(validSig, 0, 1, 0, uint32(MaxSamples)+1); return err },
		// n_rows / n_cols == 0 or > MaxSamples
		func() error { _, err := DWT2DBytes(validImg, 0, 2, 0, 1, 4); return err },
		func() error { _, err := DWT2DBytes(validImg, 2, 0, 0, 1, 4); return err },
		func() error { _, err := DWT2DBytes(validImg, uint32(MaxSamples)+1, 2, 0, 1, 4); return err },
		func() error { _, err := DWT2DBytes(validImg, 2, uint32(MaxSamples)+1, 0, 1, 4); return err },
		func() error { _, err := IDWT2DBytes(validImg, 0, 2, 0, 1, 4); return err },
		func() error { _, err := IDWT2DBytes(validImg, 2, 0, 0, 1, 4); return err },
		func() error { _, err := IDWT2DBytes(validImg, uint32(MaxSamples)+1, 2, 0, 1, 4); return err },
		func() error { _, err := IDWT2DBytes(validImg, 2, uint32(MaxSamples)+1, 0, 1, 4); return err },
		// invalid wavelet / boundary Nat
		func() error { _, err := DWT1DBytes(validSig, 99, 1, 0); return err },
		func() error { _, err := IDWT1DBytes(validSig, 99, 1, 0, 8); return err },
		func() error { _, err := DWT2DBytes(validImg, 2, 2, 99, 1, 4); return err },
		func() error { _, err := IDWT2DBytes(validImg, 2, 2, 99, 1, 4); return err },
		func() error { _, err := CWTBytes(validSig, validScales, 99); return err },
		func() error { _, err := DWT1DBytes(validSig, 0, 1, 5); return err },
		func() error { _, err := IDWT1DBytes(validSig, 0, 1, 5, 8); return err },
		func() error { _, err := DWT2DBytes(validImg, 2, 2, 0, 1, 5); return err },
		func() error { _, err := IDWT2DBytes(validImg, 2, 2, 0, 1, 5); return err },
		// mismatched family (CWT wavelet in DWT, DWT wavelet in CWT)
		func() error { _, err := DWT1DBytes(validSig, 7, 1, 4); return err },
		func() error { _, err := CWTBytes(validSig, validScales, 0); return err },
		// unaligned signal/image/scales bytes
		func() error { _, err := DWT1DBytes([]byte{1, 2, 3}, 0, 1, 0); return err },
		func() error { _, err := DWT2DBytes([]byte{1, 2}, 1, 1, 0, 1, 4); return err },
		func() error { _, err := CWTBytes([]byte{1, 2, 3}, validScales, 7); return err },
		func() error { _, err := CWTBytes(validSig, []byte{1, 2, 3}, 7); return err },
	} {
		if err := fn(); !errors.Is(err, ErrInvalidParam) {
			t.Fatalf("expected ErrInvalidParam, got %v", err)
		}
	}

	// Unaligned coeffs bytes -> ErrInvalidCoefficients.
	for _, fn := range []func() error{
		func() error { _, err := IDWT1DBytes([]byte{1, 2, 3}, 0, 1, 0, 2); return err },
		func() error { _, err := IDWT2DBytes([]byte{1, 2, 3}, 2, 2, 0, 1, 4); return err },
	} {
		if err := fn(); !errors.Is(err, ErrInvalidCoefficients) {
			t.Fatalf("expected ErrInvalidCoefficients for unaligned coeffs, got %v", err)
		}
	}

	// Non-finite IEEE-754 bytes rejected.
	nanBytes := f32ToBytes([]float32{1, float32(math.NaN()), 2, 3})
	if _, err := DWT1DBytes(nanBytes, 0, 1, 4); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("DWT1DBytes NaN = %v", err)
	}
	if _, err := IDWT1DBytes(nanBytes, 0, 1, 4, 4); !errors.Is(err, ErrInvalidCoefficients) {
		t.Fatalf("IDWT1DBytes NaN = %v", err)
	}
	if _, err := DWT2DBytes(nanBytes, 2, 2, 0, 1, 4); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("DWT2DBytes NaN = %v", err)
	}
	if _, err := IDWT2DBytes(nanBytes, 2, 2, 0, 1, 4); !errors.Is(err, ErrInvalidCoefficients) {
		t.Fatalf("IDWT2DBytes NaN = %v", err)
	}
	if _, err := CWTBytes(nanBytes, validScales, 7); !errors.Is(err, ErrInvalidParam) {
		t.Fatalf("CWTBytes NaN = %v", err)
	}
}

func TestWarrantRoundTripsAndBounds(t *testing.T) {
	sig := make([]float32, 32)
	for i := range sig {
		sig[i] = float32(math.Sin(float64(i)*0.3)) + 0.5
	}
	sigBytes := f32ToBytes(sig)

	// Test all 7 orthogonal wavelets (Nat 0..6) through DWT1DBytes / IDWT1DBytes.
	for w := uint32(0); w <= 6; w++ {
		cBytes, err := DWT1DBytes(sigBytes, w, 2, uint32(BoundaryPeriodic))
		if err != nil {
			t.Fatalf("DWT1DBytes wavelet=%d failed: %v", w, err)
		}
		if len(cBytes) > len(sigBytes)+4096 {
			t.Fatalf("dwt_1d output bound violated: %d > %d", len(cBytes), len(sigBytes)+4096)
		}
		rBytes, err := IDWT1DBytes(cBytes, w, 2, uint32(BoundaryPeriodic), uint32(len(sig)))
		if err != nil {
			t.Fatalf("IDWT1DBytes wavelet=%d failed: %v", w, err)
		}
		if len(rBytes) > 4*len(sig)+4096 {
			t.Fatalf("idwt_1d output bound violated: %d > %d", len(rBytes), 4*len(sig)+4096)
		}
		assertClose32(t, bytesToF32(rBytes), sig, 1e-3, "1D warrant round-trip")
	}

	// 2-D DWT2DBytes / IDWT2DBytes round-trip on odd dimensions.
	const rows, cols = 17, 19
	img := make([]float32, rows*cols)
	for i := range img {
		img[i] = float32((i%11)-5) * 0.2
	}
	imgBytes := f32ToBytes(img)
	c2Bytes, err := DWT2DBytes(imgBytes, rows, cols, 0, 1, uint32(BoundaryPeriodic))
	if err != nil {
		t.Fatalf("DWT2DBytes failed: %v", err)
	}
	if len(c2Bytes) > len(imgBytes)+4096 {
		t.Fatalf("dwt_2d output bound violated: %d > %d", len(c2Bytes), len(imgBytes)+4096)
	}
	r2Bytes, err := IDWT2DBytes(c2Bytes, rows, cols, 0, 1, uint32(BoundaryPeriodic))
	if err != nil {
		t.Fatalf("IDWT2DBytes failed: %v", err)
	}
	if len(r2Bytes) > 4*rows*cols+4096 {
		t.Fatalf("idwt_2d output bound violated: %d > %d", len(r2Bytes), 4*rows*cols+4096)
	}
	assertClose32(t, bytesToF32(r2Bytes), img, 1e-4, "2D warrant round-trip")

	// CWTBytes for Morlet (7) and MexicanHat (8).
	scalesBytes := f32ToBytes([]float32{2.0, 4.0})
	for _, w := range []uint32{7, 8} {
		outBytes, err := CWTBytes(sigBytes, scalesBytes, w)
		if err != nil {
			t.Fatalf("CWTBytes wavelet=%d failed: %v", w, err)
		}
		if len(outBytes) > len(sigBytes)*len(scalesBytes)+4096 {
			t.Fatalf("cwt output bound violated: %d", len(outBytes))
		}
		assertHygienicSlice32(t, bytesToF32(outBytes), "CWTBytes output")
	}

	// Overflow check for encodeFloat32LE defensive path.
	if _, err := encodeFloat32LE(make([]float32, 1)); err != nil {
		t.Fatalf("encodeFloat32LE(1) failed: %v", err)
	}
}
