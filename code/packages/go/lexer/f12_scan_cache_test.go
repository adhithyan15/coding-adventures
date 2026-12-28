package lexer

// The F12 scan cache (grammar_lexer_f12_scan.go): rewinding never repeats a
// pattern scan. ScanCount is deterministic, so these tests count scans
// instead of timing them.

import (
	"strings"
	"testing"
)

// quoteTokens has a pattern (QS) that reads a whole run of letters looking
// for a closing quote before failing, behind a one-character token (Q).
const quoteTokens = "K = /k/\nX = /x/\nQS = /\"[a-z]*\"/\nQ = /\"/\nNAME = /[a-z]+/\nBANG = /!/\n" +
	"skip:\n  WS = /[ ]+/\ngroup m:\n  Y = /x/\n" +
	"transitions:\n  on K -> push zz\n"

func TestF12ScanCacheRewindingNeverRescans(t *testing.T) {
	c := compileSrc(t, quoteTokens)
	src := "x x \"" + strings.Repeat("a", 5000) + "! x"
	l := c.NewLexer(src)
	start := mustSnapshot(t, l)
	first := mustPull(t, l)
	scans := l.ScanCount()
	if scans == 0 {
		t.Fatal("no scans counted")
	}
	// Rewind to every token boundary, in every order, many times: the same
	// tokens come back and not one scan runs again.
	var marks []LexerSnapshot
	mustRestore(t, l, start)
	for {
		marks = append(marks, mustSnapshot(t, l))
		if mustNext(t, l, "").Type == TokenEOF {
			break
		}
	}
	for round := 0; round < 50; round++ {
		for i := len(marks) - 1; i >= 0; i-- {
			mustRestore(t, l, marks[i])
			rest := mustPull(t, l)
			if got, want := typeNames(rest), typeNames(first[i:]); strings.Join(got, " ") != strings.Join(want, " ") {
				t.Fatalf("round %d from %d: %v, want %v", round, i, got, want)
			}
		}
	}
	if got := l.ScanCount(); got != scans {
		t.Fatalf("rewinding rescanned: %d scans, then %d", scans, got)
	}
}

func TestF12ScanCacheCountsOneScanPerPositionAndMode(t *testing.T) {
	c := compileSrc(t, quoteTokens)
	l := c.NewLexer("x \"aa! x")
	s := mustSnapshot(t, l)
	mustNext(t, l, "")
	// x: one skip scan at 0 (no blank there), one token scan in default.
	if got := l.ScanCount(); got != 2 {
		t.Fatalf("after one token: %d scans, want 2", got)
	}
	mustRestore(t, l, s)
	if tok := mustNext(t, l, "m"); tok.TypeName != "Y" {
		t.Fatalf("mode m read %v", tok)
	}
	// The skip scan at 0 is reused; the token scan in m is new.
	if got := l.ScanCount(); got != 3 {
		t.Fatalf("after a re-read in m: %d scans, want 3", got)
	}
	mustRestore(t, l, s)
	mustNext(t, l, "m")
	mustRestore(t, l, s)
	mustNext(t, l, "")
	if got := l.ScanCount(); got != 3 {
		t.Fatalf("repeating both readings: %d scans, want 3", got)
	}
}

// An undeclared mode resolves to the default patterns, so it shares the
// default's cache entries: no group name bypasses the cache. (The Rust port
// needed reserved ids for undefined names to get this.)
func TestF12ScanCacheAnUndeclaredModeSharesTheDefaultEntries(t *testing.T) {
	c := compileSrc(t, quoteTokens)
	l := c.NewLexer("k \"" + strings.Repeat("a", 100) + "!")
	if tok := mustNext(t, l, ""); tok.TypeName != "K" {
		t.Fatalf("first token %v", tok)
	}
	if l.modes.mode != "zz" || l.modes.table != c.tables["default"] {
		t.Fatalf("pushed mode %q", l.modes.mode)
	}
	s := mustSnapshot(t, l)
	mustNext(t, l, "") // the quote, scanned in zz, which is the default table
	scans := l.ScanCount()
	mustRestore(t, l, s)
	if tok := mustNext(t, l, "default"); tok.TypeName != "Q" {
		t.Fatalf("default reading %v", tok)
	}
	if got := l.ScanCount(); got != scans {
		t.Fatalf("the default reading rescanned: %d then %d", scans, got)
	}
}

func TestF12ScanCacheIsNotUsedByTokenize(t *testing.T) {
	c := compileSrc(t, quoteTokens)
	l := c.newLexer("x \"aa! x")
	if _, err := l.tokenizeAll(); err != nil {
		t.Fatal(err)
	}
	if l.scans != nil || l.ScanCount() != 0 {
		t.Fatalf("Tokenize built a scan cache (%d scans)", l.ScanCount())
	}
}

// Errors found by a scan are found again from the cache: a rule that matches
// the empty string, and a skip pattern that does.
func TestF12ScanCacheReplaysEmptyMatchErrors(t *testing.T) {
	for _, src := range []string{"A = /a*/\nB = /b/\n", "B = /b/\nskip:\n  E = /c*/\n"} {
		c := compileSrc(t, src)
		l := c.NewLexer("b")
		var errs []string
		for i := 0; i < 3; i++ {
			s := mustSnapshot(t, l)
			_, err := l.NextTokenInMode("")
			if err != nil {
				errs = append(errs, err.Error())
			}
			mustRestore(t, l, s)
		}
		if len(errs) != 3 || errs[0] != errs[1] || errs[1] != errs[2] || !strings.Contains(errs[0], "matched the empty string") {
			t.Fatalf("%q: errors %q", src, errs)
		}
		if l.ScanCount() > 2 {
			t.Fatalf("%q: %d scans for one position", src, l.ScanCount())
		}
	}
}
