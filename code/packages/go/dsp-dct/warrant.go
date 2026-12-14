package dspdct

import (
	"encoding/binary"
	"math"
)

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

// DCTBytes implements the dsp-dct.warrant operation:
//
//	op dct(signal: Bytes, dct_type: Nat, norm: Nat) -> Result<Bytes, DctError>
func DCTBytes(signal []byte, dctType, norm uint64) ([]byte, error) {
	if len(signal) == 0 {
		return nil, errEmpty()
	}
	if len(signal) > MaxSignalBytes {
		return nil, errInvalidf("signal byte length %d exceeds maximum %d", len(signal), MaxSignalBytes)
	}
	floats, err := bytesToFloat32Slice(signal)
	if err != nil {
		return nil, err
	}
	coeffs, err := DCT(floats, DctType(dctType), DctNorm(norm))
	if err != nil {
		return nil, err
	}
	return float32SliceToBytes(coeffs)
}

// IDCTBytes implements the dsp-dct.warrant operation:
//
//	op idct(coeffs: Bytes, dct_type: Nat, norm: Nat) -> Result<Bytes, DctError>
func IDCTBytes(coeffs []byte, dctType, norm uint64) ([]byte, error) {
	if len(coeffs) == 0 {
		return nil, errEmpty()
	}
	if len(coeffs) > MaxSignalBytes {
		return nil, errInvalidf("coeffs byte length %d exceeds maximum %d", len(coeffs), MaxSignalBytes)
	}
	floats, err := bytesToFloat32Slice(coeffs)
	if err != nil {
		return nil, err
	}
	recovered, err := IDCT(floats, DctType(dctType), DctNorm(norm))
	if err != nil {
		return nil, err
	}
	return float32SliceToBytes(recovered)
}

// DCT2DBytes implements the dsp-dct.warrant operation:
//
//	op dct_2d(image: Bytes, height: Nat, width: Nat, dct_type: Nat, norm: Nat) -> Result<Bytes, DctError>
func DCT2DBytes(image []byte, height, width, dctType, norm uint64) ([]byte, error) {
	if height == 0 || height > uint64(MaxDCTLen) {
		return nil, errInvalidf("height %d must be in [1, %d]", height, MaxDCTLen)
	}
	if width == 0 || width > uint64(MaxDCTLen) {
		return nil, errInvalidf("width %d must be in [1, %d]", width, MaxDCTLen)
	}
	if len(image) == 0 {
		return nil, errEmpty()
	}
	if len(image) > MaxSignalBytes {
		return nil, errInvalidf("image byte length %d exceeds maximum %d", len(image), MaxSignalBytes)
	}
	floats, err := bytesToFloat32Slice(image)
	if err != nil {
		return nil, err
	}
	out, err := DCT2D(floats, uint32(height), uint32(width), DctType(dctType), DctNorm(norm))
	if err != nil {
		return nil, err
	}
	return float32SliceToBytes(out)
}

// IDCT2DBytes implements the dsp-dct.warrant operation:
//
//	op idct_2d(image: Bytes, height: Nat, width: Nat, dct_type: Nat, norm: Nat) -> Result<Bytes, DctError>
func IDCT2DBytes(image []byte, height, width, dctType, norm uint64) ([]byte, error) {
	if height == 0 || height > uint64(MaxDCTLen) {
		return nil, errInvalidf("height %d must be in [1, %d]", height, MaxDCTLen)
	}
	if width == 0 || width > uint64(MaxDCTLen) {
		return nil, errInvalidf("width %d must be in [1, %d]", width, MaxDCTLen)
	}
	if len(image) == 0 {
		return nil, errEmpty()
	}
	if len(image) > MaxSignalBytes {
		return nil, errInvalidf("image byte length %d exceeds maximum %d", len(image), MaxSignalBytes)
	}
	floats, err := bytesToFloat32Slice(image)
	if err != nil {
		return nil, err
	}
	out, err := IDCT2D(floats, uint32(height), uint32(width), DctType(dctType), DctNorm(norm))
	if err != nil {
		return nil, err
	}
	return float32SliceToBytes(out)
}
