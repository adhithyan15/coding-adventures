package pcmaudio

import (
	"encoding/binary"
	"math"
)

// flushF32 normalizes IEEE-754 negative zero and sub-threshold denormal values
// (|x| < 1e-30) to positive +0.0, and guards against non-finite outputs.
func flushF32(v float32) float32 {
	if math.IsNaN(float64(v)) || math.IsInf(float64(v), 0) {
		return 0.0
	}
	if v == 0 || math.Abs(float64(v)) < DenormalThreshold {
		return 0.0
	}
	return v
}

// flushF64 normalizes IEEE-754 negative zero and sub-threshold denormal values
// (|x| < 1e-30) to positive +0.0, and guards against non-finite outputs.
func flushF64(v float64) float64 {
	if !isFinite64(v) {
		return 0.0
	}
	if v == 0 || math.Abs(v) < DenormalThreshold {
		return 0.0
	}
	return v
}

// normalizeZero64 turns -0.0 into +0.0 while preserving small positive values
// such as sub-1e-30 timestamps.
func normalizeZero64(v float64) float64 {
	if v == 0 {
		return 0.0
	}
	return v
}

// ClampToPCM16 saturates an arbitrary signed 64-bit integer into [-32768, 32767]
// without two's-complement wrap-around overflow (CWE-190).
//
// Matches pcm-audio.warrant's clamp_pcm16_model exactly:
//
//	v >  32767 ->  32767
//	v < -32768 -> -32768
//	otherwise  ->  int16(v)
func ClampToPCM16(v int64) int16 {
	if v > int64(PCM16Max) {
		return PCM16Max
	}
	if v < int64(PCM16Min) {
		return PCM16Min
	}
	return int16(v)
}

// SafeRoundSample quantizes one normalized floating-point sample into a signed
// 16-bit PCM integer, returning (sample, wasClipped, err).
//
//   - x in [ 0.0, 1.0] -> round(x * 32767)
//   - x in [-1.0, 0.0) -> round(x * 32768)
//   - |x| > 1.0        -> saturated to boundary, wasClipped = true
//   - NaN or +/-Inf    -> rejected fail-closed with ErrNonFiniteSample
func SafeRoundSample(sample float64) (int16, bool, error) {
	if !isFinite64(sample) {
		return 0, false, newPcmError(
			ErrNonFiniteSample, ErrInvalidParameter,
			"audio sample must be finite, got %v", sample,
		)
	}

	clipped := sample < -1.0 || sample > 1.0
	bounded := sample
	if bounded > 1.0 {
		bounded = 1.0
	} else if bounded < -1.0 {
		bounded = -1.0
	}

	var raw float64
	if bounded >= 0.0 {
		raw = math.Round(bounded * float64(PCM16Max))
	} else {
		raw = math.Round(bounded * float64(-int64(PCM16Min)))
	}

	return ClampToPCM16(int64(raw)), clipped, nil
}

// SafeRoundSampleF32 quantizes a 32-bit floating-point sample into signed
// 16-bit PCM using the same asymmetric scaling and clipping rules.
func SafeRoundSampleF32(sample float32) (int16, bool, error) {
	return SafeRoundSample(float64(sample))
}

// FloatToPCM16 is an alias for SafeRoundSample matching Python/Rust naming.
func FloatToPCM16(sample float64) (int16, bool, error) {
	return SafeRoundSample(sample)
}

// PCM16ToF32 reconstructs a normalized float32 amplitude in [-1.0, 1.0] from
// a signed 16-bit PCM integer, flushing -0.0 and denormals to +0.0.
func PCM16ToF32(sample int16) float32 {
	var v float32
	if sample >= 0 {
		v = float32(sample) / float32(PCM16Max)
	} else {
		v = float32(sample) / float32(-int32(PCM16Min))
	}
	return flushF32(v)
}

// PCM16ToF64 reconstructs a normalized float64 amplitude in [-1.0, 1.0] from
// a signed 16-bit PCM integer, flushing -0.0 and denormals to +0.0.
func PCM16ToF64(sample int16) float64 {
	var v float64
	if sample >= 0 {
		v = float64(sample) / float64(PCM16Max)
	} else {
		v = float64(sample) / float64(-int64(PCM16Min))
	}
	return flushF64(v)
}

// PcmAudio is an immutable container for quantized 16-bit PCM samples along
// with their format metadata, start timestamp, and clipping statistics.
//
// Defensive copies are made on ingestion and returned from accessor methods so
// PcmAudio values are safe to share across concurrent goroutines.
type PcmAudio struct {
	samples            []int16
	format             PcmFormat
	startTimeSeconds   float64
	clippedSampleCount int
}

// PCMBuffer and PcmBuffer are type aliases for cross-language API parity.
type (
	PCMBuffer = PcmAudio
	PcmBuffer = PcmAudio
)

func validateBufferEnvelope(sampleLen int, format PcmFormat, startTimeSeconds float64) error {
	if err := format.validate(); err != nil {
		return err
	}
	if sampleLen > MaxSamples {
		return newPcmError(
			ErrSampleCountTooLarge, ErrOversizedChunk,
			"sample count %d exceeds maximum allowable %d", sampleLen, MaxSamples,
		)
	}
	if !isFinite64(startTimeSeconds) {
		return newPcmError(
			ErrNonFiniteNumber, ErrInvalidParameter,
			"parameter 'start_time_seconds' must be finite, got %v", startTimeSeconds,
		)
	}
	duration := float64(sampleLen) / format.sampleRateHz
	if !isFinite64(duration) || duration > MaxDurationSeconds {
		return newPcmError(
			ErrDurationTooLong, ErrInvalidParameter,
			"duration %v s exceeds maximum %v s", duration, MaxDurationSeconds,
		)
	}
	return nil
}

// FromInt16 constructs a PcmAudio container from pre-quantized 16-bit samples,
// copying the slice defensively and enforcing MaxSamples and MaxDurationSeconds.
func FromInt16(samples []int16, format PcmFormat, startTimeSeconds float64) (PcmAudio, error) {
	if err := validateBufferEnvelope(len(samples), format, startTimeSeconds); err != nil {
		return PcmAudio{}, err
	}

	copied := make([]int16, len(samples))
	copy(copied, samples)

	return PcmAudio{
		samples:            copied,
		format:             format,
		startTimeSeconds:   normalizeZero64(startTimeSeconds),
		clippedSampleCount: 0,
	}, nil
}

// FromFloat64Slice quantizes a slice of float64 samples into a 16-bit PcmAudio
// buffer, tracking how many samples exceeded [-1.0, 1.0].
func FromFloat64Slice(samples []float64, format PcmFormat, startTimeSeconds float64) (PcmAudio, error) {
	if err := validateBufferEnvelope(len(samples), format, startTimeSeconds); err != nil {
		return PcmAudio{}, err
	}

	pcmSamples := make([]int16, len(samples))
	clippedCount := 0
	for i, sample := range samples {
		pcm, clipped, err := SafeRoundSample(sample)
		if err != nil {
			return PcmAudio{}, err
		}
		pcmSamples[i] = pcm
		if clipped {
			clippedCount++
		}
	}

	return PcmAudio{
		samples:            pcmSamples,
		format:             format,
		startTimeSeconds:   normalizeZero64(startTimeSeconds),
		clippedSampleCount: clippedCount,
	}, nil
}

// FromFloat32Slice quantizes a slice of float32 samples into a 16-bit PcmAudio
// buffer, tracking how many samples exceeded [-1.0, 1.0].
func FromFloat32Slice(samples []float32, format PcmFormat, startTimeSeconds float64) (PcmAudio, error) {
	if err := validateBufferEnvelope(len(samples), format, startTimeSeconds); err != nil {
		return PcmAudio{}, err
	}

	pcmSamples := make([]int16, len(samples))
	clippedCount := 0
	for i, sample := range samples {
		pcm, clipped, err := SafeRoundSampleF32(sample)
		if err != nil {
			return PcmAudio{}, err
		}
		pcmSamples[i] = pcm
		if clipped {
			clippedCount++
		}
	}

	return PcmAudio{
		samples:            pcmSamples,
		format:             format,
		startTimeSeconds:   normalizeZero64(startTimeSeconds),
		clippedSampleCount: clippedCount,
	}, nil
}

// EncodeSampleBuffer encodes raw floating-point samples with explicit sample
// rate and start timestamp into a mono 16-bit PcmAudio buffer.
func EncodeSampleBuffer(samples []float64, sampleRateHz float64, startTimeSeconds float64) (PcmAudio, error) {
	format, err := Mono16BitFormat(sampleRateHz)
	if err != nil {
		return PcmAudio{}, err
	}
	return FromFloat64Slice(samples, format, startTimeSeconds)
}

// SamplesToPCMBuffer encodes raw floating-point samples into a mono 16-bit
// PcmAudio buffer starting at t = 0.0 s.
func SamplesToPCMBuffer(samples []float64, sampleRateHz float64) (PcmAudio, error) {
	return EncodeSampleBuffer(samples, sampleRateHz, 0.0)
}

// SampleCount returns the number of stored PCM samples.
func (a PcmAudio) SampleCount() int {
	return len(a.samples)
}

// SamplePeriodSeconds returns the spacing between adjacent samples (1 / fs),
// or 0.0 if the receiver is an uninitialized zero-value PcmAudio.
func (a PcmAudio) SamplePeriodSeconds() float64 {
	if a.format.sampleRateHz <= 0.0 || !isFinite64(a.format.sampleRateHz) {
		return 0.0
	}
	return flushF64(1.0 / a.format.sampleRateHz)
}

// DurationSeconds returns the half-open duration covered by this audio buffer,
// or 0.0 if the receiver is an uninitialized zero-value PcmAudio.
func (a PcmAudio) DurationSeconds() float64 {
	if a.format.sampleRateHz <= 0.0 || !isFinite64(a.format.sampleRateHz) {
		return 0.0
	}
	return flushF64(float64(len(a.samples)) / a.format.sampleRateHz)
}

// TimeAt returns the timestamp in seconds for sample index i, guarding against
// out-of-bounds indices, invalid formats, and floating-point overflow.
func (a PcmAudio) TimeAt(index int) (float64, error) {
	if err := a.format.validate(); err != nil {
		return 0, err
	}
	if index < 0 || index >= len(a.samples) {
		return 0, newPcmError(
			ErrIndexOutOfBounds, ErrInvalidParameter,
			"index %d out of bounds for buffer of size %d", index, len(a.samples),
		)
	}
	ts := a.startTimeSeconds + float64(index)/a.format.sampleRateHz
	if !isFinite64(ts) {
		return 0, newPcmError(
			ErrIntegerOverflow, ErrInvalidParameter,
			"integer overflow during sample timestamp calculation",
		)
	}
	return normalizeZero64(ts), nil
}

// Samples returns a defensive copy of the underlying signed 16-bit samples.
func (a PcmAudio) Samples() []int16 {
	if len(a.samples) == 0 {
		return []int16{}
	}
	out := make([]int16, len(a.samples))
	copy(out, a.samples)
	return out
}

// IntoSamples returns a defensive copy of the stored signed 16-bit samples.
func (a PcmAudio) IntoSamples() []int16 {
	return a.Samples()
}

// Format returns the validated PcmFormat metadata.
func (a PcmAudio) Format() PcmFormat {
	return a.format
}

// StartTimeSeconds returns the buffer start timestamp in seconds.
func (a PcmAudio) StartTimeSeconds() float64 {
	return normalizeZero64(a.startTimeSeconds)
}

// ClippedSampleCount returns the count of samples saturated to [-1.0, 1.0]
// during floating-point quantization.
func (a PcmAudio) ClippedSampleCount() int {
	return a.clippedSampleCount
}

// ToF32Slice converts the stored 16-bit PCM integers back to normalized float32
// values in [-1.0, 1.0].
func (a PcmAudio) ToF32Slice() []float32 {
	out := make([]float32, len(a.samples))
	for i, s := range a.samples {
		out[i] = PCM16ToF32(s)
	}
	return out
}

// ToLittleEndianBytes packs the stored 16-bit PCM integers into canonical
// little-endian byte order, enforcing checked sizing and MaxWAVBytes bounds.
func (a PcmAudio) ToLittleEndianBytes() ([]byte, error) {
	n := len(a.samples)
	if n > MaxSamples {
		return nil, newPcmError(
			ErrSampleCountTooLarge, ErrOversizedChunk,
			"sample count %d exceeds maximum allowable %d", n, MaxSamples,
		)
	}
	if n > math.MaxInt/2 {
		return nil, newPcmError(
			ErrIntegerOverflow, ErrOversizedChunk,
			"integer overflow during byte packing calculation",
		)
	}
	byteLen := n * 2
	if byteLen > MaxWAVBytes {
		return nil, newPcmError(
			ErrOversizedWAV, ErrOversizedChunk,
			"WAV byte size %d exceeds maximum allowable %d", byteLen, MaxWAVBytes,
		)
	}

	out := make([]byte, byteLen)
	for i, s := range a.samples {
		binary.LittleEndian.PutUint16(out[i*2:i*2+2], uint16(s))
	}
	return out, nil
}

// ToWAVBytes serializes this PcmAudio buffer into canonical RIFF/WAVE bytes.
func (a PcmAudio) ToWAVBytes() ([]byte, error) {
	return ToWAVBytes(a)
}
