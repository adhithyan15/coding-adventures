package pcmaudio

import (
	"encoding/binary"
	"math"
)

const (
	riffHeaderSize   = 12
	minFmtChunkSize  = 16
	wavFormatPCM     = uint16(1)
	wavFormatIEEEF32 = uint16(3)
)

// DataSize holds a validated uncompressed PCM 'data' chunk payload length in
// bytes (MUS01 Stage 5 / pcm-audio.warrant).
type DataSize struct {
	Bytes uint64
}

// WavFileSize holds a validated canonical RIFF/WAVE total container byte count
// (44 + data_size) (MUS01 Stage 5 / pcm-audio.warrant).
type WavFileSize struct {
	Bytes uint64
}

// WAVFileSize is an alias for WavFileSize.
type WAVFileSize = WavFileSize

// ComputeDataSize computes the checked WAV 'data' chunk payload size in bytes:
// sample_count * channels * bytes_per_sample.
//
// Enforces:
//   - CWE-20: channels in [1, MaxChannels] and bytesPerSample in {2, 4}.
//   - CWE-400: sampleCount <= MaxSamples (16,777,216) and payload <= MaxWAVBytes (64 MiB).
//   - CWE-190: overflow-checked uint64 multiplications throughout.
func ComputeDataSize(sampleCount uint64, channels uint16, bytesPerSample uint16) (DataSize, error) {
	if channels == 0 || channels > MaxChannels {
		return DataSize{}, newPcmError(
			ErrUnsupportedChannelCount, ErrInvalidParameter,
			"unsupported channel count: %d", channels,
		)
	}
	if bytesPerSample != 2 && bytesPerSample != 4 {
		return DataSize{}, newPcmError(
			ErrUnsupportedBitDepth, ErrInvalidParameter,
			"unsupported bit depth: %d", uint32(bytesPerSample)*8,
		)
	}
	if sampleCount > uint64(MaxSamples) {
		return DataSize{}, newPcmError(
			ErrSampleCountTooLarge, ErrOversizedChunk,
			"sample count %d exceeds maximum allowable %d", sampleCount, MaxSamples,
		)
	}

	// channels <= 8 and bytesPerSample <= 4, so perFrame is at most 32.
	perFrame := uint64(channels) * uint64(bytesPerSample)
	if sampleCount > math.MaxUint64/perFrame {
		return DataSize{}, newPcmError(
			ErrIntegerOverflow, ErrOversizedChunk,
			"integer overflow during WAV data size calculation",
		)
	}
	totalBytes := sampleCount * perFrame
	if totalBytes > uint64(MaxWAVBytes) {
		return DataSize{}, newPcmError(
			ErrOversizedWAV, ErrOversizedChunk,
			"WAV byte size %d exceeds maximum allowable %d", totalBytes, MaxWAVBytes,
		)
	}
	return DataSize{Bytes: totalBytes}, nil
}

// ComputeWAVFileSize computes the checked total RIFF/WAVE file size
// (44 + data_size) in bytes, enforcing checked uint64 addition (CWE-190) and
// capping total container size at MaxWAVBytes (CWE-400).
func ComputeWAVFileSize(dataSize uint64) (WavFileSize, error) {
	header := uint64(MinWAVHeaderSize)
	if dataSize > math.MaxUint64-header {
		return WavFileSize{}, newPcmError(
			ErrIntegerOverflow, ErrOversizedChunk,
			"integer overflow during WAV total file size calculation",
		)
	}
	totalBytes := dataSize + header
	if totalBytes > uint64(MaxWAVBytes) {
		return WavFileSize{}, newPcmError(
			ErrOversizedWAV, ErrOversizedChunk,
			"WAV byte size %d exceeds maximum allowable %d", totalBytes, MaxWAVBytes,
		)
	}
	return WavFileSize{Bytes: totalBytes}, nil
}

// ToWAVBytes serializes a validated PcmAudio buffer into a canonical 16-bit
// signed PCM RIFF/WAVE container.
func ToWAVBytes(audio PcmAudio) ([]byte, error) {
	if err := audio.format.validate(); err != nil {
		return nil, err
	}
	sampleRate, err := audio.format.IntegerSampleRate()
	if err != nil {
		return nil, err
	}

	channels := audio.format.ChannelCount()
	const bitDepth uint16 = 16
	const bytesPerSample uint16 = 2

	sampleCount := len(audio.samples)
	if sampleCount > MaxSamples {
		return nil, newPcmError(
			ErrSampleCountTooLarge, ErrOversizedChunk,
			"sample count %d exceeds maximum allowable %d", sampleCount, MaxSamples,
		)
	}
	if sampleCount > math.MaxInt/int(bytesPerSample) {
		return nil, newPcmError(
			ErrIntegerOverflow, ErrOversizedChunk,
			"integer overflow during WAV data length calculation",
		)
	}
	dataLen := sampleCount * int(bytesPerSample)

	wavSize, err := ComputeWAVFileSize(uint64(dataLen))
	if err != nil {
		return nil, err
	}
	totalLen := int(wavSize.Bytes)

	riffSize := uint32(totalLen - 8)
	blockAlign := uint32(channels) * uint32(bytesPerSample)
	byteRate := uint64(sampleRate) * uint64(blockAlign)
	if byteRate > math.MaxUint32 {
		return nil, newPcmError(
			ErrIntegerOverflow, ErrInvalidParameter,
			"integer overflow during byte rate calculation",
		)
	}

	out := make([]byte, 0, totalLen)

	// 1. RIFF header (12 bytes).
	out = append(out, "RIFF"...)
	out = binary.LittleEndian.AppendUint32(out, riffSize)
	out = append(out, "WAVE"...)

	// 2. 'fmt ' chunk (24 bytes).
	out = append(out, "fmt "...)
	out = binary.LittleEndian.AppendUint32(out, minFmtChunkSize)
	out = binary.LittleEndian.AppendUint16(out, wavFormatPCM)
	out = binary.LittleEndian.AppendUint16(out, channels)
	out = binary.LittleEndian.AppendUint32(out, sampleRate)
	out = binary.LittleEndian.AppendUint32(out, uint32(byteRate))
	out = binary.LittleEndian.AppendUint16(out, uint16(blockAlign))
	out = binary.LittleEndian.AppendUint16(out, bitDepth)

	// 3. 'data' chunk (8-byte header + little-endian int16 samples).
	out = append(out, "data"...)
	out = binary.LittleEndian.AppendUint32(out, uint32(dataLen))
	for _, s := range audio.samples {
		out = binary.LittleEndian.AppendUint16(out, uint16(s))
	}

	return out, nil
}

// FromWAVBytes parses raw RIFF/WAVE bytes into a PcmAudio container, supporting
// 16-bit signed integer PCM (format 1) and 32-bit IEEE float PCM (format 3).
//
// Security invariants:
//   - Rejects inputs larger than MaxWAVBytes before parsing (CWE-400).
//   - Verifies declared chunk lengths fit physically within the input slice
//     before slicing or allocating sample buffers (CWE-400 / CWE-125).
//   - Checks block alignment, byte rate, channel count, and sample rate
//     bounds with zero-divisor protection (CWE-20 / CWE-369).
func FromWAVBytes(data []byte) (PcmAudio, error) {
	if len(data) > MaxWAVBytes {
		return PcmAudio{}, newPcmError(
			ErrOversizedWAV, ErrOversizedChunk,
			"WAV byte size %d exceeds maximum allowable %d", len(data), MaxWAVBytes,
		)
	}
	if len(data) < MinWAVHeaderSize {
		return PcmAudio{}, newPcmError(
			ErrMalformedWAV, ErrMalformedWAV,
			"malformed WAV data: input length %d is less than minimum WAV header size %d",
			len(data), MinWAVHeaderSize,
		)
	}

	if string(data[0:4]) != "RIFF" {
		return PcmAudio{}, newPcmError(
			ErrMalformedWAV, ErrMalformedWAV,
			"malformed WAV data: missing 'RIFF' chunk header",
		)
	}
	if string(data[8:12]) != "WAVE" {
		return PcmAudio{}, newPcmError(
			ErrMalformedWAV, ErrMalformedWAV,
			"malformed WAV data: missing 'WAVE' format marker",
		)
	}

	declaredRiffSize := binary.LittleEndian.Uint32(data[4:8])
	if declaredRiffSize < uint32(MinWAVHeaderSize-8) {
		return PcmAudio{}, newPcmError(
			ErrMalformedWAV, ErrMalformedWAV,
			"malformed WAV data: RIFF chunk size too small",
		)
	}
	riffEnd64 := uint64(declaredRiffSize) + 8
	if riffEnd64 > uint64(len(data)) {
		return PcmAudio{}, newPcmError(
			ErrMalformedWAV, ErrMalformedWAV,
			"malformed WAV data: RIFF chunk size %d exceeds input length %d",
			declaredRiffSize, len(data),
		)
	}
	riffEnd := int(riffEnd64)

	offset := riffHeaderSize
	fmtParsed := false
	var audioFormat uint16
	var channels uint16
	var sampleRate uint32
	var blockAlign uint16
	var bitsPerSample uint16

	for offset <= riffEnd && riffEnd-offset >= 8 {
		chunkID := data[offset : offset+4]
		chunkSize := uint64(binary.LittleEndian.Uint32(data[offset+4 : offset+8]))

		chunkDataStart := uint64(offset) + 8
		if chunkSize > uint64(riffEnd)-chunkDataStart {
			return PcmAudio{}, newPcmError(
				ErrMalformedWAV, ErrMalformedWAV,
				"malformed WAV data: chunk %q declared size %d exceeds available buffer",
				formatChunkID(chunkID), chunkSize,
			)
		}
		chunkDataEnd := int(chunkDataStart + chunkSize)
		chunkPayload := data[int(chunkDataStart):chunkDataEnd]

		switch string(chunkID) {
		case "fmt ":
			if fmtParsed {
				return PcmAudio{}, newPcmError(
					ErrMalformedWAV, ErrMalformedWAV,
					"malformed WAV data: duplicate fmt chunk",
				)
			}
			if chunkSize < minFmtChunkSize {
				return PcmAudio{}, newPcmError(
					ErrMalformedWAV, ErrMalformedWAV,
					"malformed WAV data: fmt chunk too small",
				)
			}

			audioFormat = binary.LittleEndian.Uint16(chunkPayload[0:2])
			channels = binary.LittleEndian.Uint16(chunkPayload[2:4])
			sampleRate = binary.LittleEndian.Uint32(chunkPayload[4:8])
			byteRate := binary.LittleEndian.Uint32(chunkPayload[8:12])
			blockAlign = binary.LittleEndian.Uint16(chunkPayload[12:14])
			bitsPerSample = binary.LittleEndian.Uint16(chunkPayload[14:16])

			if audioFormat != wavFormatPCM && audioFormat != wavFormatIEEEF32 {
				return PcmAudio{}, newPcmError(
					ErrUnsupportedFormat, ErrMalformedWAV,
					"unsupported WAV audio format tag 0x%04X", audioFormat,
				)
			}
			if channels == 0 || channels > MaxChannels {
				return PcmAudio{}, newPcmError(
					ErrUnsupportedChannelCount, ErrInvalidParameter,
					"unsupported channel count: %d", channels,
				)
			}
			if sampleRate == 0 || float64(sampleRate) > MaxSampleRateHz {
				return PcmAudio{}, newPcmError(
					ErrSampleRateTooHigh, ErrInvalidParameter,
					"sample rate %v Hz exceeds maximum %v Hz", float64(sampleRate), MaxSampleRateHz,
				)
			}
			if audioFormat == wavFormatPCM && bitsPerSample != 16 {
				return PcmAudio{}, newPcmError(
					ErrUnsupportedBitDepth, ErrInvalidParameter,
					"unsupported bit depth: %d", bitsPerSample,
				)
			}
			if audioFormat == wavFormatIEEEF32 && bitsPerSample != 32 {
				return PcmAudio{}, newPcmError(
					ErrUnsupportedBitDepth, ErrInvalidParameter,
					"unsupported bit depth: %d", bitsPerSample,
				)
			}

			expectedBlockAlign := channels * (bitsPerSample / 8)
			if blockAlign != expectedBlockAlign {
				return PcmAudio{}, newPcmError(
					ErrMalformedWAV, ErrMalformedWAV,
					"malformed WAV data: inconsistent block align: declared %d, expected %d",
					blockAlign, expectedBlockAlign,
				)
			}

			expectedByteRate := uint64(sampleRate) * uint64(expectedBlockAlign)
			if uint64(byteRate) != expectedByteRate {
				return PcmAudio{}, newPcmError(
					ErrMalformedWAV, ErrMalformedWAV,
					"malformed WAV data: inconsistent byte rate: declared %d, expected %d",
					byteRate, expectedByteRate,
				)
			}

			fmtParsed = true

		case "data":
			if !fmtParsed {
				return PcmAudio{}, newPcmError(
					ErrMalformedWAV, ErrMalformedWAV,
					"malformed WAV data: data chunk encountered before fmt chunk",
				)
			}
			if blockAlign == 0 || chunkSize%uint64(blockAlign) != 0 {
				return PcmAudio{}, newPcmError(
					ErrMalformedWAV, ErrMalformedWAV,
					"malformed WAV data: data chunk size is not an integer multiple of block align",
				)
			}

			bytesPerSampleVal := uint64(bitsPerSample / 8)
			sampleCount := chunkSize / bytesPerSampleVal
			if sampleCount > uint64(MaxSamples) {
				return PcmAudio{}, newPcmError(
					ErrSampleCountTooLarge, ErrOversizedChunk,
					"sample count %d exceeds maximum allowable %d", sampleCount, MaxSamples,
				)
			}

			format, err := NewPcmFormat(float64(sampleRate), channels, 16, DefaultFullScaleVoltage)
			if err != nil {
				return PcmAudio{}, err
			}

			n := int(sampleCount)
			if audioFormat == wavFormatPCM {
				samples := make([]int16, n)
				for i := 0; i < n; i++ {
					samples[i] = int16(binary.LittleEndian.Uint16(chunkPayload[i*2 : i*2+2]))
				}
				return FromInt16(samples, format, 0.0)
			}

			// 32-bit IEEE float PCM -> quantize to 16-bit PCM.
			samples := make([]int16, n)
			clippedCount := 0
			for i := 0; i < n; i++ {
				bits := binary.LittleEndian.Uint32(chunkPayload[i*4 : i*4+4])
				floatVal := math.Float32frombits(bits)
				pcm, clipped, err := SafeRoundSampleF32(floatVal)
				if err != nil {
					return PcmAudio{}, err
				}
				samples[i] = pcm
				if clipped {
					clippedCount++
				}
			}
			audio, err := FromInt16(samples, format, 0.0)
			if err != nil {
				return PcmAudio{}, err
			}
			audio.clippedSampleCount = clippedCount
			return audio, nil
		}

		// RIFF chunks are padded to 2-byte word boundaries (CWE-835: strict forward step).
		pad := chunkSize % 2
		nextOffset := uint64(chunkDataEnd) + pad
		if nextOffset <= uint64(offset) || nextOffset > uint64(math.MaxInt) {
			return PcmAudio{}, newPcmError(
				ErrIntegerOverflow, ErrMalformedWAV,
				"integer overflow during next chunk offset calculation",
			)
		}
		offset = int(nextOffset)
	}

	return PcmAudio{}, newPcmError(
		ErrMalformedWAV, ErrMalformedWAV,
		"malformed WAV data: missing 'data' chunk in WAV file",
	)
}

func formatChunkID(id []byte) string {
	var buf [4]byte
	for i := 0; i < 4 && i < len(id); i++ {
		b := id[i]
		if b >= 0x20 && b <= 0x7e {
			buf[i] = b
		} else {
			buf[i] = '?'
		}
	}
	return string(buf[:])
}
