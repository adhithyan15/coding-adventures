// Package indianmusictheory provides pure, deterministic, zero-unsafe,
// zero-dependency models of Hindustani and Carnatic classical music theory and
// microtonal MPE synthesis control (IND01).
//
// # Scope
//   - 22-Shruti exact-rational (p/q) tuning with checked 64/128-bit arithmetic
//   - Bounded, zero-regex Scala (.scl) tuning file parser and exporter
//   - All 10 Hindustani Thaats, algorithmic 72 Carnatic Melakartas, and 17
//     canonical Ragas with Aroha, Avaroha, Vadi, Samvadi, and Pakad
//   - 12 canonical Talas (Vibhag/Anga, Sam/Tali/Khali, Laya/Layakari) and
//     deterministic Sam-landing Tihai solver
//   - Continuous Meend, Gamaka, Andolan, and Kan-Swar ornament curves
//   - Self-contained MIDI 1.0 / MPE byte stream exporter (+-48 semitones, CC74,
//     channel pressure)
package indianmusictheory

import (
	"fmt"
	"math"
	"unicode/utf8"
)

// MaxErrorMessageBytes is the maximum UTF-8 byte length stored in any MusicTheoryError message (CWE-400).
const MaxErrorMessageBytes = 256

// ErrorKind enumerates the fail-closed error categories defined in indian-music-theory.warrant.
type ErrorKind uint8

const (
	ErrKindInvalidInput ErrorKind = iota
	ErrKindOverflow
	ErrKindMalformedScale
	ErrKindCapacityExceeded
)

// String returns the canonical Warrant error variant name.
func (k ErrorKind) String() string {
	switch k {
	case ErrKindInvalidInput:
		return "INVALID_INPUT"
	case ErrKindOverflow:
		return "OVERFLOW"
	case ErrKindMalformedScale:
		return "MALFORMED_SCALE"
	case ErrKindCapacityExceeded:
		return "CAPACITY_EXCEEDED"
	default:
		return "UNKNOWN_ERROR"
	}
}

// Sentinel errors for ergonomic errors.Is matching by ErrorKind.
var (
	ErrInvalidInput     = &MusicTheoryError{Kind: ErrKindInvalidInput}
	ErrOverflow         = &MusicTheoryError{Kind: ErrKindOverflow}
	ErrMalformedScale   = &MusicTheoryError{Kind: ErrKindMalformedScale}
	ErrCapacityExceeded = &MusicTheoryError{Kind: ErrKindCapacityExceeded}
)

// MusicTheoryError is the fail-closed error type for validation, parsing, and synthesis.
type MusicTheoryError struct {
	Kind    ErrorKind
	Message string
}

// Error formats MusicTheoryError with an O(1)-bounded diagnostic message.
func (e *MusicTheoryError) Error() string {
	if e == nil {
		return "nil music theory error"
	}
	switch e.Kind {
	case ErrKindInvalidInput:
		return fmt.Sprintf("invalid input: %s", e.Message)
	case ErrKindOverflow:
		return fmt.Sprintf("arithmetic overflow: %s", e.Message)
	case ErrKindMalformedScale:
		return fmt.Sprintf("malformed scale: %s", e.Message)
	case ErrKindCapacityExceeded:
		return fmt.Sprintf("capacity exceeded: %s", e.Message)
	default:
		return "unknown music theory error"
	}
}

// Is allows errors.Is to match against sentinel *MusicTheoryError values by Kind.
func (e *MusicTheoryError) Is(target error) bool {
	if e == nil || target == nil {
		return false
	}
	t, ok := target.(*MusicTheoryError)
	if !ok || t == nil {
		return false
	}
	return e.Kind == t.Kind
}

// boundErrorMessage truncates an error message to at most MaxErrorMessageBytes
// on a valid UTF-8 rune boundary so hostile inputs cannot trigger unbounded
// error string allocations (CWE-400).
func boundErrorMessage(raw string) string {
	if len(raw) <= MaxErrorMessageBytes {
		return raw
	}
	const ellipsis = "..."
	maxPrefix := MaxErrorMessageBytes - len(ellipsis)
	s := raw[:maxPrefix]
	// Walk back at most 3 bytes if we split a multi-byte UTF-8 rune.
	for len(s) > 0 && !utf8.ValidString(s) {
		s = s[:len(s)-1]
	}
	return s + ellipsis
}

// NewInvalidInputError constructs an ErrKindInvalidInput error with O(1) bounded message length.
func NewInvalidInputError(msg string) error {
	return &MusicTheoryError{Kind: ErrKindInvalidInput, Message: boundErrorMessage(msg)}
}

// NewOverflowError constructs an ErrKindOverflow error with O(1) bounded message length.
func NewOverflowError(msg string) error {
	return &MusicTheoryError{Kind: ErrKindOverflow, Message: boundErrorMessage(msg)}
}

// NewMalformedScaleError constructs an ErrKindMalformedScale error with O(1) bounded message length.
func NewMalformedScaleError(msg string) error {
	return &MusicTheoryError{Kind: ErrKindMalformedScale, Message: boundErrorMessage(msg)}
}

// NewCapacityExceededError constructs an ErrKindCapacityExceeded error with O(1) bounded message length.
func NewCapacityExceededError(msg string) error {
	return &MusicTheoryError{Kind: ErrKindCapacityExceeded, Message: boundErrorMessage(msg)}
}

func isFinite(v float64) bool {
	return !math.IsNaN(v) && !math.IsInf(v, 0)
}
