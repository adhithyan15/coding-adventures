// Package pcmaudio implements Pulse Code Modulation (PCM) audio containers,
// asymmetric 16-bit quantization/clamping, WAV size accounting, and secure
// RIFF/WAVE serialization and parsing (MUS01 Stage 5).
//
// # The Note-to-Sound Signal Chain
//
// PCM sits at the boundary between continuous/sampled real numbers and
// discrete machine integers:
//
//	typed note -> frequency -> oscillator -> sampler -> PCM audio -> DAC -> speaker
//
// An oscillator defines an ideal curve x(t) and a sampler evaluates it on a
// uniform time grid x[n] in [-1.0, 1.0]. PCM quantizes each measurement into a
// finite signed 16-bit two's-complement integer in [-32768, 32767].
//
// # Asymmetric Quantization & Clamping
//
// Two's-complement 16-bit integers span [-32768, 32767]: -32768 (-0x8000) has
// magnitude one greater than +32767 (+0x7FFF). Rather than overflowing +32768
// into -32768 (a catastrophic polarity flip heard as a loud click), quantization
// scales each half-axis up to its exact representable extreme and saturates
// any sample outside [-1.0, 1.0]:
//
//	x in [ 0.0, 1.0]  -> round(x * 32767)
//	x in [-1.0, 0.0)  -> round(x * 32768)
//	x >  1.0          ->  32767 (clipped)
//	x < -1.0          -> -32768 (clipped)
//
// # Zero-CVE Defensive Engineering
//
//   - CWE-400 (Resource Exhaustion): Hard upfront limits on sample rate
//     (192 kHz), duration (60 s), sample count (2^24 = 16,777,216), channels
//     (8), and WAV container size (64 MiB). The WAV parser verifies declared
//     chunk sizes against available slice bounds before allocating.
//   - CWE-190 (Integer Overflow): Checked arithmetic before every allocation,
//     frame-size product, and WAV offset calculation.
//   - CWE-369 (Division by Zero): Zero-value PcmFormat guards prevent division
//     by zero in duration, period, and WAV block-alignment arithmetic.
//   - CWE-20 (Input Validation): Non-finite floats (NaN, +/-Inf), malformed
//     RIFF headers, inconsistent byte rates, and truncated chunks fail closed
//     with explicit errors.Is-compatible *PcmError values.
package pcmaudio

import (
	"errors"
	"fmt"
	"math"
)

// Audio format defaults and defensive resource bounds (CWE-400).
const (
	// DefaultSampleRateHz is CD-quality audio sampling rate (44.1 kHz).
	DefaultSampleRateHz float64 = 44100.0

	// DefaultBitDepth is the standard integer PCM sample width in bits.
	DefaultBitDepth uint16 = 16

	// DefaultChannelCount is mono audio (1 channel).
	DefaultChannelCount uint16 = 1

	// DefaultFullScaleVoltage is the nominal DAC peak voltage (1.0 V).
	DefaultFullScaleVoltage float64 = 1.0

	// PCM16Min is the minimum signed 16-bit PCM sample (-32,768).
	PCM16Min int16 = -32768

	// PCM16Max is the maximum signed 16-bit PCM sample (+32,767).
	PCM16Max int16 = 32767

	// MaxSampleRateHz caps sampling rate at 192 kHz (CWE-400).
	MaxSampleRateHz float64 = 192000.0

	// MaxDurationSeconds caps in-memory buffer duration at 60 s (CWE-400).
	MaxDurationSeconds float64 = 60.0

	// MaxSamples caps a single buffer at 2^24 = 16,777,216 samples (CWE-400).
	MaxSamples int = 16777216

	// MaxChannels caps channel count at 8 (7.1 surround) (CWE-400).
	MaxChannels uint16 = 8

	// MaxWAVBytes caps RIFF/WAVE container size at 64 MiB (CWE-400).
	MaxWAVBytes int = 64 * 1024 * 1024

	// MinWAVHeaderSize is the canonical 44-byte RIFF/WAVE header length
	// (12-byte RIFF + 24-byte 'fmt ' + 8-byte 'data' chunk header).
	MinWAVHeaderSize int = 44

	// MaxWAVDataBytes is the maximum 'data' chunk payload bytes that fit inside
	// a canonical 64 MiB WAV file (MaxWAVBytes - MinWAVHeaderSize).
	MaxWAVDataBytes int = MaxWAVBytes - MinWAVHeaderSize

	// IntegerTolerance is the epsilon used to detect integer-valued rates.
	IntegerTolerance float64 = 1e-9

	// DenormalThreshold is the flush-to-zero (FTZ) threshold for DSP outputs.
	DenormalThreshold float64 = 1e-30
)

// Warrant error category sentinels matching pcm-audio.warrant.
var (
	// ErrInvalidParameter corresponds to Warrant PcmError.INVALID_PARAMETER.
	ErrInvalidParameter = errors.New("invalid parameter")

	// ErrMalformedWAV corresponds to Warrant PcmError.MALFORMED_WAV.
	ErrMalformedWAV = errors.New("malformed WAV data")

	// ErrOversizedChunk corresponds to Warrant PcmError.OVERSIZED_CHUNK.
	ErrOversizedChunk = errors.New("oversized chunk")
)

// Specific sentinel errors matching the Rust PcmError variants for errors.Is.
var (
	ErrNonFiniteSample           = errors.New("audio sample must be finite")
	ErrNonFiniteNumber           = errors.New("numeric parameter must be finite")
	ErrNegativeNumber            = errors.New("numeric parameter must be non-negative")
	ErrIntegerSampleRateRequired = errors.New("integer sample rate required for WAV")
	ErrSampleRateTooHigh         = errors.New("sample rate exceeds maximum")
	ErrDurationTooLong           = errors.New("duration exceeds maximum")
	ErrSampleCountTooLarge       = errors.New("sample count exceeds maximum")
	ErrOversizedWAV              = errors.New("WAV size exceeds maximum")
	ErrUnsupportedFormat         = errors.New("unsupported WAV format tag")
	ErrUnsupportedBitDepth       = errors.New("unsupported bit depth")
	ErrUnsupportedChannelCount   = errors.New("unsupported channel count")
	ErrIndexOutOfBounds          = errors.New("index out of bounds")
	ErrIntegerOverflow           = errors.New("integer overflow")
)

// PcmError is a structured error returned by all fallible operations in
// pcmaudio. It unwraps to both a specific sentinel (e.g. ErrSampleCountTooLarge)
// and a Warrant category sentinel (e.g. ErrOversizedChunk) so callers can use
// errors.Is at either level of granularity.
type PcmError struct {
	Kind    error
	Warrant error
	Detail  string
}

// Error formats the diagnostic message.
func (e *PcmError) Error() string {
	if e == nil {
		return ""
	}
	return e.Detail
}

// Unwrap exposes the specific and Warrant-level sentinel errors to errors.Is.
func (e *PcmError) Unwrap() []error {
	if e == nil {
		return nil
	}
	return []error{e.Kind, e.Warrant}
}

func newPcmError(kind error, warrant error, format string, args ...any) error {
	return &PcmError{
		Kind:    kind,
		Warrant: warrant,
		Detail:  fmt.Sprintf(format, args...),
	}
}

// PcmFormat describes the sample rate, channel count, bit depth, and nominal
// full-scale DAC voltage of a PCM audio buffer. Fields are unexported so that
// every constructed PcmFormat preserves positive, finite invariants.
type PcmFormat struct {
	sampleRateHz     float64
	channelCount     uint16
	bitDepth         uint16
	fullScaleVoltage float64
}

// PCMFormat is a type alias for cross-language API parity.
type PCMFormat = PcmFormat

// DefaultPcmFormat returns the canonical CD-quality format: 44,100 Hz, mono,
// 16-bit PCM, 1.0 V full scale.
func DefaultPcmFormat() PcmFormat {
	return PcmFormat{
		sampleRateHz:     DefaultSampleRateHz,
		channelCount:     DefaultChannelCount,
		bitDepth:         DefaultBitDepth,
		fullScaleVoltage: DefaultFullScaleVoltage,
	}
}

// NewPcmFormat constructs a validated PcmFormat, rejecting non-finite rates,
// non-positive rates/voltages, rates above MaxSampleRateHz, channel counts
// outside [1, MaxChannels], and bit depths other than 16 or 32.
func NewPcmFormat(
	sampleRateHz float64,
	channelCount uint16,
	bitDepth uint16,
	fullScaleVoltage float64,
) (PcmFormat, error) {
	if !isFinite64(sampleRateHz) {
		return PcmFormat{}, newPcmError(
			ErrNonFiniteNumber, ErrInvalidParameter,
			"parameter 'sample_rate_hz' must be finite, got %v", sampleRateHz,
		)
	}
	if sampleRateHz < DenormalThreshold {
		return PcmFormat{}, newPcmError(
			ErrInvalidParameter, ErrInvalidParameter,
			"invalid parameter 'sample_rate_hz': must be >= %g, got %v", DenormalThreshold, sampleRateHz,
		)
	}
	if sampleRateHz > MaxSampleRateHz {
		return PcmFormat{}, newPcmError(
			ErrSampleRateTooHigh, ErrInvalidParameter,
			"sample rate %v Hz exceeds maximum %v Hz", sampleRateHz, MaxSampleRateHz,
		)
	}

	if channelCount == 0 || channelCount > MaxChannels {
		return PcmFormat{}, newPcmError(
			ErrUnsupportedChannelCount, ErrInvalidParameter,
			"unsupported channel count: %d", channelCount,
		)
	}

	if bitDepth != 16 && bitDepth != 32 {
		return PcmFormat{}, newPcmError(
			ErrUnsupportedBitDepth, ErrInvalidParameter,
			"unsupported bit depth: %d", bitDepth,
		)
	}

	if !isFinite64(fullScaleVoltage) {
		return PcmFormat{}, newPcmError(
			ErrNonFiniteNumber, ErrInvalidParameter,
			"parameter 'full_scale_voltage' must be finite, got %v", fullScaleVoltage,
		)
	}
	if fullScaleVoltage < DenormalThreshold {
		return PcmFormat{}, newPcmError(
			ErrInvalidParameter, ErrInvalidParameter,
			"invalid parameter 'full_scale_voltage': must be >= %g, got %v", DenormalThreshold, fullScaleVoltage,
		)
	}

	return PcmFormat{
		sampleRateHz:     sampleRateHz,
		channelCount:     channelCount,
		bitDepth:         bitDepth,
		fullScaleVoltage: fullScaleVoltage,
	}, nil
}

// Mono16BitFormat constructs a validated 1-channel, 16-bit PcmFormat at 1.0 V
// full scale for the supplied sample rate.
func Mono16BitFormat(sampleRateHz float64) (PcmFormat, error) {
	return NewPcmFormat(sampleRateHz, 1, 16, DefaultFullScaleVoltage)
}

// validate ensures a caller-supplied PcmFormat (including a zero-value struct)
// satisfies all format invariants before any division or buffer sizing occurs.
func (f PcmFormat) validate() error {
	_, err := NewPcmFormat(f.sampleRateHz, f.channelCount, f.bitDepth, f.fullScaleVoltage)
	return err
}

// SampleRateHz returns the sampling rate in Hertz.
func (f PcmFormat) SampleRateHz() float64 { return f.sampleRateHz }

// ChannelCount returns the number of interleaved audio channels.
func (f PcmFormat) ChannelCount() uint16 { return f.channelCount }

// BitDepth returns the container sample bit depth (16 or 32).
func (f PcmFormat) BitDepth() uint16 { return f.bitDepth }

// FullScaleVoltage returns the nominal DAC full-scale voltage.
func (f PcmFormat) FullScaleVoltage() float64 { return f.fullScaleVoltage }

// MinimumInteger returns the minimum signed 16-bit integer amplitude (-32768).
func (f PcmFormat) MinimumInteger() int32 { return int32(PCM16Min) }

// MaximumInteger returns the maximum signed 16-bit integer amplitude (+32767).
func (f PcmFormat) MaximumInteger() int32 { return int32(PCM16Max) }

// SampleWidthBytes returns the byte width of one sample (bitDepth / 8).
func (f PcmFormat) SampleWidthBytes() int { return int(f.bitDepth / 8) }

// IntegerSampleRate returns the integer sample rate required by RIFF/WAVE
// headers, rejecting non-integer or sub-1.0 Hz rates with
// ErrIntegerSampleRateRequired.
func (f PcmFormat) IntegerSampleRate() (uint32, error) {
	if err := f.validate(); err != nil {
		return 0, err
	}
	rounded := math.Round(f.sampleRateHz)
	if rounded < 1.0 || math.Abs(f.sampleRateHz-rounded) > IntegerTolerance {
		return 0, newPcmError(
			ErrIntegerSampleRateRequired, ErrInvalidParameter,
			"sample_rate_hz must be an integer-valued rate for WAV output, got %v",
			f.sampleRateHz,
		)
	}
	return uint32(rounded), nil
}

func isFinite64(v float64) bool {
	return !math.IsNaN(v) && !math.IsInf(v, 0)
}
