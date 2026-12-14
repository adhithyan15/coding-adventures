package dspfft

import (
	"encoding/binary"
	"math"
)

// bytesToFloat32Slice decodes little-endian IEEE 754 float32 samples after
// checking alignment and overflow-safe capacity bounds (CWE-190 / CWE-400).
func bytesToFloat32Slice(raw []byte) ([]float32, error) {
	if len(raw)%4 != 0 {
		return nil, errInvalidf("byte buffer length %d is not a multiple of 4 (float32)", len(raw))
	}
	count := len(raw) / 4
	out := make([]float32, count)
	for i := 0; i < count; i++ {
		bits := binary.LittleEndian.Uint32(raw[4*i : 4*i+4])
		out[i] = math.Float32frombits(bits)
	}
	return out, nil
}

// float32SliceToBytes encodes float32 samples into little-endian IEEE 754 bytes.
func float32SliceToBytes(vals []float32) ([]byte, error) {
	byteLen, ok := checkedMul(len(vals), 4)
	if !ok {
		return nil, errInvalid("byte output length overflow")
	}
	out := make([]byte, byteLen)
	for i, v := range vals {
		binary.LittleEndian.PutUint32(out[4*i:4*i+4], math.Float32bits(v))
	}
	return out, nil
}

// FFTBytes implements the dsp-fft.warrant operation:
//
//	op fft(signal: Bytes, complex: Bool) -> Result<Bytes, FftError>
//
// Enforces len(signal) > 0, len(signal) <= 67108864 (MaxRealSignalBytes), and
// 4-byte float32 alignment, returning IEEE 754 LE complex spectrum bytes
// (output <= 2 * len(signal)).
func FFTBytes(signal []byte, isComplex bool) ([]byte, error) {
	if len(signal) == 0 {
		return nil, errInvalid("signal byte buffer must not be empty")
	}
	if len(signal) > MaxRealSignalBytes {
		return nil, errInvalidf("signal byte length %d exceeds maximum %d", len(signal), MaxRealSignalBytes)
	}
	floats, err := bytesToFloat32Slice(signal)
	if err != nil {
		return nil, err
	}
	spec, err := FFT(floats, isComplex)
	if err != nil {
		return nil, err
	}
	return float32SliceToBytes(spec.interleaved)
}

// IFFTBytes implements the dsp-fft.warrant operation:
//
//	op ifft(spectrum: Bytes) -> Result<Bytes, FftError>
//
// Enforces len(spectrum) > 0, len(spectrum) <= 134217728 (MaxComplexBytes),
// and 8-byte complex-pair alignment, returning IEEE 754 LE complex signal bytes
// (output <= len(spectrum)).
func IFFTBytes(spectrum []byte) ([]byte, error) {
	if len(spectrum) == 0 {
		return nil, errInvalid("spectrum byte buffer must not be empty")
	}
	if len(spectrum) > MaxComplexBytes {
		return nil, errInvalidf("spectrum byte length %d exceeds maximum %d", len(spectrum), MaxComplexBytes)
	}
	if len(spectrum)%8 != 0 {
		return nil, errInvalidf("complex spectrum byte length %d must be a multiple of 8", len(spectrum))
	}
	floats, err := bytesToFloat32Slice(spectrum)
	if err != nil {
		return nil, err
	}
	ct, err := NewComplexFromInterleaved(floats)
	if err != nil {
		return nil, err
	}
	recovered, err := IFFT(ct)
	if err != nil {
		return nil, err
	}
	return float32SliceToBytes(recovered.interleaved)
}

// RFFTBytes implements the dsp-fft.warrant operation:
//
//	op rfft(signal: Bytes) -> Result<Bytes, FftError>
//
// Enforces len(signal) > 0, len(signal) <= 67108864 (MaxRealSignalBytes), and
// 4-byte float32 alignment, returning IEEE 754 LE half-spectrum bytes
// (output <= len(signal) + 8).
func RFFTBytes(signal []byte) ([]byte, error) {
	if len(signal) == 0 {
		return nil, errInvalid("rfft signal byte buffer must not be empty")
	}
	if len(signal) > MaxRealSignalBytes {
		return nil, errInvalidf("rfft signal byte length %d exceeds maximum %d", len(signal), MaxRealSignalBytes)
	}
	floats, err := bytesToFloat32Slice(signal)
	if err != nil {
		return nil, err
	}
	half, err := RFFTScalar(floats)
	if err != nil {
		return nil, err
	}
	return float32SliceToBytes(half)
}

// IRFFTBytes implements the dsp-fft.warrant operation:
//
//	op irfft(half_spectrum: Bytes, output_length: Nat) -> Result<Bytes, FftError>
//
// Enforces len(half_spectrum) > 0, len(half_spectrum) <= 134217728
// (MaxComplexBytes), 1 <= output_length <= 1048576 (MaxFFTLen), and 8-byte
// complex-pair alignment, returning IEEE 754 LE real signal bytes
// (output <= 4 * output_length).
func IRFFTBytes(halfSpectrum []byte, outputLength uint64) ([]byte, error) {
	if outputLength == 0 || outputLength > uint64(MaxFFTLen) {
		return nil, errInvalidf("irfft output_length %d must be in [1, %d]", outputLength, MaxFFTLen)
	}
	if len(halfSpectrum) == 0 {
		return nil, errInvalid("irfft half_spectrum byte buffer must not be empty")
	}
	if len(halfSpectrum) > MaxComplexBytes {
		return nil, errInvalidf("irfft half_spectrum byte length %d exceeds maximum %d", len(halfSpectrum), MaxComplexBytes)
	}
	if len(halfSpectrum)%8 != 0 {
		return nil, errInvalidf("irfft half_spectrum byte length %d must be a multiple of 8", len(halfSpectrum))
	}
	floats, err := bytesToFloat32Slice(halfSpectrum)
	if err != nil {
		return nil, err
	}
	recovered, err := IRFFTScalar(floats, uint32(outputLength))
	if err != nil {
		return nil, err
	}
	return float32SliceToBytes(recovered)
}
