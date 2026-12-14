package dspconv

import (
	"encoding/binary"
	"math"
	"strconv"
)

const (
	// MaxSignalBytes is the warrant byte cap for 1-D signals and 2-D images
	// (67,108,864 bytes = MaxSamples * 4 bytes/float32).
	MaxSignalBytes = MaxSamples * 4

	// MaxKernelBytes is the warrant byte cap for kernels
	// (4,194,304 bytes = MaxKernelLen * 4 bytes/float32).
	MaxKernelBytes = MaxKernelLen * 4
)

// Conv1DBytes executes the dsp-conv.warrant `conv1d` operation over little-endian
// IEEE-754 float32 byte buffers, enforcing all warrant byte bounds upfront.
func Conv1DBytes(signal, kernel []byte, mode uint32) ([]byte, error) {
	if len(signal) == 0 {
		return nil, newConvError(ErrKindEmptySignal, "")
	}
	if len(signal) > MaxSignalBytes {
		return nil, newConvError(ErrKindInvalidInput, "signal byte length exceeds 67108864")
	}
	if len(kernel) == 0 {
		return nil, newConvError(ErrKindEmptyKernel, "")
	}
	if len(kernel) > MaxKernelBytes {
		return nil, newConvError(ErrKindInvalidInput, "kernel byte length exceeds 4194304")
	}
	bm, err := parseModeNat(mode)
	if err != nil {
		return nil, err
	}
	sigF, err := decodeFloat32LE(signal, "signal")
	if err != nil {
		return nil, err
	}
	kerF, err := decodeFloat32LE(kernel, "kernel")
	if err != nil {
		return nil, err
	}
	outF, err := Conv1D(sigF, kerF, bm)
	if err != nil {
		return nil, err
	}
	return encodeFloat32LE(outF), nil
}

// Conv2DBytes executes the dsp-conv.warrant `conv2d` operation over little-endian
// IEEE-754 float32 byte buffers, enforcing all warrant byte bounds upfront.
func Conv2DBytes(
	image, kernel []byte,
	height, width, kh, kw, mode uint32,
) ([]byte, error) {
	if len(image) == 0 {
		return nil, newConvError(ErrKindImageSizeMismatch, "image must be non-empty")
	}
	if len(image) > MaxSignalBytes {
		return nil, newConvError(ErrKindInvalidInput, "image byte length exceeds 67108864")
	}
	if len(kernel) == 0 {
		return nil, newConvError(ErrKindEmptyKernel, "")
	}
	if len(kernel) > MaxKernelBytes {
		return nil, newConvError(ErrKindInvalidInput, "kernel byte length exceeds 4194304")
	}
	bm, err := parseModeNat(mode)
	if err != nil {
		return nil, err
	}
	imgF, err := decodeFloat32LE(image, "image")
	if err != nil {
		return nil, err
	}
	kerF, err := decodeFloat32LE(kernel, "kernel")
	if err != nil {
		return nil, err
	}
	outF, err := Conv2D(imgF, kerF, height, width, kh, kw, bm)
	if err != nil {
		return nil, err
	}
	return encodeFloat32LE(outF), nil
}

// SepConv2DBytes executes the dsp-conv.warrant `sep_conv2d` operation over
// little-endian IEEE-754 float32 byte buffers, enforcing all warrant byte bounds upfront.
func SepConv2DBytes(
	image, hKernel, vKernel []byte,
	height, width, mode uint32,
) ([]byte, error) {
	if len(image) == 0 {
		return nil, newConvError(ErrKindImageSizeMismatch, "image must be non-empty")
	}
	if len(image) > MaxSignalBytes {
		return nil, newConvError(ErrKindInvalidInput, "image byte length exceeds 67108864")
	}
	if len(hKernel) == 0 || len(vKernel) == 0 {
		return nil, newConvError(ErrKindEmptyKernel, "")
	}
	if len(hKernel) > MaxKernelBytes {
		return nil, newConvError(ErrKindInvalidInput, "h_kernel byte length exceeds 4194304")
	}
	if len(vKernel) > MaxKernelBytes {
		return nil, newConvError(ErrKindInvalidInput, "v_kernel byte length exceeds 4194304")
	}
	bm, err := parseModeNat(mode)
	if err != nil {
		return nil, err
	}
	imgF, err := decodeFloat32LE(image, "image")
	if err != nil {
		return nil, err
	}
	hkF, err := decodeFloat32LE(hKernel, "h_kernel")
	if err != nil {
		return nil, err
	}
	vkF, err := decodeFloat32LE(vKernel, "v_kernel")
	if err != nil {
		return nil, err
	}
	outF, err := SepConv2D(imgF, hkF, vkF, height, width, bm)
	if err != nil {
		return nil, err
	}
	return encodeFloat32LE(outF), nil
}

func parseModeNat(mode uint32) (BoundaryMode, error) {
	if mode > uint32(BoundaryWrap) {
		return 0, newConvError(ErrKindInvalidInput, "invalid boundary mode "+strconv.FormatUint(uint64(mode), 10))
	}
	return BoundaryMode(mode), nil
}

func decodeFloat32LE(b []byte, label string) ([]float32, error) {
	if len(b)%4 != 0 {
		return nil, newConvError(ErrKindInvalidInput, label+" byte length must be a multiple of 4")
	}
	n := len(b) / 4
	out := make([]float32, n)
	for i := 0; i < n; i++ {
		out[i] = math.Float32frombits(binary.LittleEndian.Uint32(b[i*4 : i*4+4]))
	}
	return out, nil
}

func encodeFloat32LE(xs []float32) []byte {
	out := make([]byte, len(xs)*4)
	for i, x := range xs {
		binary.LittleEndian.PutUint32(out[i*4:i*4+4], math.Float32bits(x))
	}
	return out
}
