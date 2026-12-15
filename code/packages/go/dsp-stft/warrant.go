package dspstft

import (
	"encoding/binary"
	"math"
	"strconv"
)

// MaxSignalBytes is the warrant byte cap for signal and spectrogram buffers
// (67,108,864 bytes = MaxSamples * 4 bytes/float32).
const MaxSignalBytes = MaxSamples * 4

// StftBytes executes the dsp-stft.warrant `stft` operation over little-endian
// IEEE-754 float32 byte buffers, enforcing all warrant bounds upfront.
func StftBytes(signal []byte, nFFT, hopLength, window uint32) ([]byte, error) {
	if len(signal) == 0 {
		return nil, newStftError(ErrKindEmptySignal, "")
	}
	if len(signal) > MaxSignalBytes {
		return nil, newStftError(ErrKindInvalidParam, "signal byte length exceeds 67108864")
	}
	wt, err := parseWindowNat(window)
	if err != nil {
		return nil, err
	}
	sigF, err := decodeFloat32LE(signal, ErrKindInvalidParam, "signal")
	if err != nil {
		return nil, err
	}
	outF, err := Stft(sigF, nFFT, hopLength, wt)
	if err != nil {
		return nil, err
	}
	return encodeFloat32LE(outF), nil
}

// IstftBytes executes the dsp-stft.warrant `istft` operation over little-endian
// IEEE-754 float32 byte buffers, enforcing all warrant bounds upfront.
func IstftBytes(spectrogram []byte, nFFT, hopLength, window, outputLength uint32) ([]byte, error) {
	if len(spectrogram) == 0 {
		return nil, newStftError(ErrKindInvalidSpectrogram, "spectrogram is empty")
	}
	if len(spectrogram) > MaxSignalBytes {
		return nil, newStftError(ErrKindInvalidParam, "spectrogram byte length exceeds 67108864")
	}
	wt, err := parseWindowNat(window)
	if err != nil {
		return nil, err
	}
	specF, err := decodeFloat32LE(spectrogram, ErrKindInvalidSpectrogram, "spectrogram")
	if err != nil {
		return nil, err
	}
	outF, err := Istft(specF, nFFT, hopLength, wt, outputLength)
	if err != nil {
		return nil, err
	}
	return encodeFloat32LE(outF), nil
}

// SpectrogramBytes executes the dsp-stft.warrant `spectrogram` operation over
// little-endian IEEE-754 float32 byte buffers.
func SpectrogramBytes(signal []byte, nFFT, hopLength, window uint32) ([]byte, error) {
	if len(signal) == 0 {
		return nil, newStftError(ErrKindEmptySignal, "")
	}
	if len(signal) > MaxSignalBytes {
		return nil, newStftError(ErrKindInvalidParam, "signal byte length exceeds 67108864")
	}
	wt, err := parseWindowNat(window)
	if err != nil {
		return nil, err
	}
	sigF, err := decodeFloat32LE(signal, ErrKindInvalidParam, "signal")
	if err != nil {
		return nil, err
	}
	outF, err := Spectrogram(sigF, nFFT, hopLength, wt)
	if err != nil {
		return nil, err
	}
	return encodeFloat32LE(outF), nil
}

// LogSpectrogramBytes executes the dsp-stft.warrant `log_spectrogram`
// operation over little-endian IEEE-754 float32 byte buffers.
func LogSpectrogramBytes(signal []byte, nFFT, hopLength, window uint32) ([]byte, error) {
	if len(signal) == 0 {
		return nil, newStftError(ErrKindEmptySignal, "")
	}
	if len(signal) > MaxSignalBytes {
		return nil, newStftError(ErrKindInvalidParam, "signal byte length exceeds 67108864")
	}
	wt, err := parseWindowNat(window)
	if err != nil {
		return nil, err
	}
	sigF, err := decodeFloat32LE(signal, ErrKindInvalidParam, "signal")
	if err != nil {
		return nil, err
	}
	outF, err := LogSpectrogram(sigF, nFFT, hopLength, wt)
	if err != nil {
		return nil, err
	}
	return encodeFloat32LE(outF), nil
}

func parseWindowNat(window uint32) (WindowType, error) {
	if window > uint32(WindowBlackman) {
		return 0, newStftError(ErrKindInvalidParam, "invalid window type "+strconv.FormatUint(uint64(window), 10))
	}
	return WindowType(window), nil
}

func decodeFloat32LE(b []byte, errKind ErrorKind, label string) ([]float32, error) {
	if len(b)%4 != 0 {
		return nil, newStftError(errKind, label+" byte length must be a multiple of 4")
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
