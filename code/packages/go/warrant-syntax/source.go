package warrantsyntax

import (
	"fmt"
	"sort"
	"strings"
)

// ─────────────────────────────────────────────────────────────────────────────
// Source admission (VER04a)
//
// A source file has two rulers. On disk a Windows line ending is two bytes,
// CR LF; the tokenizer wants one, LF. So we keep two texts:
//
//	original:   "op f\r\n  x\r\n"     (what the file holds)
//	normalized: "op f\n  x\n"         (what the tokenizer reads)
//
// and one table that lets any normalized position be translated back to the
// original byte, line and column. A diagnostic can then point at the exact
// byte a person sees in their editor, without anyone guessing from a token's
// text.
// ─────────────────────────────────────────────────────────────────────────────

// The ceilings. A caller may tighten any limit, never raise one above these.
const (
	sourceCeiling     = 1024 * 1024       // 1 MiB of source
	ownedCeiling      = 64 * 1024 * 1024  // 64 MiB of accounted buffers
	sourceWorkCeiling = 3 * sourceCeiling // three byte-scans of the largest source
)

// lineStartBytes is how much the line table is charged per line. It is the
// size of one entry in the reference implementation (two 64-bit offsets), so
// both readers refuse the same documents for the same reason. It is an
// accounting unit, not a promise about Go's memory layout.
const lineStartBytes = 16

// SourceLimits bounds what Admit will accept and how much it will spend.
type SourceLimits struct {
	MaxSourceBytes int // the longest source accepted, in bytes
	MaxOwnedBytes  int // the most buffer space charged to one document
	MaxScanWork    int // the most byte visits admission may make
}

// DefaultSourceLimits returns the ceilings themselves, the loosest profile.
func DefaultSourceLimits() SourceLimits {
	return SourceLimits{
		MaxSourceBytes: sourceCeiling,
		MaxOwnedBytes:  ownedCeiling,
		MaxScanWork:    sourceWorkCeiling,
	}
}

// SourceErrorKind is the closed set of reasons admission can refuse.
type SourceErrorKind uint8

const (
	SourceInvalidLimits SourceErrorKind = iota + 1 // a limit is above its ceiling
	SourceBytes                                    // the source is too long
	SourceWork                                     // three scans would exceed the work limit
	SourceOwnedBytes                               // the buffers would exceed the owned limit
	SourceUTF8                                     // the bytes are not valid UTF-8
	SourceBOM                                      // the source starts with a byte-order mark
	SourceNUL                                      // the source contains a NUL byte
	SourceBareCR                                   // a CR is not followed by LF
)

// String gives the kind's stable name. The names match the reference
// implementation's, so the shared fixtures can compare them directly.
func (k SourceErrorKind) String() string {
	switch k {
	case SourceInvalidLimits:
		return "InvalidLimits"
	case SourceBytes:
		return "SourceBytes"
	case SourceWork:
		return "Work"
	case SourceOwnedBytes:
		return "OwnedBytes"
	case SourceUTF8:
		return "Utf8"
	case SourceBOM:
		return "Bom"
	case SourceNUL:
		return "Nul"
	case SourceBareCR:
		return "BareCr"
	}
	return "Unknown"
}

func (k SourceErrorKind) message() string {
	switch k {
	case SourceInvalidLimits:
		return "invalid source limits"
	case SourceBytes:
		return "source byte limit"
	case SourceWork:
		return "source scan work limit"
	case SourceOwnedBytes:
		return "source buffer capacity limit"
	case SourceUTF8:
		return "invalid UTF-8"
	case SourceBOM:
		return "source BOM forbidden"
	case SourceNUL:
		return "source NUL forbidden"
	case SourceBareCR:
		return "bare CR forbidden"
	}
	return "unknown source error"
}

// ByteRange is a half-open interval [Start, End) of original source bytes.
type ByteRange struct {
	Start, End int
}

// SourceError is a refusal. It carries a kind and, when the problem has a
// place, the original byte range. It never carries source text: an error
// message must not become a way to smuggle untrusted bytes into a log.
type SourceError struct {
	Kind SourceErrorKind
	// Range is the offending original bytes, or nil for a budget refusal
	// that has no single place.
	Range *ByteRange
}

// Code is the stable diagnostic code for every admission failure.
func (e *SourceError) Code() string { return "W0001" }

func (e *SourceError) Error() string {
	return fmt.Sprintf("%s: %s", e.Code(), e.Kind.message())
}

func sourceBudget(kind SourceErrorKind) *SourceError { return &SourceError{Kind: kind} }

func sourceAt(kind SourceErrorKind, start, end int) *SourceError {
	return &SourceError{Kind: kind, Range: &ByteRange{Start: start, End: end}}
}

// OriginalPosition is a place in the original bytes. The offset counts from
// zero; the line and the byte column count from one, as editors do.
type OriginalPosition struct {
	ByteOffset int
	Line       int
	ByteColumn int
}

// OriginalSpan is a half-open range of original bytes.
type OriginalSpan struct {
	Start, End OriginalPosition
}

// lineStart records where one line begins in both texts. One pair per line is
// enough: within a line the two texts are identical, because a removed CR
// only ever sits at a line's end.
type lineStart struct {
	original   int
	normalized int
}

// SourceDocument is admitted source: valid, bounded, and folded to LF. It is
// immutable. It has no path and no verdict about syntax.
type SourceDocument struct {
	original   string
	normalized string
	borrowed   bool // normalized is the original text itself (no CRLF)
	lines      []lineStart
	ownedBytes int
}

// Original returns the source exactly as admitted.
func (d *SourceDocument) Original() string { return d.original }

// Normalized returns the source with every CRLF folded to LF.
func (d *SourceDocument) Normalized() string { return d.normalized }

// IsNormalizedBorrowed reports whether no CRLF was folded, so the normalized
// text is the original text and no second buffer was made.
func (d *SourceDocument) IsNormalizedBorrowed() bool { return d.borrowed }

// OwnedBufferBytes is what the document was charged for its line table and,
// when CRLF was folded, its second buffer.
func (d *SourceDocument) OwnedBufferBytes() int { return d.ownedBytes }

// ownedFor is the charge for a document with the given line count and folded
// buffer length. It fails rather than wrap around.
func ownedFor(lines, stringBytes int) (int, *SourceError) {
	const maxInt = int(^uint(0) >> 1)
	if lines > (maxInt-stringBytes)/lineStartBytes {
		return 0, sourceBudget(SourceOwnedBytes)
	}
	return lines*lineStartBytes + stringBytes, nil
}

// Admit checks src and, if it is acceptable Warrant source, returns it as a
// document. The checks run in a fixed order, cheapest and most general
// first, so the same input always fails for the same reason:
//
//  1. the limits themselves     → InvalidLimits
//  2. the length                → SourceBytes
//  3. the work three scans cost → Work
//  4. UTF-8 validity            → Utf8 (with the bad bytes' range)
//  5. a leading BOM             → Bom
//  6. each byte: NUL, lone CR   → Nul, BareCr (with the byte's range)
//  7. the buffer charge         → OwnedBytes
//
// Nothing is allocated for the document until steps 1 to 7 have passed.
//
// Admit copies src, so changing src afterwards cannot change the document.
// That defensive copy is not part of the owned-bytes charge: the charge
// mirrors the reference reader, which borrows the original instead. The
// copy is bounded by MaxSourceBytes, so a document holds at most
// MaxSourceBytes (the copy) plus OwnedBufferBytes.
func Admit(src []byte, limits SourceLimits) (*SourceDocument, error) {
	if limits.MaxSourceBytes < 0 || limits.MaxOwnedBytes < 0 || limits.MaxScanWork < 0 ||
		limits.MaxSourceBytes > sourceCeiling ||
		limits.MaxOwnedBytes > ownedCeiling ||
		limits.MaxScanWork > sourceWorkCeiling {
		return nil, sourceBudget(SourceInvalidLimits)
	}
	if len(src) > limits.MaxSourceBytes {
		return nil, sourceBudget(SourceBytes)
	}
	// Three scans are reserved even for LF-only input, which needs fewer:
	// the budget is a promise about the worst case, not a measurement.
	if len(src)*3 > limits.MaxScanWork {
		return nil, sourceBudget(SourceWork)
	}
	if start, end, ok := firstInvalidUTF8(src); !ok {
		return nil, sourceAt(SourceUTF8, start, end)
	}
	if len(src) >= 3 && src[0] == 0xEF && src[1] == 0xBB && src[2] == 0xBF {
		return nil, sourceAt(SourceBOM, 0, 3)
	}

	// One pass that owns nothing: refuse NUL and lone CR, count lines and
	// the CRs that folding will remove.
	lineCount, removed := 1, 0
	for i, b := range src {
		switch b {
		case 0:
			return nil, sourceAt(SourceNUL, i, i+1)
		case '\r':
			if i+1 >= len(src) || src[i+1] != '\n' {
				return nil, sourceAt(SourceBareCR, i, i+1)
			}
			removed++
		case '\n':
			lineCount++
		}
	}
	normalizedLen := len(src) - removed
	stringBytes := 0
	if removed > 0 {
		stringBytes = normalizedLen
	}
	owned, err := ownedFor(lineCount, stringBytes)
	if err != nil {
		return nil, err
	}
	if owned > limits.MaxOwnedBytes {
		return nil, sourceBudget(SourceOwnedBytes)
	}

	// Build the line table and, only if there was a CRLF, the folded text.
	original := string(src)
	lines := make([]lineStart, 1, lineCount)
	// The folded text is built in place, at its exact final size, so no
	// second copy is made when it becomes a string.
	var folded *strings.Builder
	if removed > 0 {
		folded = &strings.Builder{}
		folded.Grow(normalizedLen)
	}
	removedSoFar := 0
	for i := 0; i < len(src); i++ {
		switch src[i] {
		case '\r':
			// Admission above guarantees an LF follows. Skip the CR; the LF
			// is copied (and its line recorded) on the next iteration.
			removedSoFar++
		case '\n':
			if folded != nil {
				folded.WriteByte('\n')
			}
			lines = append(lines, lineStart{original: i + 1, normalized: i + 1 - removedSoFar})
		default:
			if folded != nil {
				folded.WriteByte(src[i])
			}
		}
	}
	doc := &SourceDocument{original: original, lines: lines, ownedBytes: owned}
	if folded == nil {
		doc.normalized, doc.borrowed = original, true
	} else {
		doc.normalized = folded.String()
	}
	return doc, nil
}

// OriginalSpan translates a half-open normalized range [start, end) into
// original positions. It answers ok=false when the range is reversed, out of
// bounds, or splits a multi-byte character.
func (d *SourceDocument) OriginalSpan(start, end int) (OriginalSpan, bool) {
	// A zero-value document (not made by Admit) has no line table; refuse
	// rather than index into it.
	if len(d.lines) == 0 || start > end || !isCharBoundary(d.normalized, start) || !isCharBoundary(d.normalized, end) {
		return OriginalSpan{}, false
	}
	return OriginalSpan{Start: d.position(start), End: d.position(end)}, true
}

// position finds the line holding a normalized offset by binary search: the
// last line whose start is at or before the offset. There is always a first
// line starting at zero, even in an empty document.
//
// At the very end of a CRLF line, the offset equals the next line's start,
// so the search picks the next line. Its original start already accounts for
// the removed CR. That is why one pair per line is enough.
func (d *SourceDocument) position(offset int) OriginalPosition {
	index := sort.Search(len(d.lines), func(i int) bool { return d.lines[i].normalized > offset }) - 1
	line := d.lines[index]
	column := offset - line.normalized
	return OriginalPosition{
		ByteOffset: line.original + column,
		Line:       index + 1,
		ByteColumn: column + 1,
	}
}

// isCharBoundary reports whether offset is a valid place to cut s: inside
// it, not in the middle of a multi-byte character. The end is a boundary.
func isCharBoundary(s string, offset int) bool {
	if offset < 0 || offset > len(s) {
		return false
	}
	return offset == len(s) || s[offset]&0xC0 != 0x80
}
