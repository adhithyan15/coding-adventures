package dspwavelets

import (
	"encoding/binary"
	"fmt"
	"math"
)

const (
	// MaxSignalBytes is the warrant byte cap for 1-D signals, coefficient
	// buffers, and 2-D images (67,108,864 bytes = MaxSamples * 4 bytes/float32),
	// matching dsp-wavelets.warrant.
	MaxSignalBytes = MaxSamples * 4

	// MaxScalesBytes is the warrant byte cap for CWT scale vectors
	// (4,096 bytes = MaxScales * 4 bytes/float32), matching dsp-wavelets.warrant.
	MaxScalesBytes = MaxScales * 4
)

// DWT1DBytes implements the dsp-wavelets.warrant operation:
//
//	op dwt_1d(signal: Bytes, wavelet: Nat, levels: Nat, boundary: Nat) -> Result<Bytes, WaveletError>
//
// Enforces len(signal) > 0, len(signal) <= 67108864 (MaxSignalBytes),
// 1 <= levels <= 31, valid wavelet/boundary Nat selectors, and 4-byte IEEE-754
// little-endian float32 alignment upfront before allocating or transforming.
func DWT1DBytes(signal []byte, wavelet, levels, boundary uint32) ([]byte, error) {
	if len(signal) == 0 {
		return nil, newErr(ErrEmptySignal, "")
	}
	if len(signal) > MaxSignalBytes {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("signal byte length %d exceeds %d", len(signal), MaxSignalBytes))
	}
	if err := checkLevels(levels); err != nil {
		return nil, err
	}
	wt, err := parseWaveletNat(wavelet)
	if err != nil {
		return nil, err
	}
	wb, err := parseBoundaryNat(boundary)
	if err != nil {
		return nil, err
	}
	sigF, err := decodeFloat32LE(signal, ErrInvalidParam, "signal")
	if err != nil {
		return nil, err
	}
	outF, err := DWT1D(sigF, wt, levels, wb)
	if err != nil {
		return nil, err
	}
	return encodeFloat32LE(outF)
}

// IDWT1DBytes implements the dsp-wavelets.warrant operation:
//
//	op idwt_1d(coeffs: Bytes, wavelet: Nat, levels: Nat, boundary: Nat, output_length: Nat) -> Result<Bytes, WaveletError>
//
// Enforces len(coeffs) > 0, len(coeffs) <= 67108864 (MaxSignalBytes),
// 1 <= levels <= 31, 1 <= output_length <= 16777216 (MaxSamples), valid
// wavelet/boundary Nat selectors, and 4-byte float32 alignment.
func IDWT1DBytes(coeffs []byte, wavelet, levels, boundary, outputLength uint32) ([]byte, error) {
	if len(coeffs) == 0 {
		return nil, newErr(ErrEmptySignal, "")
	}
	if len(coeffs) > MaxSignalBytes {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("coeffs byte length %d exceeds %d", len(coeffs), MaxSignalBytes))
	}
	if err := checkLevels(levels); err != nil {
		return nil, err
	}
	if outputLength == 0 || uint64(outputLength) > uint64(MaxSamples) {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("output_length %d must be in [1, %d]", outputLength, MaxSamples))
	}
	wt, err := parseWaveletNat(wavelet)
	if err != nil {
		return nil, err
	}
	wb, err := parseBoundaryNat(boundary)
	if err != nil {
		return nil, err
	}
	coeffsF, err := decodeFloat32LE(coeffs, ErrInvalidCoefficients, "coeffs")
	if err != nil {
		return nil, err
	}
	outF, err := IDWT1D(coeffsF, wt, levels, wb, outputLength)
	if err != nil {
		return nil, err
	}
	return encodeFloat32LE(outF)
}

// DWT2DBytes implements the dsp-wavelets.warrant operation:
//
//	op dwt_2d(image: Bytes, n_rows: Nat, n_cols: Nat, wavelet: Nat, levels: Nat, boundary: Nat) -> Result<Bytes, WaveletError>
//
// Enforces len(image) > 0, len(image) <= 67108864 (MaxSignalBytes),
// 1 <= n_rows, n_cols <= 16777216 (MaxSamples), 1 <= levels <= 31, valid
// wavelet/boundary Nat selectors, and 4-byte float32 alignment.
func DWT2DBytes(image []byte, nRows, nCols, wavelet, levels, boundary uint32) ([]byte, error) {
	if len(image) == 0 {
		return nil, newErr(ErrEmptySignal, "")
	}
	if len(image) > MaxSignalBytes {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("image byte length %d exceeds %d", len(image), MaxSignalBytes))
	}
	if nRows == 0 || uint64(nRows) > uint64(MaxSamples) || nCols == 0 || uint64(nCols) > uint64(MaxSamples) {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("image dimensions %dx%d must be in [1, %d]", nRows, nCols, MaxSamples))
	}
	if err := checkLevels(levels); err != nil {
		return nil, err
	}
	wt, err := parseWaveletNat(wavelet)
	if err != nil {
		return nil, err
	}
	wb, err := parseBoundaryNat(boundary)
	if err != nil {
		return nil, err
	}
	imgF, err := decodeFloat32LE(image, ErrInvalidParam, "image")
	if err != nil {
		return nil, err
	}
	outF, err := DWT2D(imgF, nRows, nCols, wt, levels, wb)
	if err != nil {
		return nil, err
	}
	return encodeFloat32LE(outF)
}

// IDWT2DBytes implements the dsp-wavelets.warrant operation:
//
//	op idwt_2d(coeffs: Bytes, n_rows: Nat, n_cols: Nat, wavelet: Nat, levels: Nat, boundary: Nat) -> Result<Bytes, WaveletError>
//
// Enforces len(coeffs) > 0, len(coeffs) <= 67108864 (MaxSignalBytes),
// 1 <= n_rows, n_cols <= 16777216 (MaxSamples), 1 <= levels <= 31, valid
// wavelet/boundary Nat selectors, and 4-byte float32 alignment.
func IDWT2DBytes(coeffs []byte, nRows, nCols, wavelet, levels, boundary uint32) ([]byte, error) {
	if len(coeffs) == 0 {
		return nil, newErr(ErrEmptySignal, "")
	}
	if len(coeffs) > MaxSignalBytes {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("coeffs byte length %d exceeds %d", len(coeffs), MaxSignalBytes))
	}
	if nRows == 0 || uint64(nRows) > uint64(MaxSamples) || nCols == 0 || uint64(nCols) > uint64(MaxSamples) {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("image dimensions %dx%d must be in [1, %d]", nRows, nCols, MaxSamples))
	}
	if err := checkLevels(levels); err != nil {
		return nil, err
	}
	wt, err := parseWaveletNat(wavelet)
	if err != nil {
		return nil, err
	}
	wb, err := parseBoundaryNat(boundary)
	if err != nil {
		return nil, err
	}
	coeffsF, err := decodeFloat32LE(coeffs, ErrInvalidCoefficients, "coeffs")
	if err != nil {
		return nil, err
	}
	outF, err := IDWT2D(coeffsF, nRows, nCols, wt, levels, wb)
	if err != nil {
		return nil, err
	}
	return encodeFloat32LE(outF)
}

// CWTBytes implements the dsp-wavelets.warrant operation:
//
//	op cwt(signal: Bytes, scales: Bytes, wavelet: Nat) -> Result<Bytes, WaveletError>
//
// Enforces len(signal) > 0, len(signal) <= 67108864 (MaxSignalBytes),
// len(scales) > 0, len(scales) <= 4096 (MaxScalesBytes), valid wavelet Nat
// selector (7 = Morlet, 8 = MexicanHat), and 4-byte float32 alignment.
func CWTBytes(signal, scales []byte, wavelet uint32) ([]byte, error) {
	if len(signal) == 0 {
		return nil, newErr(ErrEmptySignal, "")
	}
	if len(signal) > MaxSignalBytes {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("signal byte length %d exceeds %d", len(signal), MaxSignalBytes))
	}
	if len(scales) == 0 {
		return nil, newErr(ErrInvalidParam, "scales byte buffer must be non-empty")
	}
	if len(scales) > MaxScalesBytes {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("scales byte length %d exceeds %d", len(scales), MaxScalesBytes))
	}
	wt, err := parseWaveletNat(wavelet)
	if err != nil {
		return nil, err
	}
	sigF, err := decodeFloat32LE(signal, ErrInvalidParam, "signal")
	if err != nil {
		return nil, err
	}
	scalesF, err := decodeFloat32LE(scales, ErrInvalidParam, "scales")
	if err != nil {
		return nil, err
	}
	outF, err := CWT(sigF, scalesF, wt)
	if err != nil {
		return nil, err
	}
	return encodeFloat32LE(outF)
}

// parseWaveletNat maps the warrant Nat wavelet selector to a WaveletType:
//
//	0 -> Haar
//	1 -> Daubechies(2)
//	2 -> Daubechies(4)
//	3 -> Daubechies(6)
//	4 -> Daubechies(8)
//	5 -> Symlets(4)
//	6 -> Coiflets(1)
//	7 -> Morlet
//	8 -> MexicanHat
func parseWaveletNat(wavelet uint32) (WaveletType, error) {
	switch wavelet {
	case 0:
		return Haar(), nil
	case 1:
		return Daubechies(2), nil
	case 2:
		return Daubechies(4), nil
	case 3:
		return Daubechies(6), nil
	case 4:
		return Daubechies(8), nil
	case 5:
		return Symlets(4), nil
	case 6:
		return Coiflets(1), nil
	case 7:
		return Morlet(), nil
	case 8:
		return MexicanHat(), nil
	default:
		return WaveletType{}, newErr(ErrInvalidParam, fmt.Sprintf("invalid wavelet selector %d", wavelet))
	}
}

func parseBoundaryNat(boundary uint32) (WaveletBoundary, error) {
	if boundary > uint32(BoundaryPeriodic) {
		return 0, newErr(ErrInvalidParam, fmt.Sprintf("invalid boundary mode %d", boundary))
	}
	return WaveletBoundary(boundary), nil
}

func decodeFloat32LE(b []byte, errKind error, label string) ([]float32, error) {
	if len(b)%4 != 0 {
		return nil, newErr(errKind, fmt.Sprintf("%s byte length %d must be a multiple of 4", label, len(b)))
	}
	n := len(b) / 4
	out := make([]float32, n)
	for i := 0; i < n; i++ {
		out[i] = math.Float32frombits(binary.LittleEndian.Uint32(b[i*4 : i*4+4]))
	}
	return out, nil
}

func encodeFloat32LE(xs []float32) ([]byte, error) {
	byteLen, ok := checkedMul(len(xs), 4)
	if !ok {
		return nil, newErr(ErrInvalidParam, "byte output length overflow")
	}
	out := make([]byte, byteLen)
	for i, x := range xs {
		binary.LittleEndian.PutUint32(out[i*4:i*4+4], math.Float32bits(x))
	}
	return out, nil
}
