package warrantsyntax

import (
	"bytes"
	"errors"
	"strings"
	"testing"
	"unicode/utf8"
)

// sourceKind admits src and returns the refusal kind, or 0 for success.
func sourceKind(t *testing.T, src []byte, limits SourceLimits) SourceErrorKind {
	t.Helper()
	_, err := Admit(src, limits)
	if err == nil {
		return 0
	}
	var se *SourceError
	if !errors.As(err, &se) {
		t.Fatalf("Admit returned %T, want *SourceError", err)
	}
	return se.Kind
}

func TestAdmitLimitsAreCheckedFirstAndInOrder(t *testing.T) {
	d := DefaultSourceLimits()
	for _, tc := range []struct {
		name   string
		src    []byte
		limits SourceLimits
		want   SourceErrorKind
	}{
		{"source ceiling", nil, SourceLimits{sourceCeiling + 1, d.MaxOwnedBytes, d.MaxScanWork}, SourceInvalidLimits},
		{"owned ceiling", nil, SourceLimits{d.MaxSourceBytes, ownedCeiling + 1, d.MaxScanWork}, SourceInvalidLimits},
		{"work ceiling", nil, SourceLimits{d.MaxSourceBytes, d.MaxOwnedBytes, sourceWorkCeiling + 1}, SourceInvalidLimits},
		{"negative source", nil, SourceLimits{-1, d.MaxOwnedBytes, d.MaxScanWork}, SourceInvalidLimits},
		{"negative owned", nil, SourceLimits{d.MaxSourceBytes, -1, d.MaxScanWork}, SourceInvalidLimits},
		{"negative work", nil, SourceLimits{d.MaxSourceBytes, d.MaxOwnedBytes, -1}, SourceInvalidLimits},
		// Limits are checked before the bytes, so even invalid UTF-8 is
		// refused for its length first.
		{"too long beats bad UTF-8", []byte{0xFF, 0xFF}, SourceLimits{1, d.MaxOwnedBytes, d.MaxScanWork}, SourceBytes},
		{"work beats bad UTF-8", []byte{0xFF, 0xFF}, SourceLimits{d.MaxSourceBytes, d.MaxOwnedBytes, 5}, SourceWork},
		{"work exactly enough", []byte("ab"), SourceLimits{d.MaxSourceBytes, d.MaxOwnedBytes, 6}, 0},
		{"length exactly enough", []byte("ab"), SourceLimits{2, d.MaxOwnedBytes, d.MaxScanWork}, 0},
		// UTF-8 is checked before the BOM, NUL and CR scans.
		{"bad UTF-8 beats NUL", []byte("\x00\xFF"), d, SourceUTF8},
		{"BOM beats NUL", []byte("\xEF\xBB\xBF\x00"), d, SourceBOM},
		{"BOM alone", []byte("\xEF\xBB\xBF"), d, SourceBOM},
		{"partial BOM is just bad UTF-8", []byte("\xEF\xBB"), d, SourceUTF8},
		{"NUL", []byte("a\x00"), d, SourceNUL},
		{"CR at end", []byte("a\r"), d, SourceBareCR},
		{"CR CR LF", []byte("a\r\r\n"), d, SourceBareCR},
		{"empty", nil, d, 0},
		{"interior U+FEFF is allowed", []byte("a\xEF\xBB\xBF"), d, 0},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := sourceKind(t, tc.src, tc.limits); got != tc.want {
				t.Fatalf("got %v, want %v", got, tc.want)
			}
		})
	}
}

func TestAdmitOwnedBytesCharge(t *testing.T) {
	d := DefaultSourceLimits()
	// "a\nb": two lines, no CRLF, so no second buffer: 2 × 16 bytes.
	doc, err := Admit([]byte("a\nb"), d)
	if err != nil {
		t.Fatal(err)
	}
	if doc.OwnedBufferBytes() != 2*lineStartBytes || !doc.IsNormalizedBorrowed() {
		t.Fatalf("owned %d borrowed %v", doc.OwnedBufferBytes(), doc.IsNormalizedBorrowed())
	}
	// "a\r\nb": two lines plus a three-byte folded buffer.
	doc, err = Admit([]byte("a\r\nb"), d)
	if err != nil {
		t.Fatal(err)
	}
	if doc.OwnedBufferBytes() != 2*lineStartBytes+3 || doc.IsNormalizedBorrowed() {
		t.Fatalf("owned %d borrowed %v", doc.OwnedBufferBytes(), doc.IsNormalizedBorrowed())
	}
	// One byte under the charge is refused; exactly the charge is accepted.
	tight := SourceLimits{d.MaxSourceBytes, 2*lineStartBytes + 2, d.MaxScanWork}
	if got := sourceKind(t, []byte("a\r\nb"), tight); got != SourceOwnedBytes {
		t.Fatalf("got %v, want OwnedBytes", got)
	}
	tight.MaxOwnedBytes++
	if got := sourceKind(t, []byte("a\r\nb"), tight); got != 0 {
		t.Fatalf("got %v, want success", got)
	}
}

func TestAdmitFoldsCRLFAndMapsPositions(t *testing.T) {
	doc, err := Admit([]byte("ab\r\ncd\r\n\r\ne"), DefaultSourceLimits())
	if err != nil {
		t.Fatal(err)
	}
	if doc.Original() != "ab\r\ncd\r\n\r\ne" || doc.Normalized() != "ab\ncd\n\ne" {
		t.Fatalf("original %q normalized %q", doc.Original(), doc.Normalized())
	}
	// Normalized offset → (original offset, line, column).
	for _, tc := range []struct{ offset, orig, line, col int }{
		{0, 0, 1, 1},
		{2, 2, 1, 3}, // just before the folded line end
		{3, 4, 2, 1}, // start of line 2: the CR is skipped
		{6, 8, 3, 1}, // the empty line 3
		{7, 10, 4, 1},
		{8, 11, 4, 2}, // the very end
	} {
		span, ok := doc.OriginalSpan(tc.offset, tc.offset)
		if !ok {
			t.Fatalf("offset %d: not mappable", tc.offset)
		}
		want := OriginalPosition{tc.orig, tc.line, tc.col}
		if span.Start != want || span.End != want {
			t.Errorf("offset %d: got %+v, want %+v", tc.offset, span.Start, want)
		}
	}
}

func TestOriginalSpanRefusesBadRanges(t *testing.T) {
	doc, err := Admit([]byte("é"), DefaultSourceLimits()) // two bytes
	if err != nil {
		t.Fatal(err)
	}
	for _, r := range [][2]int{{1, 1}, {0, 1}, {1, 2}, {2, 1}, {-1, 0}, {0, 3}} {
		if _, ok := doc.OriginalSpan(r[0], r[1]); ok {
			t.Errorf("span %v should be refused", r)
		}
	}
	if _, ok := doc.OriginalSpan(0, 2); !ok {
		t.Error("the whole character should map")
	}
}

func TestZeroValueDocumentsAreRefusedNotPanicked(t *testing.T) {
	if _, ok := (&SourceDocument{}).OriginalSpan(0, 0); ok {
		t.Fatal("a zero document has no positions")
	}
	for _, doc := range []*SourceDocument{nil, {}} {
		_, err := CaptureLayout(doc, DefaultLayoutLimits())
		if le, ok := err.(*LayoutError); !ok || le.Kind != LayoutNoDocument {
			t.Fatalf("got %v, want NoDocument", err)
		}
	}
}

func TestAdmitCopiesItsInput(t *testing.T) {
	src := []byte("abc")
	doc, err := Admit(src, DefaultSourceLimits())
	if err != nil {
		t.Fatal(err)
	}
	src[0] = 'X'
	if doc.Original() != "abc" || doc.Normalized() != "abc" {
		t.Fatal("changing the caller's slice changed the document")
	}
}

func TestErrorsCarryNoSourceText(t *testing.T) {
	secret := "SECRET-TOKEN-123"
	for _, src := range []string{secret + "\x00", secret + "\r", secret + "\xFF"} {
		_, err := Admit([]byte(src), DefaultSourceLimits())
		if err == nil || strings.Contains(err.Error(), "SECRET") {
			t.Fatalf("error %v leaks or is missing", err)
		}
		if err.(*SourceError).Code() != "W0001" {
			t.Fatal("wrong code")
		}
	}
	for k := SourceInvalidLimits; k <= SourceBareCR; k++ {
		if k.String() == "Unknown" || k.message() == "unknown source error" {
			t.Errorf("kind %d has no name", k)
		}
	}
	if SourceErrorKind(0).String() != "Unknown" || SourceErrorKind(0).message() != "unknown source error" {
		t.Error("the zero kind must not borrow a real name")
	}
}

// TestUTF8AgreesWithTheStandardLibrary checks the validity verdict against
// Go's own decoder on every input of up to three bytes drawn from bytes that
// matter for UTF-8 (all lead classes and continuation boundaries).
func TestUTF8AgreesWithTheStandardLibrary(t *testing.T) {
	interesting := []byte{0x00, 0x41, 0x7F, 0x80, 0x8F, 0x90, 0x9F, 0xA0, 0xBF, 0xC0, 0xC1, 0xC2, 0xDF,
		0xE0, 0xE1, 0xEC, 0xED, 0xEE, 0xEF, 0xF0, 0xF1, 0xF3, 0xF4, 0xF5, 0xFF}
	var check func(prefix []byte)
	check = func(prefix []byte) {
		start, end, ok := firstInvalidUTF8(prefix)
		if ok != utf8.Valid(prefix) {
			t.Fatalf("% x: ours %v, stdlib %v", prefix, ok, utf8.Valid(prefix))
		}
		if !ok {
			// The bytes before the error must be valid, and the error must
			// start a sequence the standard library also rejects.
			if !utf8.Valid(prefix[:start]) || end <= start || end > len(prefix) {
				t.Fatalf("% x: bad range [%d,%d)", prefix, start, end)
			}
			if r, _ := utf8.DecodeRune(prefix[start:]); r != utf8.RuneError {
				t.Fatalf("% x: stdlib decodes %U at the reported error", prefix, r)
			}
		}
		if len(prefix) < 3 {
			for _, b := range interesting {
				check(append(append([]byte{}, prefix...), b))
			}
		}
	}
	check(nil)
	// Four-byte sequences: the valid extremes and one past.
	for _, s := range []string{"\U00010000", "\U0010FFFF", "\xF4\x90\x80\x80", "\xF0\x8F\xBF\xBF"} {
		_, _, ok := firstInvalidUTF8([]byte(s))
		if ok != utf8.ValidString(s) {
			t.Errorf("%q: ours %v", s, ok)
		}
	}
	// The maximal-subpart ranges.
	for _, tc := range []struct {
		in         string
		start, end int
	}{
		{"a\xFFb", 1, 2}, {"\xE2\x82", 0, 2}, {"\xE2\x82A", 0, 2}, {"\xED\xA0\x80", 0, 1},
		{"\xF0\x9F\x98", 0, 3}, {"\xF0\x9F\x98A", 0, 3}, {"\xF0\x80", 0, 1}, {"ok\xC2", 2, 3},
	} {
		s, e, ok := firstInvalidUTF8([]byte(tc.in))
		if ok || s != tc.start || e != tc.end {
			t.Errorf("%q: got [%d,%d) ok=%v, want [%d,%d)", tc.in, s, e, ok, tc.start, tc.end)
		}
	}
}

func TestAdmitLargestSourceStaysWithinBudgets(t *testing.T) {
	d := DefaultSourceLimits()
	big := bytes.Repeat([]byte("a\r\n"), sourceCeiling/3)
	doc, err := Admit(big, d)
	if err != nil {
		t.Fatalf("a source at the ceiling should be admitted: %v", err)
	}
	if doc.OwnedBufferBytes() > d.MaxOwnedBytes {
		t.Fatal("charge exceeds the limit")
	}
	if _, err := Admit(append(big, bytes.Repeat([]byte("a"), sourceCeiling-len(big)+1)...), d); err == nil {
		t.Fatal("one byte past the ceiling must be refused")
	}
}
