package warrantsyntax

import (
	"errors"
	"fmt"
	"strings"
	"testing"
)

// capture runs both stages with default source limits and the given layout
// limits, and renders the tokens compactly: synthetic tokens by name, real
// tokens as kind:text.
func capture(t *testing.T, src string, limits LayoutLimits) (string, LayoutErrorKind) {
	t.Helper()
	doc, err := Admit([]byte(src), DefaultSourceLimits())
	if err != nil {
		t.Fatalf("admit: %v", err)
	}
	tokens, err := CaptureLayout(doc, limits)
	if err != nil {
		var le *LayoutError
		if !errors.As(err, &le) {
			t.Fatalf("CaptureLayout returned %T", err)
		}
		return "", le.Kind
	}
	parts := make([]string, len(tokens))
	for i, tok := range tokens {
		if tok.Synthetic {
			parts[i] = strings.ToUpper(tok.Kind.String())
		} else {
			parts[i] = tok.Kind.String() + ":" + tok.Text
		}
	}
	return strings.Join(parts, " "), 0
}

func TestLayoutShapes(t *testing.T) {
	d := DefaultLayoutLimits()
	for _, tc := range []struct{ src, want string }{
		{"", ""},
		{"a", "word:a NEWLINE"},
		{"a\n  b\nc\n", "word:a NEWLINE INDENT word:b NEWLINE DEDENT word:c NEWLINE"},
		{"a\n  b\n    c\n", "word:a NEWLINE INDENT word:b NEWLINE INDENT word:c NEWLINE DEDENT DEDENT"},
		{"f(a,\n b)\nc", "word:f symbol:( word:a symbol:, word:b symbol:) NEWLINE word:c NEWLINE"},
		{"x -> y :: z", "word:x symbol:-> word:y symbol::: word:z NEWLINE"},
		{`s = "a\"b"`, `word:s symbol:= text:a\"b NEWLINE`},
		{`b"0f" 7u8 0xFFu16`, `bytes:b"0f" number:7u8 number:0xFFu16 NEWLINE`},
		{"a -- note", "word:a NEWLINE"},
		{"≤", "symbol:≤ NEWLINE"},
	} {
		got, kind := capture(t, tc.src, d)
		if kind != 0 || got != tc.want {
			t.Errorf("%q:\n got  %s (err %v)\n want %s", tc.src, got, kind, tc.want)
		}
	}
}

func TestLayoutLimits(t *testing.T) {
	d := DefaultLayoutLimits()
	for _, bad := range []LayoutLimits{
		{0, d.MaxIndentDepth, d.MaxScanWork},
		{tokenCeiling + 1, d.MaxIndentDepth, d.MaxScanWork},
		{d.MaxTokens, 0, d.MaxScanWork},
		{d.MaxTokens, indentDepthCeiling + 1, d.MaxScanWork},
		{d.MaxTokens, d.MaxIndentDepth, 0},
		{d.MaxTokens, d.MaxIndentDepth, layoutWorkCeiling + 1},
	} {
		if _, kind := capture(t, "a", bad); kind != LayoutInvalidLimits {
			t.Errorf("%+v: got %v, want InvalidLimits", bad, kind)
		}
	}
	// The ceilings themselves are allowed.
	if _, kind := capture(t, "a", LayoutLimits{tokenCeiling, indentDepthCeiling, layoutWorkCeiling}); kind != 0 {
		t.Errorf("ceilings refused: %v", kind)
	}

	// "a b" makes three tokens: two words and the final NEWLINE.
	if _, kind := capture(t, "a b", LayoutLimits{3, d.MaxIndentDepth, d.MaxScanWork}); kind != 0 {
		t.Errorf("exactly enough tokens refused: %v", kind)
	}
	if _, kind := capture(t, "a b", LayoutLimits{2, d.MaxIndentDepth, d.MaxScanWork}); kind != LayoutTokenBudget {
		t.Errorf("token budget: got %v", kind)
	}

	// Depth: the stack starts with one entry, so a limit of 2 allows one
	// indented block and refuses a second.
	if _, kind := capture(t, "a\n b\n", LayoutLimits{d.MaxTokens, 2, d.MaxScanWork}); kind != 0 {
		t.Errorf("depth at limit refused: %v", kind)
	}
	if _, kind := capture(t, "a\n b\n  c\n", LayoutLimits{d.MaxTokens, 2, d.MaxScanWork}); kind != LayoutIndentDepth {
		t.Errorf("depth over limit: got %v", kind)
	}

	// Work: "ab" costs 2 (the text) + 1 (one line) + 1 (one loop step, which
	// reads the whole word) = 4.
	if _, kind := capture(t, "ab", LayoutLimits{d.MaxTokens, d.MaxIndentDepth, 4}); kind != 0 {
		t.Errorf("exact work refused: %v", kind)
	}
	if _, kind := capture(t, "ab", LayoutLimits{d.MaxTokens, d.MaxIndentDepth, 3}); kind != LayoutWork {
		t.Errorf("work: got %v", kind)
	}
	if _, kind := capture(t, "abcdef", LayoutLimits{d.MaxTokens, d.MaxIndentDepth, 5}); kind != LayoutWork {
		t.Errorf("up-front work: got %v", kind)
	}
}

func TestLayoutErrorsAreClosedAndQuiet(t *testing.T) {
	doc, _ := Admit([]byte("SECRET\n\tx\n"), DefaultSourceLimits())
	_, err := CaptureLayout(doc, DefaultLayoutLimits())
	le, ok := err.(*LayoutError)
	if !ok || le.Kind != LayoutTabInIndentation || strings.Contains(err.Error(), "SECRET") || le.Code() != "W0001" {
		t.Fatalf("got %v", err)
	}
	if le.Range == nil || *le.Range != (ByteRange{7, 8}) {
		t.Fatalf("range %v", le.Range)
	}
	for k := LayoutInvalidLimits; k <= LayoutInconsistentDedent; k++ {
		if k.String() == "Unknown" || k.message() == "unknown layout error" {
			t.Errorf("kind %d has no name", k)
		}
	}
	if LayoutErrorKind(0).String() != "Unknown" || LayoutErrorKind(0).message() != "unknown layout error" {
		t.Error("the zero kind must not borrow a real name")
	}
	for k := TokenIndent; k <= TokenText; k++ {
		if k.String() == "unknown" {
			t.Errorf("token kind %d has no name", k)
		}
	}
	if TokenKind(0).String() != "unknown" {
		t.Error("the zero token kind must not borrow a real name")
	}
}

// TestCaptureLayoutIsRepeatable checks that one document can be captured
// twice with identical results: no state survives between calls.
func TestCaptureLayoutIsRepeatable(t *testing.T) {
	doc, _ := Admit([]byte("a\n  b(\n c)\n    d\n"), DefaultSourceLimits())
	first, err1 := CaptureLayout(doc, DefaultLayoutLimits())
	second, err2 := CaptureLayout(doc, DefaultLayoutLimits())
	if err1 != nil || err2 != nil || fmt.Sprint(first) != fmt.Sprint(second) {
		t.Fatalf("captures differ: %v %v", err1, err2)
	}
}
