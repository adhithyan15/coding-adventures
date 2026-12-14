package pcmaudio

import (
	"bytes"
	"encoding/binary"
	"errors"
	"fmt"
	"math"
	"testing"
)

func TestWAVRoundTripMono16Bit(t *testing.T) {
	const sr = 44100.0
	const n = 2205
	samples := make([]float64, n)
	for i := 0; i < n; i++ {
		samples[i] = math.Sin(2.0 * math.Pi * 440.0 * float64(i) / sr)
	}

	audio, err := EncodeSampleBuffer(samples, sr, 0.0)
	if err != nil {
		t.Fatal(err)
	}
	wavBytes, err := audio.ToWAVBytes()
	if err != nil {
		t.Fatal(err)
	}
	if len(wavBytes) != 44+n*2 {
		t.Fatalf("len(wavBytes) = %d, want %d", len(wavBytes), 44+n*2)
	}

	decoded, err := FromWAVBytes(wavBytes)
	if err != nil {
		t.Fatal(err)
	}
	if decoded.SampleCount() != n || decoded.Format().SampleRateHz() != sr || decoded.Format().ChannelCount() != 1 {
		t.Fatalf("decoded metadata mismatch: count=%d fmt=%+v", decoded.SampleCount(), decoded.Format())
	}
	origSamples := audio.Samples()
	decSamples := decoded.Samples()
	for i := range origSamples {
		if origSamples[i] != decSamples[i] {
			t.Fatalf("sample[%d] mismatch: got %d, want %d", i, decSamples[i], origSamples[i])
		}
	}
}

func TestWAVRoundTripStereo16Bit(t *testing.T) {
	format, err := NewPcmFormat(48000.0, 2, 16, 1.0)
	if err != nil {
		t.Fatal(err)
	}
	stereo := make([]int16, 0, 200)
	for i := 0; i < 100; i++ {
		v := int16(i * 100)
		stereo = append(stereo, v, -v)
	}

	audio, err := FromInt16(stereo, format, 0.0)
	if err != nil {
		t.Fatal(err)
	}
	wavBytes, err := ToWAVBytes(audio)
	if err != nil {
		t.Fatal(err)
	}
	decoded, err := FromWAVBytes(wavBytes)
	if err != nil {
		t.Fatal(err)
	}
	if decoded.SampleCount() != 200 || decoded.Format().ChannelCount() != 2 || decoded.Format().SampleRateHz() != 48000.0 {
		t.Fatalf("decoded stereo metadata mismatch")
	}
	decSamples := decoded.Samples()
	for i := range stereo {
		if decSamples[i] != stereo[i] {
			t.Fatalf("stereo[%d] = %d, want %d", i, decSamples[i], stereo[i])
		}
	}
}

func TestIEEEFloatWAVParsing(t *testing.T) {
	floatSamples := []float32{0.0, 0.5, -0.5, 1.5} // 1.5 triggers clipping count
	dataLen := uint32(len(floatSamples) * 4)
	totalLen := 44 + dataLen
	riffSize := totalLen - 8

	var wav []byte
	wav = append(wav, "RIFF"...)
	wav = binary.LittleEndian.AppendUint32(wav, riffSize)
	wav = append(wav, "WAVE"...)
	wav = append(wav, "fmt "...)
	wav = binary.LittleEndian.AppendUint32(wav, 16)
	wav = binary.LittleEndian.AppendUint16(wav, wavFormatIEEEF32)
	wav = binary.LittleEndian.AppendUint16(wav, 1)
	wav = binary.LittleEndian.AppendUint32(wav, 48000)
	wav = binary.LittleEndian.AppendUint32(wav, 48000*4)
	wav = binary.LittleEndian.AppendUint16(wav, 4)
	wav = binary.LittleEndian.AppendUint16(wav, 32)
	wav = append(wav, "data"...)
	wav = binary.LittleEndian.AppendUint32(wav, dataLen)
	for _, s := range floatSamples {
		wav = binary.LittleEndian.AppendUint32(wav, math.Float32bits(s))
	}

	audio, err := FromWAVBytes(wav)
	if err != nil {
		t.Fatalf("FromWAVBytes IEEE float failed: %v", err)
	}
	if audio.SampleCount() != 4 || audio.ClippedSampleCount() != 1 {
		t.Fatalf("unexpected sample/clipped count: %d, %d", audio.SampleCount(), audio.ClippedSampleCount())
	}
	got := audio.Samples()
	want := []int16{0, 16384, -16384, 32767}
	for i := range want {
		if got[i] != want[i] {
			t.Fatalf("float wav sample[%d] = %d, want %d", i, got[i], want[i])
		}
	}
}

func TestWAVUnknownChunksAndPadding(t *testing.T) {
	audio, err := FromInt16([]int16{10, -20}, DefaultPcmFormat(), 0.0)
	if err != nil {
		t.Fatal(err)
	}
	base, err := audio.ToWAVBytes()
	if err != nil {
		t.Fatal(err)
	}
	// Splice an odd-sized 'JUNK' chunk (3 bytes + 1 pad byte) between 'fmt ' (ends at 36) and 'data'.
	var withJunk []byte
	withJunk = append(withJunk, base[:36]...)
	withJunk = append(withJunk, "JUNK"...)
	withJunk = binary.LittleEndian.AppendUint32(withJunk, 3)
	withJunk = append(withJunk, 'a', 'b', 'c', 0x00)
	withJunk = append(withJunk, base[36:]...)
	binary.LittleEndian.PutUint32(withJunk[4:8], uint32(len(withJunk)-8))

	decoded, err := FromWAVBytes(withJunk)
	if err != nil {
		t.Fatalf("failed with odd-sized JUNK chunk: %v", err)
	}
	if decoded.Samples()[0] != 10 || decoded.Samples()[1] != -20 {
		t.Fatalf("unexpected samples after JUNK chunk: %v", decoded.Samples())
	}
}

func TestHostileWAVInputs(t *testing.T) {
	// Empty & truncated.
	for _, buf := range [][]byte{nil, {}, make([]byte, 40)} {
		if _, err := FromWAVBytes(buf); !errors.Is(err, ErrMalformedWAV) {
			t.Fatalf("expected ErrMalformedWAV for len %d, got %v", len(buf), err)
		}
	}

	// Oversized input slice (CWE-400).
	oversized := make([]byte, MaxWAVBytes+1)
	if _, err := FromWAVBytes(oversized); !errors.Is(err, ErrOversizedWAV) || !errors.Is(err, ErrOversizedChunk) {
		t.Fatalf("expected ErrOversizedWAV, got %v", err)
	}

	baseAudio, _ := FromInt16(make([]int16, 10), DefaultPcmFormat(), 0.0)
	valid, _ := baseAudio.ToWAVBytes()

	// Corrupt RIFF / WAVE magic / RIFF size.
	badRiff := bytes.Clone(valid)
	badRiff[0] = 'X'
	if _, err := FromWAVBytes(badRiff); !errors.Is(err, ErrMalformedWAV) {
		t.Fatalf("expected ErrMalformedWAV on bad RIFF, got %v", err)
	}
	badWave := bytes.Clone(valid)
	badWave[8] = 'X'
	if _, err := FromWAVBytes(badWave); !errors.Is(err, ErrMalformedWAV) {
		t.Fatalf("expected ErrMalformedWAV on bad WAVE, got %v", err)
	}
	smallRiffSize := bytes.Clone(valid)
	binary.LittleEndian.PutUint32(smallRiffSize[4:8], 2)
	if _, err := FromWAVBytes(smallRiffSize); !errors.Is(err, ErrMalformedWAV) {
		t.Fatalf("expected ErrMalformedWAV on small RIFF size, got %v", err)
	}

	// CWE-400 allocation bomb: 4 GB declared data chunk inside 44-byte slice.
	bomb := make([]byte, 44)
	copy(bomb[0:4], "RIFF")
	binary.LittleEndian.PutUint32(bomb[4:8], 0xFFFFFFFF)
	copy(bomb[8:12], "WAVE")
	copy(bomb[12:16], "fmt ")
	binary.LittleEndian.PutUint32(bomb[16:20], 16)
	binary.LittleEndian.PutUint16(bomb[20:22], 1)
	binary.LittleEndian.PutUint16(bomb[22:24], 1)
	binary.LittleEndian.PutUint32(bomb[24:28], 44100)
	binary.LittleEndian.PutUint32(bomb[28:32], 44100*2)
	binary.LittleEndian.PutUint16(bomb[32:34], 2)
	binary.LittleEndian.PutUint16(bomb[34:36], 16)
	copy(bomb[36:40], "\x00\xFFda") // also tests non-ASCII formatChunkID
	binary.LittleEndian.PutUint32(bomb[40:44], 0xFFFFFFFF)
	if _, err := FromWAVBytes(bomb); !errors.Is(err, ErrMalformedWAV) {
		t.Fatalf("expected ErrMalformedWAV on 4GB bomb, got %v", err)
	}

	// Unsupported format tag.
	badFmtTag := bytes.Clone(valid)
	binary.LittleEndian.PutUint16(badFmtTag[20:22], 2)
	if _, err := FromWAVBytes(badFmtTag); !errors.Is(err, ErrUnsupportedFormat) {
		t.Fatalf("expected ErrUnsupportedFormat, got %v", err)
	}

	// Unsupported channel count (0 and 9).
	badCh := bytes.Clone(valid)
	binary.LittleEndian.PutUint16(badCh[22:24], 0)
	if _, err := FromWAVBytes(badCh); !errors.Is(err, ErrUnsupportedChannelCount) {
		t.Fatalf("expected ErrUnsupportedChannelCount, got %v", err)
	}

	// Sample rate 0 and > MaxSampleRateHz.
	badSR := bytes.Clone(valid)
	binary.LittleEndian.PutUint32(badSR[24:28], 0)
	if _, err := FromWAVBytes(badSR); !errors.Is(err, ErrSampleRateTooHigh) {
		t.Fatalf("expected ErrSampleRateTooHigh for 0 Hz, got %v", err)
	}

	// Unsupported bit depth (24-bit PCM, 16-bit IEEE float).
	badBitsPCM := bytes.Clone(valid)
	binary.LittleEndian.PutUint16(badBitsPCM[34:36], 24)
	if _, err := FromWAVBytes(badBitsPCM); !errors.Is(err, ErrUnsupportedBitDepth) {
		t.Fatalf("expected ErrUnsupportedBitDepth for 24-bit PCM, got %v", err)
	}
	badBitsF32 := bytes.Clone(valid)
	binary.LittleEndian.PutUint16(badBitsF32[20:22], 3)
	binary.LittleEndian.PutUint16(badBitsF32[34:36], 16)
	if _, err := FromWAVBytes(badBitsF32); !errors.Is(err, ErrUnsupportedBitDepth) {
		t.Fatalf("expected ErrUnsupportedBitDepth for 16-bit IEEE float, got %v", err)
	}

	// Inconsistent block align & byte rate.
	badAlign := bytes.Clone(valid)
	binary.LittleEndian.PutUint16(badAlign[32:34], 4)
	if _, err := FromWAVBytes(badAlign); !errors.Is(err, ErrMalformedWAV) {
		t.Fatalf("expected ErrMalformedWAV for bad block align, got %v", err)
	}
	badByteRate := bytes.Clone(valid)
	binary.LittleEndian.PutUint32(badByteRate[28:32], 12345)
	if _, err := FromWAVBytes(badByteRate); !errors.Is(err, ErrMalformedWAV) {
		t.Fatalf("expected ErrMalformedWAV for bad byte rate, got %v", err)
	}

	// fmt chunk too small (< 16).
	smallFmt := make([]byte, 44)
	copy(smallFmt[0:4], "RIFF")
	binary.LittleEndian.PutUint32(smallFmt[4:8], 36)
	copy(smallFmt[8:12], "WAVE")
	copy(smallFmt[12:16], "fmt ")
	binary.LittleEndian.PutUint32(smallFmt[16:20], 8)
	if _, err := FromWAVBytes(smallFmt); !errors.Is(err, ErrMalformedWAV) {
		t.Fatalf("expected ErrMalformedWAV for small fmt chunk, got %v", err)
	}

	// data chunk before fmt chunk.
	dataFirst := make([]byte, 44)
	copy(dataFirst[0:4], "RIFF")
	binary.LittleEndian.PutUint32(dataFirst[4:8], 36)
	copy(dataFirst[8:12], "WAVE")
	copy(dataFirst[12:16], "data")
	binary.LittleEndian.PutUint32(dataFirst[16:20], 0)
	if _, err := FromWAVBytes(dataFirst); !errors.Is(err, ErrMalformedWAV) {
		t.Fatalf("expected ErrMalformedWAV for data before fmt, got %v", err)
	}

	// Incomplete sample block (odd byte in 16-bit data chunk).
	oddData := bytes.Clone(valid)
	oddData = append(oddData, 0x42)
	binary.LittleEndian.PutUint32(oddData[40:44], 21)
	if _, err := FromWAVBytes(oddData); !errors.Is(err, ErrMalformedWAV) {
		t.Fatalf("expected ErrMalformedWAV for incomplete sample block, got %v", err)
	}

	// Missing data chunk (only fmt + JUNK).
	noData := bytes.Clone(valid[:36])
	noData = append(noData, "JUNK"...)
	noData = binary.LittleEndian.AppendUint32(noData, 0)
	binary.LittleEndian.PutUint32(noData[4:8], uint32(len(noData)-8))
	if _, err := FromWAVBytes(noData); !errors.Is(err, ErrMalformedWAV) {
		t.Fatalf("expected ErrMalformedWAV for missing data chunk, got %v", err)
	}

	// NaN inside 32-bit IEEE float WAV data chunk.
	nanWav := make([]byte, 48)
	copy(nanWav[0:4], "RIFF")
	binary.LittleEndian.PutUint32(nanWav[4:8], 40)
	copy(nanWav[8:12], "WAVE")
	copy(nanWav[12:16], "fmt ")
	binary.LittleEndian.PutUint32(nanWav[16:20], 16)
	binary.LittleEndian.PutUint16(nanWav[20:22], wavFormatIEEEF32)
	binary.LittleEndian.PutUint16(nanWav[22:24], 1)
	binary.LittleEndian.PutUint32(nanWav[24:28], 48000)
	binary.LittleEndian.PutUint32(nanWav[28:32], 48000*4)
	binary.LittleEndian.PutUint16(nanWav[32:34], 4)
	binary.LittleEndian.PutUint16(nanWav[34:36], 32)
	copy(nanWav[36:40], "data")
	binary.LittleEndian.PutUint32(nanWav[40:44], 4)
	binary.LittleEndian.PutUint32(nanWav[44:48], math.Float32bits(float32(math.NaN())))
	if _, err := FromWAVBytes(nanWav); !errors.Is(err, ErrNonFiniteSample) {
		t.Fatalf("expected ErrNonFiniteSample for NaN in float WAV, got %v", err)
	}

	// Duration > MaxDurationSeconds inside WAV (61 samples at 1 Hz = 61 s > 60 s).
	longWav := make([]byte, 44+61*2)
	copy(longWav[0:4], "RIFF")
	binary.LittleEndian.PutUint32(longWav[4:8], uint32(len(longWav)-8))
	copy(longWav[8:12], "WAVE")
	copy(longWav[12:16], "fmt ")
	binary.LittleEndian.PutUint32(longWav[16:20], 16)
	binary.LittleEndian.PutUint16(longWav[20:22], wavFormatPCM)
	binary.LittleEndian.PutUint16(longWav[22:24], 1)
	binary.LittleEndian.PutUint32(longWav[24:28], 1)
	binary.LittleEndian.PutUint32(longWav[28:32], 2)
	binary.LittleEndian.PutUint16(longWav[32:34], 2)
	binary.LittleEndian.PutUint16(longWav[34:36], 16)
	copy(longWav[36:40], "data")
	binary.LittleEndian.PutUint32(longWav[40:44], 61*2)
	if _, err := FromWAVBytes(longWav); !errors.Is(err, ErrDurationTooLong) {
		t.Fatalf("expected ErrDurationTooLong for 61s WAV, got %v", err)
	}
}

func TestWAVAuditRegressions(t *testing.T) {
	baseAudio, err := FromInt16([]int16{10, -20}, DefaultPcmFormat(), 0.0)
	if err != nil {
		t.Fatal(err)
	}
	valid, err := baseAudio.ToWAVBytes()
	if err != nil {
		t.Fatal(err)
	}

	// 1. Duplicate "fmt " chunk must be rejected (even if identical or overwriting).
	dupFmt := make([]byte, 0, len(valid)+24)
	dupFmt = append(dupFmt, valid[:36]...)
	dupFmt = append(dupFmt, valid[12:36]...)
	dupFmt = append(dupFmt, valid[36:]...)
	binary.LittleEndian.PutUint32(dupFmt[4:8], uint32(len(dupFmt)-8))
	if _, err := FromWAVBytes(dupFmt); !errors.Is(err, ErrMalformedWAV) {
		t.Fatalf("expected ErrMalformedWAV for duplicate fmt chunk, got %v", err)
	}

	// 2. PoC: riffSize = 4 on a 48-byte buffer containing valid fmt+data must fail closed.
	smallRiffOn48 := bytes.Clone(valid) // valid is 48 bytes (44 + 2*2)
	binary.LittleEndian.PutUint32(smallRiffOn48[4:8], 4)
	if _, err := FromWAVBytes(smallRiffOn48); !errors.Is(err, ErrMalformedWAV) {
		t.Fatalf("expected ErrMalformedWAV for riffSize=4 on 48-byte WAV, got %v", err)
	}

	// 3. Declared RIFF size larger than input slice must fail closed.
	overRiff := bytes.Clone(valid)
	binary.LittleEndian.PutUint32(overRiff[4:8], uint32(len(overRiff)))
	if _, err := FromWAVBytes(overRiff); !errors.Is(err, ErrMalformedWAV) {
		t.Fatalf("expected ErrMalformedWAV when declaredRiffSize+8 > len(data), got %v", err)
	}

	// 4. Subchunk scanning must stop at riffEnd even when valid "data" exists past riffEnd.
	trailingData := make([]byte, 0, len(valid)+8)
	trailingData = append(trailingData, valid[:36]...)
	trailingData = append(trailingData, "JUNK"...)
	trailingData = binary.LittleEndian.AppendUint32(trailingData, 0)
	trailingData = append(trailingData, valid[36:]...)
	// Set riffEnd = 44 (covers fmt + empty JUNK, excludes trailing data chunk).
	binary.LittleEndian.PutUint32(trailingData[4:8], 36)
	if _, err := FromWAVBytes(trailingData); !errors.Is(err, ErrMalformedWAV) {
		t.Fatalf("expected ErrMalformedWAV when data chunk lies past riffEnd, got %v", err)
	}

	// 5. Subchunk whose declared size crosses riffEnd (even inside len(data)) must fail.
	crossRiff := bytes.Clone(trailingData)
	binary.LittleEndian.PutUint32(crossRiff[4:8], 40) // riffEnd = 48
	binary.LittleEndian.PutUint32(crossRiff[40:44], 12)
	if _, err := FromWAVBytes(crossRiff); !errors.Is(err, ErrMalformedWAV) {
		t.Fatalf("expected ErrMalformedWAV when subchunk crosses riffEnd, got %v", err)
	}
}

func TestPBTSplitMix64WAVRoundTrips(t *testing.T) {
	rng := &splitMix64{state: 0x2026111501020304}
	rates := []float64{22050.0, 44100.0, 48000.0, 96000.0}

	for iter := 0; iter < 100; iter++ {
		sr := rates[rng.nextUint64()%4]
		ch := uint16(rng.nextUint64()%2 + 1)
		format, err := NewPcmFormat(sr, ch, 16, 1.0)
		if err != nil {
			t.Fatal(err)
		}
		count := int(rng.nextUint64()%200+1) * int(ch)
		samples := make([]int16, count)
		for i := 0; i < count; i++ {
			samples[i] = int16(int32(rng.nextUint64()%65536) - 32768)
		}

		audio, err := FromInt16(samples, format, 0.0)
		if err != nil {
			t.Fatal(err)
		}
		wavBytes, err := ToWAVBytes(audio)
		if err != nil {
			t.Fatal(err)
		}
		decoded, err := FromWAVBytes(wavBytes)
		if err != nil {
			t.Fatal(err)
		}
		if decoded.SampleCount() != count || decoded.Format().ChannelCount() != ch || decoded.Format().SampleRateHz() != sr {
			t.Fatalf("iter %d metadata mismatch", iter)
		}
		decSamples := decoded.Samples()
		for i := range samples {
			if decSamples[i] != samples[i] {
				t.Fatalf("iter %d sample[%d] mismatch", iter, i)
			}
		}
	}
}

func TestConcurrentWAVRoundTripRace(t *testing.T) {
	audio, err := EncodeSampleBuffer([]float64{0.0, 0.25, -0.5, 0.75}, 44100.0, 0.0)
	if err != nil {
		t.Fatal(err)
	}
	wavBytes, err := audio.ToWAVBytes()
	if err != nil {
		t.Fatal(err)
	}

	const workers = 16
	t.Run("workers", func(t *testing.T) {
		for w := 0; w < workers; w++ {
			id := w
			t.Run(fmt.Sprintf("worker_%d", id), func(t *testing.T) {
				t.Parallel()
				for i := 0; i < 25; i++ {
					encoded, err := audio.ToWAVBytes()
					if err != nil || !bytes.Equal(encoded, wavBytes) {
						t.Fatalf("worker %d ToWAVBytes mismatch: %v", id, err)
					}
					decoded, err := FromWAVBytes(encoded)
					if err != nil || decoded.SampleCount() != 4 {
						t.Fatalf("worker %d FromWAVBytes failed: %v", id, err)
					}
				}
			})
		}
	})
}
