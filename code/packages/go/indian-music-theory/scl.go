package indianmusictheory

import (
	"fmt"
	"math"
	"strconv"
	"strings"
	"unicode/utf8"
)

// Bounded Scala (.scl) Scale File Parser & Exporter (IND01).
//
// Iterative, zero-regex (CWE-1333), bounded (CWE-400) parser for the standard
// Scala tuning format (.scl):
//   - Maximum document size: MaxSCLBytes (65,536 bytes = 64 KiB)
//   - Maximum scale degrees: MaxSCLDegrees (128)
//   - Supports '!' comment lines, description line, degree count line, rational
//     ratios (p/q, p), and decimal cents (c.d).
//   - Rejects NaN, Inf, zero denominators, overflow, non-positive intervals,
//     oversized inputs, and degree-count mismatches cleanly without panicking.

const (
	// MaxSCLBytes is the maximum accepted Scala .scl document length in bytes (64 KiB, CWE-400).
	MaxSCLBytes = 65_536
	// MaxSCLDegrees is the maximum accepted degree count in a Scala .scl document (CWE-400).
	MaxSCLDegrees = 128
	// MaxSCLCents is the maximum cent value accepted on a single .scl pitch line (10 octaves = 12,000 cents).
	MaxSCLCents = 12_000.0
	// MaxSCLDescriptionBytes is the maximum retained description byte length.
	MaxSCLDescriptionBytes = 512
)

// SclPitchKind distinguishes rational p/q degrees from cent degrees.
type SclPitchKind uint8

const (
	SclPitchRatio SclPitchKind = iota
	SclPitchCents
)

// SclPitch represents a single degree entry in a parsed Scala .scl tuning scale.
type SclPitch struct {
	Kind  SclPitchKind
	Ratio RationalRatio
	Cents float64
}

// NewSclPitchRatio constructs a rational SclPitch.
func NewSclPitchRatio(r RationalRatio) SclPitch {
	return SclPitch{Kind: SclPitchRatio, Ratio: r}
}

// NewSclPitchCents constructs a cents SclPitch.
func NewSclPitchCents(cents float64) SclPitch {
	return SclPitch{Kind: SclPitchCents, Cents: cents}
}

// ToCents returns the interval in cents relative to the scale root.
func (p SclPitch) ToCents() float64 {
	if p.Kind == SclPitchRatio {
		return p.Ratio.ToCents()
	}
	return p.Cents
}

// ToMultiplier returns the linear frequency multiplier relative to the scale root.
func (p SclPitch) ToMultiplier() float64 {
	if p.Kind == SclPitchRatio {
		return p.Ratio.ToFloat64()
	}
	return math.Pow(2.0, p.Cents/1200.0)
}

// ScalaScale represents a parsed Scala .scl tuning scale.
type ScalaScale struct {
	Description string
	Degrees     []SclPitch
}

// PeriodMultiplier returns the octave/period multiplier (the last degree, or 2.0 if empty).
func (s ScalaScale) PeriodMultiplier() float64 {
	if len(s.Degrees) == 0 {
		return 2.0
	}
	return s.Degrees[len(s.Degrees)-1].ToMultiplier()
}

// FrequencyForDegree computes the frequency in Hertz for a 0-based scale degree
// (wrapping across periods using true Euclidean division).
func (s ScalaScale) FrequencyForDegree(baseHz float64, degree int) (float64, error) {
	base, err := ValidateSaHz(baseHz)
	if err != nil {
		return 0, err
	}
	if len(s.Degrees) == 0 {
		if degree == 0 {
			return base, nil
		}
		return 0, NewInvalidInputError("0-degree Scala scale only defines degree 0")
	}
	if degree < -1024 || degree > 1024 {
		return 0, NewInvalidInputError(fmt.Sprintf("degree must be within [-1024, 1024], got %d", degree))
	}

	n := len(s.Degrees)
	step := degree % n
	octave := degree / n
	if step < 0 {
		step += n
		octave--
	}

	period := s.PeriodMultiplier()
	if !isFinite(period) || period <= 0.0 {
		return 0, NewInvalidInputError("invalid scale period")
	}

	stepMult := 1.0
	if step != 0 {
		stepMult = s.Degrees[step-1].ToMultiplier()
	}
	if !isFinite(stepMult) || stepMult <= 0.0 {
		return 0, NewInvalidInputError("invalid scale degree multiplier")
	}

	hz := base * math.Pow(period, float64(octave)) * stepMult
	if !isFinite(hz) || hz < 1.0e-30 {
		return 0, NewOverflowError("computed Scala frequency underflowed or is non-finite")
	}
	return hz, nil
}

func isASCIIWhitespace(b byte) bool {
	return b == ' ' || b == '\t' || b == '\n' || b == '\r' || b == '\v' || b == '\f'
}

func firstASCIIField(s string) string {
	start := 0
	for start < len(s) && isASCIIWhitespace(s[start]) {
		start++
	}
	end := start
	for end < len(s) && !isASCIIWhitespace(s[end]) {
		end++
	}
	return s[start:end]
}

func extractPitchToken(line string) (string, error) {
	beforeComment := line
	if idx := strings.IndexByte(line, '!'); idx >= 0 {
		beforeComment = line[:idx]
	}
	trimmed := strings.TrimSpace(beforeComment)
	if trimmed == "" {
		return "", NewMalformedScaleError("empty pitch line")
	}
	token := firstASCIIField(trimmed)
	if token == "" {
		return "", NewMalformedScaleError("missing pitch token")
	}
	return token, nil
}

func parseStrictU64(raw string) (uint64, error) {
	if raw == "" {
		return 0, NewMalformedScaleError("expected unsigned ASCII integer in ratio")
	}
	for i := range len(raw) {
		if raw[i] < '0' || raw[i] > '9' {
			return 0, NewMalformedScaleError("expected unsigned ASCII integer in ratio")
		}
	}
	v, err := strconv.ParseUint(raw, 10, 64)
	if err != nil {
		return 0, NewMalformedScaleError("integer overflow in ratio")
	}
	return v, nil
}

func isValidDecimalCentsLiteral(token string) bool {
	if token == "" {
		return false
	}
	for i := range len(token) {
		b := token[i]
		if b == '_' || b == 'x' || b == 'X' || b == 'p' || b == 'P' || b == '+' {
			return false
		}
	}
	return true
}

func parsePitchToken(token string) (SclPitch, error) {
	if strings.ContainsRune(token, '.') {
		if strings.ContainsRune(token, '/') {
			return SclPitch{}, NewMalformedScaleError("pitch line cannot mix '.' cents and '/' ratio")
		}
		if !isValidDecimalCentsLiteral(token) {
			return SclPitch{}, NewMalformedScaleError("invalid cents literal")
		}
		cents, err := strconv.ParseFloat(token, 64)
		if err != nil {
			return SclPitch{}, NewMalformedScaleError("invalid cents literal")
		}
		if !isFinite(cents) || cents < 1.0e-30 || cents > MaxSCLCents {
			return SclPitch{}, NewMalformedScaleError(fmt.Sprintf("cents must be finite and in [1e-30, %g], got %g", MaxSCLCents, cents))
		}
		return NewSclPitchCents(cents), nil
	}

	if numStr, denStr, ok := strings.Cut(token, "/"); ok {
		if strings.ContainsRune(denStr, '/') {
			return SclPitch{}, NewMalformedScaleError("ratio line contains multiple '/' separators")
		}
		num, err := parseStrictU64(numStr)
		if err != nil {
			return SclPitch{}, err
		}
		den, err := parseStrictU64(denStr)
		if err != nil {
			return SclPitch{}, err
		}
		ratio, err := NewRationalRatio(num, den)
		if err != nil {
			if me, ok := err.(*MusicTheoryError); ok {
				return SclPitch{}, &MusicTheoryError{Kind: ErrKindMalformedScale, Message: me.Message}
			}
			return SclPitch{}, err
		}
		if ratio.Num <= ratio.Den {
			return SclPitch{}, NewMalformedScaleError("Scala pitch ratio must be > 1/1 (strictly positive cents)")
		}
		return NewSclPitchRatio(ratio), nil
	}

	num, err := parseStrictU64(token)
	if err != nil {
		return SclPitch{}, err
	}
	ratio, err := NewRationalRatio(num, 1)
	if err != nil {
		if me, ok := err.(*MusicTheoryError); ok {
			return SclPitch{}, &MusicTheoryError{Kind: ErrKindMalformedScale, Message: me.Message}
		}
		return SclPitch{}, err
	}
	if ratio.Num <= ratio.Den {
		return SclPitch{}, NewMalformedScaleError("Scala pitch ratio must be > 1/1 (strictly positive cents)")
	}
	return NewSclPitchRatio(ratio), nil
}

// nextSCLLine iterates lines identically to Rust's str::lines():
// splits on '\n' or "\r\n", omitting a trailing empty element after a final '\n'.
func nextSCLLine(s string, pos int) (string, int, bool) {
	if pos >= len(s) {
		return "", pos, false
	}
	rel := strings.IndexByte(s[pos:], '\n')
	if rel < 0 {
		line := strings.TrimSuffix(s[pos:], "\r")
		return line, len(s), true
	}
	line := strings.TrimSuffix(s[pos:pos+rel], "\r")
	return line, pos + rel + 1, true
}

func truncateUTF8(s string, maxBytes int) string {
	if len(s) <= maxBytes {
		return s
	}
	out := s[:maxBytes]
	for len(out) > 0 && !utf8.ValidString(out) {
		out = out[:len(out)-1]
	}
	return out
}

// ParseSCL parses a Scala (.scl) tuning file iteratively with strict size and degree caps.
func ParseSCL(input string) (ScalaScale, error) {
	if len(input) > MaxSCLBytes {
		return ScalaScale{}, NewCapacityExceededError(fmt.Sprintf("Scala .scl input exceeds %d bytes (got %d)", MaxSCLBytes, len(input)))
	}
	if input == "" {
		return ScalaScale{}, NewMalformedScaleError("empty Scala .scl input")
	}
	for i := range len(input) {
		b := input[i]
		if b < 0x09 || (b >= 0x0E && b <= 0x1F) || b == 0x7F {
			return ScalaScale{}, NewMalformedScaleError("Scala .scl input contains disallowed NUL or control byte")
		}
	}

	hasDesc := false
	desc := ""
	hasExpected := false
	expected := 0
	var degrees []SclPitch

	pos := 0
	for {
		line, nextPos, ok := nextSCLLine(input, pos)
		if !ok {
			break
		}
		pos = nextPos
		trimmedStart := strings.TrimLeft(line, " \t\r\n\v\f")
		if strings.HasPrefix(trimmedStart, "!") {
			continue
		}

		if !hasDesc {
			desc = truncateUTF8(strings.TrimSpace(line), MaxSCLDescriptionBytes)
			hasDesc = true
			continue
		}

		if !hasExpected {
			countStr := strings.TrimSpace(line)
			countU64, err := parseStrictU64(countStr)
			if err != nil {
				return ScalaScale{}, err
			}
			if countU64 > uint64(MaxSCLDegrees) {
				return ScalaScale{}, NewCapacityExceededError(fmt.Sprintf("Scala degree count %d exceeds MAX_SCL_DEGREES (%d)", countU64, MaxSCLDegrees))
			}
			expected = int(countU64)
			degrees = make([]SclPitch, 0, expected)
			hasExpected = true
			continue
		}

		if len(degrees) >= expected {
			if strings.TrimSpace(line) == "" {
				continue
			}
			return ScalaScale{}, NewMalformedScaleError(fmt.Sprintf("extra pitch line beyond declared %d degrees", expected))
		}

		token, err := extractPitchToken(line)
		if err != nil {
			return ScalaScale{}, err
		}
		pitch, err := parsePitchToken(token)
		if err != nil {
			return ScalaScale{}, err
		}
		degrees = append(degrees, pitch)
	}

	if !hasDesc {
		return ScalaScale{}, NewMalformedScaleError("missing description line in Scala .scl file")
	}
	if !hasExpected {
		return ScalaScale{}, NewMalformedScaleError("missing degree count line in Scala .scl file")
	}
	if len(degrees) != expected {
		return ScalaScale{}, NewMalformedScaleError(fmt.Sprintf("declared %d degrees, but parsed %d", expected, len(degrees)))
	}

	return ScalaScale{
		Description: desc,
		Degrees:     degrees,
	}, nil
}

// Export22ShrutiSCL exports the canonical 22-Shruti scale as a valid Scala .scl string.
func Export22ShrutiSCL() string {
	var sb strings.Builder
	sb.WriteString("! Canonical 22-Shruti Just Intonation Scale (IND01)\n22-Shruti\n22\n!\n")
	for i := 1; i < ShrutiCount; i++ {
		info := shrutiTableData[i]
		sb.WriteString(fmt.Sprintf("%d/%d ! %s\n", info.Ratio.Num, info.Ratio.Den, info.Name))
	}
	sb.WriteString("2/1 ! Tara Shadja\n")
	return sb.String()
}
