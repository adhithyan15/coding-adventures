package logtext

import (
	"strings"
	"testing"
)

func TestInert(t *testing.T) {
	for in, want := range map[string]string{
		"go/logic-gates":       "go/logic-gates",
		"a\n::error::x":        `a\n:\:error:\:x`,
		"a\r::stop-commands::": `a\r:\:stop-commands:\:`,
		"##[error]x":           `##\[error]x`,
		"###[x":                `###\[x`,
		":::":                  `:\:\:`,
		"::::":                 `:\:\:\:`,
	} {
		if got := Inert(in); got != want {
			t.Errorf("Inert(%q) = %q, want %q", in, got, want)
		}
	}
}

// Every short string over the dangerous alphabet, so no overlap is missed.
func TestInertLeavesNoCommandSequence(t *testing.T) {
	const alphabet = ":#[\r\n a"
	words := []string{""}
	for length := 0; length < 6; length++ {
		var next []string
		for _, w := range words {
			for _, c := range alphabet {
				s := w + string(c)
				next = append(next, s)
				got := Inert(s)
				if strings.Contains(got, "::") || strings.Contains(got, "##[") || strings.ContainsAny(got, "\r\n") {
					t.Fatalf("Inert(%q) = %q", s, got)
				}
			}
		}
		words = next
	}
}
