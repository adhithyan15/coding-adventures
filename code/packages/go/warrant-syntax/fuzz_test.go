package warrantsyntax

// ─────────────────────────────────────────────────────────────────────────────
// Fuzzing: invariants that must hold for every input
//
// The differential test shows agreement on chosen inputs. Fuzzing asks a
// different question: for *any* bytes, does the reader stay inside its own
// rules? Every property below is checked on every generated input:
//
//  1. no panic, whatever the bytes;
//  2. admission accepts exactly the inputs that are bounded, valid UTF-8,
//     BOM-free, NUL-free and free of lone CRs;
//  3. the normalized text is the original with each CRLF folded;
//  4. every token lies inside the text, in order, and maps back to the
//     original;
//  5. a real token's text is the text it spans (text literals: the inside of
//     the quotes), and a synthetic token is empty and zero-width;
//  6. INDENT and DEDENT balance by the end of the file; and
//  7. the token count stays within the budget.
//
// `go test` runs the seeds below as ordinary tests. `go test -fuzz=.` keeps
// generating new inputs.
// ─────────────────────────────────────────────────────────────────────────────

import (
	"bytes"
	"os"
	"path/filepath"
	"testing"
	"unicode/utf8"
)

func addSeeds(f *testing.F) {
	for _, s := range []string{
		"", "a", "a\n  b\nc", "a\r\nb", "\xEF\xBB\xBF", "\x00", "\r", "\t a", "f(\n\t)",
		`"unterminated`, `b"`, "0x", "5u", "a\n  b\n c", "--", "≤≥", "\"\\\xC3\xA9\"",
	} {
		f.Add([]byte(s))
	}
	// The shared fixture inputs are good seeds too, when they are present.
	entries, _ := os.ReadDir(filepath.Join(fixtureDir, "inputs"))
	for _, e := range entries {
		if b, err := os.ReadFile(filepath.Join(fixtureDir, "inputs", e.Name())); err == nil {
			f.Add(b)
		}
	}
}

func admissible(src []byte) bool {
	if len(src) > sourceCeiling || !utf8.Valid(src) || bytes.HasPrefix(src, []byte("\xEF\xBB\xBF")) {
		return false
	}
	for i, b := range src {
		if b == 0 || b == '\r' && (i+1 >= len(src) || src[i+1] != '\n') {
			return false
		}
	}
	return true
}

func FuzzAdmitAndCapture(f *testing.F) {
	addSeeds(f)
	f.Fuzz(func(t *testing.T, src []byte) {
		doc, err := Admit(src, DefaultSourceLimits())
		if (err == nil) != admissible(src) {
			t.Fatalf("admission %v disagrees with the rules for % x", err, src)
		}
		if err != nil {
			se := err.(*SourceError)
			if se.Range != nil && (se.Range.Start < 0 || se.Range.End > len(src) || se.Range.Start >= se.Range.End) {
				t.Fatalf("bad error range %+v for %d bytes", *se.Range, len(src))
			}
			return
		}
		if want := bytes.ReplaceAll(src, []byte("\r\n"), []byte("\n")); doc.Normalized() != string(want) {
			t.Fatal("normalized text is not the CRLF-folded original")
		}

		limits := DefaultLayoutLimits()
		tokens, err := CaptureLayout(doc, limits)
		if err != nil {
			le := err.(*LayoutError)
			if le.Range != nil && (le.Range.Start < 0 || le.Range.End > len(src)) {
				t.Fatalf("bad layout error range %+v", *le.Range)
			}
			return
		}
		if len(tokens) > limits.MaxTokens {
			t.Fatal("token budget exceeded without an error")
		}
		text := doc.Normalized()
		last, depth := 0, 0
		for i, tok := range tokens {
			if tok.Start < last || tok.End < tok.Start || tok.End > len(text) {
				t.Fatalf("token %d [%d,%d) out of order or bounds", i, tok.Start, tok.End)
			}
			last = tok.Start
			if _, ok := tok.OriginalSpan(doc); !ok {
				t.Fatalf("token %d does not map back", i)
			}
			switch {
			case tok.Synthetic:
				if tok.Text != "" || tok.Start != tok.End {
					t.Fatalf("synthetic token %d has width or text", i)
				}
				if tok.Kind == TokenIndent {
					depth++
				} else if tok.Kind == TokenDedent {
					depth--
				}
				if depth < 0 {
					t.Fatal("DEDENT without a matching INDENT")
				}
			case tok.Kind == TokenText:
				span := text[tok.Start:tok.End]
				if len(span) < 1 || span[0] != '"' || !bytes.Contains([]byte(span), []byte(tok.Text)) {
					t.Fatalf("text token %d %q does not sit in %q", i, tok.Text, span)
				}
			default:
				if tok.Text != text[tok.Start:tok.End] || tok.Start == tok.End {
					t.Fatalf("token %d text %q is not its span", i, tok.Text)
				}
			}
		}
		if depth != 0 {
			t.Fatalf("%d blocks left open at end of file", depth)
		}
	})
}
