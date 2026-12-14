package pcmaudio

import (
	"bytes"
	"errors"
	"fmt"
	"math"
	"testing"
)

// splitMix64 is a deterministic 64-bit PRNG for property-based testing.
type splitMix64 struct {
	state uint64
}

func (s *splitMix64) nextUint64() uint64 {
	s.state += 0x9e3779b97f4a7c15
	z := s.state
	z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9
	z = (z ^ (z >> 27)) * 0x94d049bb133111eb
	return z ^ (z >> 31)
}

func assertClose64(t *testing.T, actual, expected float64) {
	t.Helper()
	if math.Abs(actual-expected) > 1e-9 {
		t.Fatalf("got %v, want %v", actual, expected)
	}
}

func TestDefaultsAndConstants(t *testing.T) {
	assertClose64(t, DefaultSampleRateHz, 44100.0)
	if DefaultChannelCount != 1 {
		t.Fatalf("DefaultChannelCount = %d", DefaultChannelCount)
	}
	if DefaultBitDepth != 16 {
		t.Fatalf("DefaultBitDepth = %d", DefaultBitDepth)
	}
	assertClose64(t, DefaultFullScaleVoltage, 1.0)
	if PCM16Min != -32768 || PCM16Max != 32767 {
		t.Fatalf("unexpected PCM16 bounds: [%d, %d]", PCM16Min, PCM16Max)
	}
	if MaxWAVDataBytes != MaxWAVBytes-MinWAVHeaderSize {
		t.Fatalf("MaxWAVDataBytes = %d", MaxWAVDataBytes)
	}

	def := DefaultPcmFormat()
	assertClose64(t, def.SampleRateHz(), 44100.0)
	if def.ChannelCount() != 1 || def.BitDepth() != 16 {
		t.Fatalf("unexpected default format: %+v", def)
	}
	assertClose64(t, def.FullScaleVoltage(), 1.0)
}

func TestPcmFormatValidationAndAccessors(t *testing.T) {
	format, err := NewPcmFormat(48000.0, 2, 16, 1.0)
	if err != nil {
		t.Fatalf("NewPcmFormat failed: %v", err)
	}
	if format.MinimumInteger() != -32768 || format.MaximumInteger() != 32767 {
		t.Fatalf("unexpected integer range")
	}
	if format.SampleWidthBytes() != 2 {
		t.Fatalf("SampleWidthBytes = %d", format.SampleWidthBytes())
	}
	rate, err := format.IntegerSampleRate()
	if err != nil || rate != 48000 {
		t.Fatalf("IntegerSampleRate = %d, %v", rate, err)
	}

	f32Fmt, err := NewPcmFormat(44100.0, 1, 32, 2.5)
	if err != nil || f32Fmt.SampleWidthBytes() != 4 {
		t.Fatalf("32-bit format failed: %+v, %v", f32Fmt, err)
	}

	cases := []struct {
		name string
		sr   float64
		ch   uint16
		bits uint16
		v    float64
		want error
	}{
		{"nan rate", math.NaN(), 1, 16, 1.0, ErrNonFiniteNumber},
		{"inf rate", math.Inf(1), 1, 16, 1.0, ErrNonFiniteNumber},
		{"zero rate", 0.0, 1, 16, 1.0, ErrInvalidParameter},
		{"neg rate", -44100.0, 1, 16, 1.0, ErrInvalidParameter},
		{"subnormal rate", math.SmallestNonzeroFloat64, 1, 16, 1.0, ErrInvalidParameter},
		{"below threshold rate", 1e-31, 1, 16, 1.0, ErrInvalidParameter},
		{"high rate", MaxSampleRateHz + 1, 1, 16, 1.0, ErrSampleRateTooHigh},
		{"zero ch", 44100.0, 0, 16, 1.0, ErrUnsupportedChannelCount},
		{"high ch", 44100.0, MaxChannels + 1, 16, 1.0, ErrUnsupportedChannelCount},
		{"bad bits", 44100.0, 1, 24, 1.0, ErrUnsupportedBitDepth},
		{"nan volt", 44100.0, 1, 16, math.NaN(), ErrNonFiniteNumber},
		{"zero volt", 44100.0, 1, 16, 0.0, ErrInvalidParameter},
		{"neg volt", 44100.0, 1, 16, -1.0, ErrInvalidParameter},
		{"subnormal volt", math.SmallestNonzeroFloat64, 1, 16, 1.0, ErrInvalidParameter},
		{"below threshold volt", 44100.0, 1, 16, 1e-31, ErrInvalidParameter},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			_, err := NewPcmFormat(tc.sr, tc.ch, tc.bits, tc.v)
			if !errors.Is(err, tc.want) || !errors.Is(err, ErrInvalidParameter) {
				t.Fatalf("got err=%v, want %v", err, tc.want)
			}
		})
	}

	// Exact DenormalThreshold boundary is accepted and 1/sampleRateHz stays finite.
	minFmt, err := NewPcmFormat(DenormalThreshold, 1, 16, DenormalThreshold)
	if err != nil {
		t.Fatalf("DenormalThreshold format failed: %v", err)
	}
	minAudio, err := FromInt16(nil, minFmt, 0.0)
	if err != nil {
		t.Fatalf("FromInt16 with DenormalThreshold failed: %v", err)
	}
	if p := minAudio.SamplePeriodSeconds(); math.IsInf(p, 0) || math.IsNaN(p) || p <= 0 {
		t.Fatalf("unexpected SamplePeriodSeconds at DenormalThreshold: %v", p)
	}

	// Non-integer sample rate rejected for WAV headers.
	fracFmt, err := Mono16BitFormat(44100.5)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := fracFmt.IntegerSampleRate(); !errors.Is(err, ErrIntegerSampleRateRequired) {
		t.Fatalf("expected ErrIntegerSampleRateRequired, got %v", err)
	}
	tinyFmt, err := Mono16BitFormat(1e-10)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := tinyFmt.IntegerSampleRate(); !errors.Is(err, ErrIntegerSampleRateRequired) {
		t.Fatalf("expected ErrIntegerSampleRateRequired for tiny rate, got %v", err)
	}

	// Zero-value PcmFormat fails closed without dividing by zero.
	var zeroFmt PcmFormat
	if _, err := zeroFmt.IntegerSampleRate(); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected ErrInvalidParameter for zero PcmFormat, got %v", err)
	}
}

func TestFloatToPCM16AndInverse(t *testing.T) {
	type pair struct {
		in      float64
		want    int16
		clipped bool
	}
	tests := []pair{
		{0.0, 0, false},
		{math.Copysign(0.0, -1), 0, false},
		{1.0, 32767, false},
		{-1.0, -32768, false},
		{2.0, 32767, true},
		{-2.0, -32768, true},
		{0.5, 16384, false},
		{-0.5, -16384, false},
	}
	for _, tc := range tests {
		got, clipped, err := FloatToPCM16(tc.in)
		if err != nil || got != tc.want || clipped != tc.clipped {
			t.Fatalf("FloatToPCM16(%v) = (%d, %v, %v), want (%d, %v, nil)", tc.in, got, clipped, err, tc.want, tc.clipped)
		}
	}

	for _, bad := range []float64{math.NaN(), math.Inf(1), math.Inf(-1)} {
		if _, _, err := SafeRoundSample(bad); !errors.Is(err, ErrNonFiniteSample) {
			t.Fatalf("expected ErrNonFiniteSample for %v, got %v", bad, err)
		}
	}

	if got, clipped, err := SafeRoundSampleF32(-0.5); err != nil || clipped || got != -16384 {
		t.Fatalf("SafeRoundSampleF32(-0.5) = (%d, %v, %v)", got, clipped, err)
	}
	if _, _, err := SafeRoundSampleF32(float32(math.NaN())); !errors.Is(err, ErrNonFiniteSample) {
		t.Fatalf("expected ErrNonFiniteSample for f32 NaN, got %v", err)
	}

	// PCM16ToF32 & PCM16ToF64: positive zero, no -0.0, no denormals.
	z32 := PCM16ToF32(0)
	if z32 != 0 || math.Signbit(float64(z32)) {
		t.Fatalf("PCM16ToF32(0) = %v (signbit=%v)", z32, math.Signbit(float64(z32)))
	}
	z64 := PCM16ToF64(0)
	if z64 != 0 || math.Signbit(z64) {
		t.Fatalf("PCM16ToF64(0) = %v (signbit=%v)", z64, math.Signbit(z64))
	}
	assertClose64(t, float64(PCM16ToF32(32767)), 1.0)
	assertClose64(t, float64(PCM16ToF32(-32768)), -1.0)
	assertClose64(t, PCM16ToF64(32767), 1.0)
	assertClose64(t, PCM16ToF64(-32768), -1.0)

	// Cover internal FTZ helpers directly for non-finite and denormal branches.
	if flushF32(float32(math.NaN())) != 0 || flushF32(1e-35) != 0 {
		t.Fatalf("flushF32 failed on hostile float32")
	}
	if flushF64(math.Inf(1)) != 0 || flushF64(1e-35) != 0 {
		t.Fatalf("flushF64 failed on hostile float64")
	}
}

func TestPcmAudioLifecycleAndImmutability(t *testing.T) {
	// 1 Hz sine wave sampled at 4 Hz: [0, 1, 0, -1]
	pcm, err := EncodeSampleBuffer([]float64{0.0, 1.0, 0.0, -1.0}, 4.0, 0.0)
	if err != nil {
		t.Fatalf("EncodeSampleBuffer failed: %v", err)
	}
	if pcm.SampleCount() != 4 || pcm.ClippedSampleCount() != 0 {
		t.Fatalf("unexpected counts: samples=%d clipped=%d", pcm.SampleCount(), pcm.ClippedSampleCount())
	}
	assertClose64(t, pcm.SamplePeriodSeconds(), 0.25)
	assertClose64(t, pcm.DurationSeconds(), 1.0)
	assertClose64(t, pcm.StartTimeSeconds(), 0.0)

	got := pcm.Samples()
	want := []int16{0, 32767, 0, -32768}
	for i := range want {
		if got[i] != want[i] {
			t.Fatalf("sample[%d] = %d, want %d", i, got[i], want[i])
		}
	}
	// Mutating returned slice must not affect internal buffer.
	got[0] = 999
	if pcm.Samples()[0] != 0 {
		t.Fatalf("Samples() aliased internal storage")
	}
	if pcm.IntoSamples()[0] != 0 {
		t.Fatalf("IntoSamples() saw mutated storage")
	}

	// FromFloat32Slice with clipping.
	f32Buf, err := FromFloat32Slice([]float32{0.0, 1.5, -1.5}, DefaultPcmFormat(), math.Copysign(0.0, -1))
	if err != nil {
		t.Fatal(err)
	}
	if f32Buf.ClippedSampleCount() != 2 {
		t.Fatalf("expected 2 clipped samples, got %d", f32Buf.ClippedSampleCount())
	}
	if math.Signbit(f32Buf.StartTimeSeconds()) {
		t.Fatalf("StartTimeSeconds preserved -0.0")
	}

	// SamplesToPCMBuffer & ToF32Slice.
	buf, err := SamplesToPCMBuffer([]float64{0.0, 0.5, -0.5}, 3.0)
	if err != nil {
		t.Fatal(err)
	}
	f32s := buf.ToF32Slice()
	if len(f32s) != 3 || f32s[0] != 0 || math.Abs(float64(f32s[2])-(-0.5)) > 1e-6 {
		t.Fatalf("unexpected ToF32Slice: %v", f32s)
	}

	// ToLittleEndianBytes.
	fmt3, _ := Mono16BitFormat(3.0)
	leAudio, err := FromInt16([]int16{0, 32767, -32768}, fmt3, 0.0)
	if err != nil {
		t.Fatal(err)
	}
	leBytes, err := leAudio.ToLittleEndianBytes()
	if err != nil || !bytes.Equal(leBytes, []byte{0x00, 0x00, 0xFF, 0x7F, 0x00, 0x80}) {
		t.Fatalf("ToLittleEndianBytes = %x, %v", leBytes, err)
	}

	// Empty FromInt16.
	emptyAudio, err := FromInt16(nil, fmt3, 0.0)
	if err != nil || len(emptyAudio.Samples()) != 0 {
		t.Fatalf("empty FromInt16 failed: %v", err)
	}

	// TimeAt valid & error paths.
	fmt10, _ := Mono16BitFormat(10.0)
	timed, err := FromInt16([]int16{100, 200, 300}, fmt10, 5.0)
	if err != nil {
		t.Fatal(err)
	}
	for i, exp := range []float64{5.0, 5.1, 5.2} {
		ts, err := timed.TimeAt(i)
		if err != nil {
			t.Fatal(err)
		}
		assertClose64(t, ts, exp)
	}
	if _, err := timed.TimeAt(-1); !errors.Is(err, ErrIndexOutOfBounds) {
		t.Fatalf("expected ErrIndexOutOfBounds for -1, got %v", err)
	}
	if _, err := timed.TimeAt(3); !errors.Is(err, ErrIndexOutOfBounds) {
		t.Fatalf("expected ErrIndexOutOfBounds for 3, got %v", err)
	}

	// Zero-value PcmAudio fails closed safely.
	var zeroAudio PcmAudio
	if zeroAudio.SamplePeriodSeconds() != 0.0 || zeroAudio.DurationSeconds() != 0.0 {
		t.Fatalf("zero PcmAudio produced non-zero period/duration")
	}
	if _, err := zeroAudio.TimeAt(0); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("zero PcmAudio TimeAt should error, got %v", err)
	}
	if _, err := zeroAudio.ToWAVBytes(); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("zero PcmAudio ToWAVBytes should error, got %v", err)
	}

	// Error paths in constructors.
	var zeroFmt PcmFormat
	if _, err := FromInt16([]int16{1}, zeroFmt, 0.0); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected error for zero PcmFormat, got %v", err)
	}
	if _, err := FromFloat64Slice([]float64{0.0}, zeroFmt, 0.0); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected error for zero PcmFormat in FromFloat64Slice, got %v", err)
	}
	if _, err := FromFloat32Slice([]float32{0.0}, zeroFmt, 0.0); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected error for zero PcmFormat in FromFloat32Slice, got %v", err)
	}
	if _, err := EncodeSampleBuffer([]float64{0.0}, 0.0, 0.0); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected error for 0 Hz, got %v", err)
	}
	// Non-integer rate rejected by ToWAVBytes.
	fracFmt, _ := Mono16BitFormat(44100.5)
	fracAudio, err := FromInt16([]int16{0, 1}, fracFmt, 0.0)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := fracAudio.ToWAVBytes(); !errors.Is(err, ErrIntegerSampleRateRequired) {
		t.Fatalf("expected ErrIntegerSampleRateRequired from ToWAVBytes, got %v", err)
	}
	if _, err := FromInt16([]int16{1}, DefaultPcmFormat(), math.NaN()); !errors.Is(err, ErrNonFiniteNumber) {
		t.Fatalf("expected ErrNonFiniteNumber, got %v", err)
	}
	if _, err := FromFloat64Slice([]float64{math.NaN()}, DefaultPcmFormat(), 0.0); !errors.Is(err, ErrNonFiniteSample) {
		t.Fatalf("expected ErrNonFiniteSample, got %v", err)
	}
	if _, err := FromFloat32Slice([]float32{float32(math.Inf(1))}, DefaultPcmFormat(), 0.0); !errors.Is(err, ErrNonFiniteSample) {
		t.Fatalf("expected ErrNonFiniteSample, got %v", err)
	}
	// Exceeding MaxDurationSeconds (at 1 Hz, 61 samples = 61 s > 60 s).
	fmt1, _ := Mono16BitFormat(1.0)
	if _, err := FromInt16(make([]int16, 61), fmt1, 0.0); !errors.Is(err, ErrDurationTooLong) {
		t.Fatalf("expected ErrDurationTooLong, got %v", err)
	}
	// Exceeding MaxSamples.
	if _, err := FromInt16(make([]int16, MaxSamples+1), DefaultPcmFormat(), 0.0); !errors.Is(err, ErrSampleCountTooLarge) {
		t.Fatalf("expected ErrSampleCountTooLarge, got %v", err)
	}
	// MaxFloat64 startTimeSeconds with TimeAt(0) succeeds cleanly.
	maxStart, err := FromInt16([]int16{0, 1}, fmt1, math.MaxFloat64)
	if err != nil {
		t.Fatal(err)
	}
	if ts, err := maxStart.TimeAt(0); err != nil || ts != math.MaxFloat64 {
		t.Fatalf("TimeAt(0) with MaxFloat64 failed: %v, %v", ts, err)
	}

	// Nil *PcmError safety & errors.As check.
	var nilErr *PcmError
	if nilErr.Error() != "" || nilErr.Unwrap() != nil {
		t.Fatalf("nil *PcmError methods behaved unexpectedly")
	}
	_, timeErr := maxStart.TimeAt(2)
	var pe *PcmError
	if !errors.As(timeErr, &pe) || pe.Error() == "" {
		t.Fatalf("errors.As(*PcmError) failed: %v", timeErr)
	}
}

// --- Warrant Examples & Claims (pcm-audio.warrant) ---

func clampPCM16Model(v int64) int16 {
	if v > 32767 {
		return 32767
	}
	if v < -32768 {
		return -32768
	}
	return int16(v)
}

func computeDataSizeModel(sampleCount uint64, channels uint16, bps uint16) (DataSize, error) {
	if channels < 1 || channels > 8 {
		return DataSize{}, ErrInvalidParameter
	}
	if bps != 2 && bps != 4 {
		return DataSize{}, ErrInvalidParameter
	}
	if sampleCount > 16777216 {
		return DataSize{}, ErrOversizedChunk
	}
	payload := sampleCount * uint64(channels) * uint64(bps)
	if payload > 67108864 {
		return DataSize{}, ErrOversizedChunk
	}
	return DataSize{Bytes: payload}, nil
}

func computeWAVFileSizeModel(dataSize uint64) (WavFileSize, error) {
	if dataSize > 67108820 {
		return WavFileSize{}, ErrOversizedChunk
	}
	return WavFileSize{Bytes: 44 + dataSize}, nil
}

func TestWarrantExamples(t *testing.T) {
	// clamp_to_pcm16 examples
	if ClampToPCM16(0) != 0 {
		t.Fatal("clamp_zero")
	}
	if ClampToPCM16(32767) != 32767 {
		t.Fatal("clamp_max")
	}
	if ClampToPCM16(50000) != 32767 {
		t.Fatal("clamp_overflow")
	}
	if ClampToPCM16(-32768) != -32768 {
		t.Fatal("clamp_min")
	}
	if ClampToPCM16(-60000) != -32768 {
		t.Fatal("clamp_underflow")
	}

	// compute_data_size examples
	if ds, err := ComputeDataSize(44100, 1, 2); err != nil || ds.Bytes != 88200 {
		t.Fatalf("data_size_mono_16: %+v, %v", ds, err)
	}
	if ds, err := ComputeDataSize(48000, 2, 4); err != nil || ds.Bytes != 384000 {
		t.Fatalf("data_size_stereo_32: %+v, %v", ds, err)
	}
	if _, err := ComputeDataSize(44100, 0, 2); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("data_size_zero_channels_rejected: %v", err)
	}
	if _, err := ComputeDataSize(44100, 9, 2); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("data_size_over_max_channels_rejected: %v", err)
	}
	if _, err := ComputeDataSize(44100, 1, 3); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("data_size_unsupported_bps_rejected: %v", err)
	}
	if _, err := ComputeDataSize(16777217, 1, 2); !errors.Is(err, ErrOversizedChunk) {
		t.Fatalf("data_size_over_max_samples_rejected: %v", err)
	}
	if _, err := ComputeDataSize(16777216, 4, 2); !errors.Is(err, ErrOversizedChunk) {
		t.Fatalf("data_size_over_max_wav_bytes_rejected: %v", err)
	}

	// compute_wav_file_size examples
	if ws, err := ComputeWAVFileSize(0); err != nil || ws.Bytes != 44 {
		t.Fatalf("wav_file_size_empty: %+v, %v", ws, err)
	}
	if ws, err := ComputeWAVFileSize(88200); err != nil || ws.Bytes != 88244 {
		t.Fatalf("wav_file_size_sample: %+v, %v", ws, err)
	}
	if ws, err := ComputeWAVFileSize(67108820); err != nil || ws.Bytes != 67108864 {
		t.Fatalf("wav_file_size_max_accepted: %+v, %v", ws, err)
	}
	if _, err := ComputeWAVFileSize(67108821); !errors.Is(err, ErrOversizedChunk) {
		t.Fatalf("wav_file_size_over_max_rejected: %v", err)
	}
	if _, err := ComputeWAVFileSize(math.MaxUint64); !errors.Is(err, ErrOversizedChunk) || !errors.Is(err, ErrIntegerOverflow) {
		t.Fatalf("wav_file_size_u64_max: %v", err)
	}
}

func TestWarrantClaimsAndSplitMix64PBT(t *testing.T) {
	rng := &splitMix64{state: 0xfeedbeefc001d00d}

	// Boundary + random inputs for Warrant claims.
	edgeI64 := []int64{
		math.MinInt64, -100000, -32769, -32768, -32767, -1, 0, 1, 32766, 32767, 32768, 100000, math.MaxInt64,
	}
	for i := 0; i < 4096; i++ {
		var v int64
		if i < len(edgeI64) {
			v = edgeI64[i]
		} else {
			v = int64(rng.nextUint64())
		}
		got := ClampToPCM16(v)
		want := clampPCM16Model(v)
		if got != want {
			t.Fatalf("clamp_pcm16_agrees(%d): got %d, want %d", v, got, want)
		}
		if got < -32768 || got > 32767 {
			t.Fatalf("clamp_pcm16_within_i16_bounds(%d): %d", v, got)
		}
	}

	edgeSamples := []uint64{0, 1, 44100, 16777215, 16777216, 16777217, math.MaxUint64}
	edgeChannels := []uint16{0, 1, 2, 4, 8, 9, math.MaxUint16}
	edgeBps := []uint16{0, 1, 2, 3, 4, 5, 8}

	checkDataSize := func(samples uint64, ch, bps uint16) {
		got, gotErr := ComputeDataSize(samples, ch, bps)
		want, wantErr := computeDataSizeModel(samples, ch, bps)
		if wantErr == nil {
			if gotErr != nil || got != want || got.Bytes > 67108864 {
				t.Fatalf("ComputeDataSize(%d, %d, %d) = (%+v, %v), want (%+v, nil)", samples, ch, bps, got, gotErr, want)
			}
		} else if !errors.Is(gotErr, wantErr) {
			t.Fatalf("ComputeDataSize(%d, %d, %d) err = %v, want %v", samples, ch, bps, gotErr, wantErr)
		}
	}

	for _, s := range edgeSamples {
		for _, ch := range edgeChannels {
			for _, bps := range edgeBps {
				checkDataSize(s, ch, bps)
			}
		}
	}
	for i := 0; i < 2048; i++ {
		s := rng.nextUint64() % 20000000
		if i%5 == 0 {
			s = rng.nextUint64()
		}
		ch := uint16(rng.nextUint64() % 12)
		bps := uint16(rng.nextUint64() % 6)
		checkDataSize(s, ch, bps)
	}

	edgeData := []uint64{0, 1, 88200, 67108819, 67108820, 67108821, math.MaxUint64 - 44, math.MaxUint64}
	for i := 0; i < 2048; i++ {
		var d uint64
		if i < len(edgeData) {
			d = edgeData[i]
		} else if i%2 == 0 {
			d = rng.nextUint64() % 70000000
		} else {
			d = rng.nextUint64()
		}
		got, gotErr := ComputeWAVFileSize(d)
		want, wantErr := computeWAVFileSizeModel(d)
		if wantErr == nil {
			if gotErr != nil || got != want || got.Bytes < 44 || got.Bytes > 67108864 {
				t.Fatalf("ComputeWAVFileSize(%d) = (%+v, %v), want (%+v, nil)", d, got, gotErr, want)
			}
		} else if !errors.Is(gotErr, wantErr) {
			t.Fatalf("ComputeWAVFileSize(%d) err = %v, want %v", d, gotErr, wantErr)
		}
	}

	// Quantization round-trip PBT using SplitMix64.
	for i := 0; i < 10000; i++ {
		raw := rng.nextUint64() % 2000001
		orig := (float64(raw) - 1000000.0) / 1000000.0
		pcmInt, clipped, err := SafeRoundSample(orig)
		if err != nil || clipped {
			t.Fatalf("SafeRoundSample(%v) failed: clipped=%v err=%v", orig, clipped, err)
		}
		rec := float64(PCM16ToF32(pcmInt))
		qErr := math.Abs(rec - orig)
		if qErr > 1.0/32767.0+1e-6 {
			t.Fatalf("quantization error %v exceeded limit for %v", qErr, orig)
		}
	}
}

func TestConcurrentPcmAudioAccessRace(t *testing.T) {
	format, err := NewPcmFormat(44100.0, 2, 16, 1.0)
	if err != nil {
		t.Fatal(err)
	}
	audio, err := FromFloat64Slice([]float64{0.0, 0.25, -0.25, 0.5, -0.5, 1.0, -1.0, 1.5}, format, 0.0)
	if err != nil {
		t.Fatal(err)
	}

	const workers = 16
	t.Run("workers", func(t *testing.T) {
		for w := 0; w < workers; w++ {
			id := w
			t.Run(fmt.Sprintf("worker_%d", id), func(t *testing.T) {
				t.Parallel()
				for iter := 0; iter < 50; iter++ {
					s := audio.Samples()
					s[0] = int16(id) // Mutate caller copy only.
					_ = audio.ToF32Slice()
					if _, err := audio.TimeAt(iter % audio.SampleCount()); err != nil {
						t.Fatalf("worker %d TimeAt failed: %v", id, err)
					}
					if _, err := audio.ToLittleEndianBytes(); err != nil {
						t.Fatalf("worker %d ToLittleEndianBytes failed: %v", id, err)
					}
					if _, err := ComputeDataSize(44100, 1, 2); err != nil {
						t.Fatalf("worker %d ComputeDataSize failed: %v", id, err)
					}
				}
			})
		}
	})
	if audio.Samples()[0] != 0 {
		t.Fatalf("concurrent mutation leaked into PcmAudio")
	}
}
