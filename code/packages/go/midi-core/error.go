// Package midicore provides pure, deterministic, zero-unsafe, zero-dependency
// primitives for MIDI 1.0 Channel Voice / SysEx / Meta messages, MIDI
// Polyphonic Expression (MPE), Standard MIDI Files (SMF Type 0 / 1 / 2), and
// exact integer tempo-map timing conversions (DAW03).
//
// # Security & Zero-CVE Guarantees
//
// Every public entry point enforces fail-closed boundaries:
//   - CWE-400 (Allocation Bombs): Upfront capacity caps on total SMF size
//     (MaxMIDIBytes = 16 MiB), track count (MaxTracks = 128), total events
//     (MaxEvents = 500,000), SysEx payload (MaxSysExBytes = 64 KiB), Meta
//     payload (MaxMetaBytes = 64 KiB), and tempo entries (MaxTempoChanges =
//     65,536). Chunk sizes are validated against remaining slice length before
//     any allocation.
//   - CWE-835 / CWE-674 (Infinite Loops / Unbounded Recursion): Strictly
//     iterative parsers with monotonic cursor advancement and a bounded 4-byte
//     VLQ loop (MaxVLQBytes = 4). Zero recursion and zero regular expressions
//     (CWE-1333).
//   - CWE-190 / CWE-369 (Overflow / Divide-by-Zero): Checked 64-bit and
//     128-bit integer arithmetic across VLQ, tick accumulation, and tempo-map
//     tick <-> microsecond <-> audio-sample conversions.
//   - CWE-20 / CWE-125 (Input Validation / OOB Read): Running status is
//     cleared on SysEx and Meta events, missing initial status bytes are
//     rejected, and non-finite (NaN/Inf) floating-point parameters fail closed.
package midicore

import (
	"fmt"
	"math"
)

// Resource, domain, and framing constants matching DAW03 and midi-core.warrant.
const (
	// MaxMIDIBytes is the maximum Standard MIDI File byte size accepted or emitted (16 MiB, CWE-400).
	MaxMIDIBytes = 16 * 1024 * 1024

	// MaxTracks is the maximum number of MTrk chunks in an SMF container (CWE-400).
	MaxTracks = 128

	// MaxEvents is the maximum total MIDI/SysEx/Meta events parsed or encoded across all tracks (CWE-400 / CWE-835).
	MaxEvents = 500_000

	// MaxSysExBytes is the maximum payload byte length of a single SysEx event (64 KiB, CWE-400).
	MaxSysExBytes = 65_536

	// MaxMetaBytes is the maximum payload byte length of a single Meta event (64 KiB, CWE-400).
	MaxMetaBytes = 65_536

	// MaxTempoChanges is the maximum SetTempo changes tracked in a TempoMap (CWE-400).
	MaxTempoChanges = 65_536

	// MaxVLQBytes is the maximum byte length of a MIDI Variable-Length Quantity (4 bytes, CWE-835).
	MaxVLQBytes = 4

	// MaxVLQValue is the maximum 28-bit unsigned value representable as a 4-byte MIDI VLQ (0x0FFF_FFFF).
	MaxVLQValue uint32 = 0x0FFF_FFFF

	// MinPPQN is the minimum positive PPQN (ticks per quarter note) timing resolution (CWE-369).
	MinPPQN uint16 = 1

	// MaxPPQN is the maximum positive PPQN timing resolution (15-bit SMF division field).
	MaxPPQN uint16 = 32_767

	// MinTempoUsPerQuarter is the minimum positive tempo in microseconds per quarter note (CWE-369).
	MinTempoUsPerQuarter uint32 = 1

	// MaxTempoUsPerQuarter is the maximum 24-bit SetTempo value in microseconds per quarter note.
	MaxTempoUsPerQuarter uint32 = 16_777_215

	// DefaultTempoUsPerQuarter is the default SMF tempo: 500,000 us/quarter note (120 BPM).
	DefaultTempoUsPerQuarter uint32 = 500_000

	// MinSampleRateHz is the minimum positive audio sample rate in Hertz (CWE-369).
	MinSampleRateHz uint32 = 1

	// MaxSampleRateHz is the maximum supported audio sample rate in Hertz (384 kHz, CWE-400).
	MaxSampleRateHz uint32 = 384_000

	// PitchBendCenter is the 14-bit MIDI pitch bend center value (0x2000 = 8192).
	PitchBendCenter uint16 = 8_192

	// PitchBendMax is the maximum 14-bit MIDI pitch bend value (0x3FFF = 16383).
	PitchBendMax uint16 = 16_383

	// DefaultMPEBendRangeSemitones is the default MPE member channel pitch bend range (+-48).
	DefaultMPEBendRangeSemitones uint8 = 48

	// MaxMPEBendRangeSemitones is the maximum supported MPE pitch bend range in semitones (+-96).
	MaxMPEBendRangeSemitones uint8 = 96
)

// ErrorKind enumerates the fail-closed error categories defined in midi-core.warrant.
type ErrorKind uint8

const (
	ErrKindInvalidHeader ErrorKind = iota
	ErrKindInvalidTrackHeader
	ErrKindUnexpectedEOF
	ErrKindVLQTooLong
	ErrKindVLQOverflow
	ErrKindMissingStatusByte
	ErrKindInvalidStatusByte
	ErrKindInvalidDataByte
	ErrKindLimitExceeded
	ErrKindInvalidParameter
	ErrKindArithmeticOverflow
	ErrKindTrackLengthMismatch
)

// String returns the canonical Warrant error variant name.
func (k ErrorKind) String() string {
	switch k {
	case ErrKindInvalidHeader:
		return "INVALID_HEADER"
	case ErrKindInvalidTrackHeader:
		return "INVALID_TRACK_HEADER"
	case ErrKindUnexpectedEOF:
		return "UNEXPECTED_EOF"
	case ErrKindVLQTooLong:
		return "VLQ_TOO_LONG"
	case ErrKindVLQOverflow:
		return "VLQ_OVERFLOW"
	case ErrKindMissingStatusByte:
		return "MISSING_STATUS_BYTE"
	case ErrKindInvalidStatusByte:
		return "INVALID_STATUS_BYTE"
	case ErrKindInvalidDataByte:
		return "INVALID_DATA_BYTE"
	case ErrKindLimitExceeded:
		return "LIMIT_EXCEEDED"
	case ErrKindInvalidParameter:
		return "INVALID_PARAMETER"
	case ErrKindArithmeticOverflow:
		return "ARITHMETIC_OVERFLOW"
	case ErrKindTrackLengthMismatch:
		return "TRACK_LENGTH_MISMATCH"
	default:
		return "UNKNOWN_ERROR"
	}
}

// Sentinel errors for ergonomic errors.Is matching by ErrorKind.
var (
	ErrInvalidHeader       = &MidiError{Kind: ErrKindInvalidHeader}
	ErrInvalidTrackHeader  = &MidiError{Kind: ErrKindInvalidTrackHeader}
	ErrUnexpectedEOF       = &MidiError{Kind: ErrKindUnexpectedEOF}
	ErrVLQTooLong          = &MidiError{Kind: ErrKindVLQTooLong}
	ErrVLQOverflow         = &MidiError{Kind: ErrKindVLQOverflow}
	ErrMissingStatusByte   = &MidiError{Kind: ErrKindMissingStatusByte}
	ErrInvalidStatusByte   = &MidiError{Kind: ErrKindInvalidStatusByte}
	ErrInvalidDataByte     = &MidiError{Kind: ErrKindInvalidDataByte}
	ErrLimitExceeded       = &MidiError{Kind: ErrKindLimitExceeded}
	ErrInvalidParameter    = &MidiError{Kind: ErrKindInvalidParameter}
	ErrArithmeticOverflow  = &MidiError{Kind: ErrKindArithmeticOverflow}
	ErrTrackLengthMismatch = &MidiError{Kind: ErrKindTrackLengthMismatch}
)

// MidiError is the fail-closed error type for VLQ, MIDI/MPE, SMF, and tempo-map operations.
type MidiError struct {
	Kind       ErrorKind
	Field      string
	Context    string
	Limit      string
	Reason     string
	TrackIndex int
	Offset     int
	Actual     int
	Max        int
	Value      uint32
	Status     uint8
	Byte       uint8
}

// Error formats the MidiError with full diagnostic context.
func (e *MidiError) Error() string {
	if e == nil {
		return "nil MIDI error"
	}
	switch e.Kind {
	case ErrKindInvalidHeader:
		return fmt.Sprintf("invalid SMF header: %s", e.Reason)
	case ErrKindInvalidTrackHeader:
		return fmt.Sprintf("invalid SMF track %d header: %s", e.TrackIndex, e.Reason)
	case ErrKindUnexpectedEOF:
		return fmt.Sprintf("unexpected end of MIDI input while reading %s", e.Context)
	case ErrKindVLQTooLong:
		return fmt.Sprintf("VLQ exceeded maximum of %d bytes", MaxVLQBytes)
	case ErrKindVLQOverflow:
		return fmt.Sprintf("VLQ value %d exceeds 28-bit maximum %d", e.Value, MaxVLQValue)
	case ErrKindMissingStatusByte:
		return fmt.Sprintf("track %d offset %d: data byte without active running status", e.TrackIndex, e.Offset)
	case ErrKindInvalidStatusByte:
		return fmt.Sprintf("offset %d: invalid SMF status byte 0x%02X", e.Offset, e.Status)
	case ErrKindInvalidDataByte:
		return fmt.Sprintf("offset %d: expected 7-bit MIDI data byte (< 0x80), got 0x%02X", e.Offset, e.Byte)
	case ErrKindLimitExceeded:
		return fmt.Sprintf("%s exceeded: %d > %d", e.Limit, e.Actual, e.Max)
	case ErrKindInvalidParameter:
		return fmt.Sprintf("invalid parameter '%s': %s", e.Field, e.Reason)
	case ErrKindArithmeticOverflow:
		return fmt.Sprintf("integer overflow during %s", e.Context)
	case ErrKindTrackLengthMismatch:
		return fmt.Sprintf("track %d length mismatch: %s", e.TrackIndex, e.Reason)
	default:
		return "unknown MIDI error"
	}
}

// Is allows errors.Is to match against sentinel *MidiError values by Kind.
func (e *MidiError) Is(target error) bool {
	if e == nil || target == nil {
		return false
	}
	t, ok := target.(*MidiError)
	if !ok || t == nil {
		return false
	}
	return e.Kind == t.Kind
}

func errInvalidHeader(reason string) error {
	return &MidiError{Kind: ErrKindInvalidHeader, Reason: reason}
}

func errInvalidTrackHeader(trackIndex int, reason string) error {
	return &MidiError{Kind: ErrKindInvalidTrackHeader, TrackIndex: trackIndex, Reason: reason}
}

func errUnexpectedEOF(context string) error {
	return &MidiError{Kind: ErrKindUnexpectedEOF, Context: context}
}

func errVLQTooLong() error {
	return &MidiError{Kind: ErrKindVLQTooLong}
}

func errVLQOverflow(value uint32) error {
	return &MidiError{Kind: ErrKindVLQOverflow, Value: value}
}

func errMissingStatusByte(trackIndex, offset int) error {
	return &MidiError{Kind: ErrKindMissingStatusByte, TrackIndex: trackIndex, Offset: offset}
}

func errInvalidStatusByte(status uint8, offset int) error {
	return &MidiError{Kind: ErrKindInvalidStatusByte, Status: status, Offset: offset}
}

func errInvalidDataByte(b uint8, offset int) error {
	return &MidiError{Kind: ErrKindInvalidDataByte, Byte: b, Offset: offset}
}

func errLimitExceeded(limit string, actual, maxVal int) error {
	return &MidiError{Kind: ErrKindLimitExceeded, Limit: limit, Actual: actual, Max: maxVal}
}

func errInvalidParameter(field, reason string) error {
	return &MidiError{Kind: ErrKindInvalidParameter, Field: field, Reason: reason}
}

func errArithmeticOverflow(context string) error {
	return &MidiError{Kind: ErrKindArithmeticOverflow, Context: context}
}

func errTrackLengthMismatch(trackIndex int, reason string) error {
	return &MidiError{Kind: ErrKindTrackLengthMismatch, TrackIndex: trackIndex, Reason: reason}
}

func checkedAddInt(a, b int) (int, bool) {
	if a < 0 || b < 0 || a > math.MaxInt-b {
		return 0, false
	}
	return a + b, true
}

func checkedAddUint64(a, b uint64) (uint64, bool) {
	if a > math.MaxUint64-b {
		return 0, false
	}
	return a + b, true
}

func isFinite(v float64) bool {
	return !math.IsNaN(v) && !math.IsInf(v, 0)
}
