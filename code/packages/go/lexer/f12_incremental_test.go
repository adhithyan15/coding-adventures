package lexer

// F12 phase 1: resumable, one-token-at-a-time lexing
// ===================================================
//
// GrammarLexer.NextTokenInMode, Snapshot and Restore let a parser pull tokens
// one at a time and, when the grammar needs a different reading of the same
// text, rewind and lex one token in another mode. The properties under test,
// in order (they port the TypeScript and Rust regression shapes):
//
//  1. Equivalence. Pulling NextTokenInMode("") until EOF yields exactly
//     Tokenize's tokens, every field, for toy grammars, keywords, skip
//     patterns, F10 modes and the real grammars (see f12_alldiff_test.go
//     for every grammar under code/grammars).
//  2. Determinism. Restore(s) and lexing again gives the same tokens,
//     however far the lexer has moved since, from any snapshot.
//  3. Containment. A mode override applies to one token only.
//  4. Deferred errors. Text that matches nothing becomes one LEX_ERROR token
//     (one character, or a whole reserved word) and the stream ends there:
//     EOF until a restore, which keeps lexing linear.
//  5. Rollback. Any error leaves the lexer exactly where it was.
//  6. O(1) snapshots. Snapshots share the group stack instead of copying it.
//  7. Refusal. Whole-stream features, foreign snapshots, unknown modes and
//     mixing with Tokenize are errors, never a silently different lexing.

import (
	"errors"
	"fmt"
	"math/rand"
	"reflect"
	"runtime"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"
	"unicode/utf8"
	"unsafe"
)

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

func compileSrc(tb testing.TB, tokens string) *Compiled {
	tb.Helper()
	c, err := Compile(mustGrammar(tb, tokens))
	if err != nil {
		tb.Fatal(err)
	}
	return c
}

// pullUntilEOF pulls tokens until EOF (inclusive) or the first error. Every
// call that is not EOF consumes at least one byte, so a correct lexer needs
// at most len(source)+1 calls; more means it is stuck.
func pullUntilEOF(l *GrammarLexer) ([]Token, error) {
	var out []Token
	for i := 0; i <= len(l.source)+1; i++ {
		tok, err := l.NextTokenInMode("")
		if err != nil {
			return out, err
		}
		out = append(out, tok)
		if tok.Type == TokenEOF {
			return out, nil
		}
	}
	return out, fmt.Errorf("no EOF after %d calls", len(l.source)+2)
}

func mustPull(tb testing.TB, l *GrammarLexer) []Token {
	tb.Helper()
	out, err := pullUntilEOF(l)
	if err != nil {
		tb.Fatal(err)
	}
	return out
}

func mustNext(tb testing.TB, l *GrammarLexer, mode string) Token {
	tb.Helper()
	tok, err := l.NextTokenInMode(mode)
	if err != nil {
		tb.Fatalf("NextTokenInMode(%q): %v", mode, err)
	}
	return tok
}

func mustSnapshot(tb testing.TB, l *GrammarLexer) LexerSnapshot {
	tb.Helper()
	s, err := l.Snapshot()
	if err != nil {
		tb.Fatal(err)
	}
	return s
}

func mustRestore(tb testing.TB, l *GrammarLexer, s LexerSnapshot) {
	tb.Helper()
	if err := l.Restore(s); err != nil {
		tb.Fatal(err)
	}
}

func typeNames(tokens []Token) []string {
	out := make([]string, len(tokens))
	for i, t := range tokens {
		out[i] = t.TypeName
	}
	return out
}

// checkPullMatchesTokenize is the equivalence property. When Tokenize
// succeeds, the pulled stream must equal its output. When Tokenize fails on
// text that matches nothing (or a reserved word), the pulled stream must be
// Tokenize's tokens up to the failure, one LEX_ERROR exactly where Tokenize
// reported the error, and EOF. When it fails for another reason (a rule that
// matched the empty string), pulling fails with the same error after the
// same tokens.
func checkPullMatchesTokenize(c *Compiled, src string) error {
	whole, werr := c.Tokenize(src)
	pulled, perr := pullUntilEOF(c.NewLexer(src))
	if werr == nil {
		if perr != nil {
			return fmt.Errorf("pull failed where Tokenize succeeded: %v", perr)
		}
		if !reflect.DeepEqual(pulled, whole) {
			return fmt.Errorf("pulled tokens differ:\n pulled %v\n whole  %v", pulled, whole)
		}
		return nil
	}
	var le *LexError
	if !errors.As(werr, &le) {
		return fmt.Errorf("Tokenize returned a non-LexError: %v", werr)
	}
	// The tokens Tokenize produced before failing (white-box: the public
	// API drops them).
	partial, _ := c.newLexer(src).tokenizeStandardInto(nil)
	if perr != nil {
		if perr.Error() != werr.Error() {
			return fmt.Errorf("pull error %q, Tokenize error %q", perr, werr)
		}
		if !reflect.DeepEqual(pulled, partial) {
			return fmt.Errorf("tokens before the error differ:\n pulled %v\n whole  %v", pulled, partial)
		}
		return nil
	}
	if len(pulled) != len(partial)+2 {
		return fmt.Errorf("want %d tokens + LEX_ERROR + EOF, pulled %v (Tokenize: %v)", len(partial), pulled, werr)
	}
	if !reflect.DeepEqual(pulled[:len(partial)], partial) {
		return fmt.Errorf("tokens before the LEX_ERROR differ:\n pulled %v\n whole  %v", pulled, partial)
	}
	bad, eof := pulled[len(partial)], pulled[len(partial)+1]
	if bad.Type != TokenLexError || bad.TypeName != LexErrorTypeName || bad.Line != le.Line || bad.Column != le.Column {
		return fmt.Errorf("want LEX_ERROR at %d:%d (%v), got %v", le.Line, le.Column, werr, bad)
	}
	if eof.Type != TokenEOF {
		return fmt.Errorf("the stream did not end after the LEX_ERROR: %v", eof)
	}
	// Its text: the whole reserved word Tokenize names, or the one
	// character (one byte, if not UTF-8) Tokenize stopped at.
	wantValue := ""
	if _, err := fmt.Sscanf(le.Message, "Reserved keyword %q cannot be used as an identifier", &wantValue); err != nil {
		work := c.newLexer(src).source // lowercased for case-insensitive grammars
		rest := work[offsetOf(work, bad):]
		_, size := utf8.DecodeRuneInString(rest)
		wantValue = rest[:size]
	}
	if bad.Value != wantValue {
		return fmt.Errorf("LEX_ERROR text %q, want %q (%v)", bad.Value, wantValue, werr)
	}
	return nil
}

// offsetOf is the byte offset of a token of src, from its line and column
// (columns count bytes).
func offsetOf(src string, tok Token) int {
	off := 0
	for line := 1; line < tok.Line; line++ {
		off += strings.IndexByte(src[off:], '\n') + 1
	}
	return off + tok.Column - 1
}

// checkRestoresEverywhere records a snapshot before every token, then
// rewinds to some of them (all, or `picks` random ones) and checks that the
// continuation is the same stream again.
func checkRestoresEverywhere(c *Compiled, src string, r *rand.Rand, picks int) error {
	l := c.NewLexer(src)
	var snaps []LexerSnapshot
	var first []Token
	for i := 0; i <= len(src)+1; i++ {
		s, err := l.Snapshot()
		if err != nil {
			return err
		}
		snaps = append(snaps, s)
		tok, err := l.NextTokenInMode("")
		if err != nil {
			return nil // a hard error: checkPullMatchesTokenize covers it
		}
		first = append(first, tok)
		if tok.Type == TokenEOF {
			break
		}
	}
	order := make([]int, len(snaps))
	for i := range order {
		order[i] = len(snaps) - 1 - i // last to first
	}
	if r != nil {
		r.Shuffle(len(order), func(i, j int) { order[i], order[j] = order[j], order[i] })
		if picks < len(order) {
			order = order[:picks]
		}
	}
	for _, i := range order {
		if err := l.Restore(snaps[i]); err != nil {
			return err
		}
		rest, err := pullUntilEOF(l)
		if err != nil {
			return err
		}
		if !reflect.DeepEqual(rest, first[i:]) {
			return fmt.Errorf("from token %d:\n got  %v\n want %v", i, rest, first[i:])
		}
	}
	return nil
}

// slashGrammar is the classic ambiguity: is `/` a regular expression or a
// division? The default mode guesses REGEX; `div` reads SLASH. With
// transitions, a NAME switches to `div` (a flat mode that inherits the
// default rules) and an EQUALS switches back.
func slashGrammar(tb testing.TB, withTransitions bool) *Compiled {
	src := "NAME = /[A-Za-z_][A-Za-z0-9_]*/\n" +
		"NUMBER = /[0-9]+/\n" +
		"REGEX = /\\/[^\\/\\n]+\\//\n" +
		"SLASH = /\\//\n" +
		"EQUALS = /=/\n" +
		"skip:\n  WS = /[ \\t]+/\n" +
		"group div:\n  SLASH = /\\//\n"
	if withTransitions {
		src += "transitions:\n  on NAME -> set-mode div\n  on EQUALS -> set-mode default\n"
	}
	return compileSrc(tb, src)
}

// plainTokens has no skip patterns: the built-in whitespace rule and the
// built-in NEWLINE apply.
const plainTokens = "NAME = /[a-z]+/\nNUMBER = /[0-9]+/\nPLUS = \"+\"\n"

// skipTokens has skip patterns with comments, keywords, an alias, a context
// keyword, string escapes and brackets.
const skipTokens = "NAME = /[a-zA-Z_][a-zA-Z0-9_]*/\n" +
	"NUMBER = /[0-9]+/\n" +
	"STRING_DQ = /\"([^\"\\\\]|\\\\.)*\"/ -> STRING\n" +
	"EQUALS = \"=\"\n" +
	"LPAREN = \"(\"\n" +
	"RPAREN = \")\"\n" +
	"keywords:\n  if\n  return\n" +
	"context_keywords:\n  async\n" +
	"skip:\n  WS = /[ \\t]+/\n  COMMENT = /#[^\\n]*/\n  NL = /\\n/\n"

// nestTokens pushes an exclusive group at every "(" and pops at ")", so the
// group stack grows with the nesting depth.
const nestTokens = "LPAREN = \"(\"\nNAME = /[a-z]+/\n" +
	"skip:\n  WS = /[ ]+/\n" +
	"group inner:\n  LPAREN = \"(\"\n  RPAREN = \")\"\n  NAME = /[a-z]+/\n  QUOTE = /'[^']*'/\n" +
	"transitions:\n  on LPAREN -> push inner\n  on RPAREN -> pop\n"

// ---------------------------------------------------------------------------
// 1. Equivalence with Tokenize
// ---------------------------------------------------------------------------

func TestF12PullingUntilEOFReproducesTokenize(t *testing.T) {
	cases := []struct {
		name    string
		c       *Compiled
		sources []string
	}{
		{"plain", compileSrc(t, plainTokens), []string{"", "a \t b\r\nc + 12\n", "\n\nx\n", "a ! b"}},
		{"skip", compileSrc(t, skipTokens), []string{
			"if x = \"a\\nb\" # note\n  return (async)", "async(1)\n", "x = \"open"}},
		{"slash toy", slashGrammar(t, true), []string{"a / b / c", "x = /b/ / 2", "= /b/", "a é"}},
		{"nested push/pop", compileSrc(t, nestTokens), []string{"a (b (c) 'q (') d", "((((x))))", "(a ) )"}},
		{"case-insensitive", compileSrc(t, "# @case_insensitive true\nNAME = /[a-z]+/\nSTRING = /'[^']*'/\nkeywords:\n  select\nskip:\n  WS = /[ ]+/\n"),
			[]string{"SELECT 'Alice' from", "Select x"}},
		{"python.tokens (no indentation mode)", compileTokenGrammar(t, "python/python.tokens"), []string{
			"def f(x):\n    return x + 1 # c\n", "if a == \"s\\n\": b = [1, 2]\n"}},
		{"ts5.8 (F10 modes)", compileTokenGrammar(t, "typescript/ts5.8.tokens"), []string{
			"let x: number = a / b;\nconst s = `plain`; // c\n",
			"const r = a / b / c; x = /ab+c/g.test(s);",
			"if (x) /re/.exec(y); else z = w / 3; // done\n/* c */ q",
			"a = b\n/hi/g.exec(c).map(d);",
		}},
		{"es2025 (F10 modes)", compileTokenGrammar(t, "ecmascript/es2025.tokens"), []string{
			"const r = a / b / c;",
			"x = /ab+c/g.test(s);",
			"const t = `plain` / 2;\nreturn t;",
			"`a${b}c`",
			"if (x) /re/.exec(y); else z = w / 3; // done\n/* c */ q",
			"#!/usr/bin/env node\nlet big = 0x1Fn + 1_000n;",
		}},
		{"strace (F10 modes)", compileTokenGrammar(t, "strace/strace.tokens"), straceLikeLines},
	}
	for _, tc := range cases {
		for _, src := range tc.sources {
			if err := checkPullMatchesTokenize(tc.c, src); err != nil {
				t.Errorf("%s %q: %v", tc.name, src, err)
			}
		}
	}
}

func TestF12KeepsReturningEOFAfterTheEnd(t *testing.T) {
	c := slashGrammar(t, false)
	l := c.NewLexer("a ")
	if got := mustNext(t, l, ""); got.TypeName != "NAME" {
		t.Fatalf("got %v", got)
	}
	for i := 0; i < 3; i++ {
		eof := mustNext(t, l, "")
		if eof.Type != TokenEOF || eof.Line != 1 || eof.Column != 3 {
			t.Fatalf("call %d: %v", i, eof)
		}
	}
	empty := c.NewLexer("")
	for i := 0; i < 2; i++ {
		if got := mustNext(t, empty, ""); got.Type != TokenEOF {
			t.Fatalf("empty source: %v", got)
		}
	}
}

// ---------------------------------------------------------------------------
// 2. Snapshot and Restore
// ---------------------------------------------------------------------------

func TestF12RestoringAnySnapshotReproducesTheRestOfTheStream(t *testing.T) {
	cases := []struct {
		c   *Compiled
		src string
	}{
		{slashGrammar(t, true), "a / b = /re/ x / 2"},
		{compileSrc(t, nestTokens), "a (b (c (d) 'q') e) f"},
		{compileSrc(t, skipTokens), "if x = \"a\\nb\" # note\n  return (async)"},
		{compileTokenGrammar(t, "typescript/ts5.8.tokens"), "const r = a / b / c; x = /ab+c/g.test(s);\nlet s = `t`;"},
		{compileTokenGrammar(t, "ecmascript/es2025.tokens"), "if (x) /re/.exec(y); else z = w / 3; // done\n/* c */ q"},
	}
	for _, tc := range cases {
		if err := checkRestoresEverywhere(tc.c, tc.src, nil, 0); err != nil {
			t.Errorf("%q: %v", tc.src, err)
		}
	}
}

func TestF12RandomRestorePoints(t *testing.T) {
	r := rand.New(rand.NewSource(12))
	ts := compileTokenGrammar(t, "typescript/ts5.8.tokens")
	nest := compileSrc(t, nestTokens)
	tsSamples := []string{
		"const r = a / b / c; x = /ab+c/g.test(s);",
		"function g(p, q) { return p.map((v) => v * 2 + q) / 3; } // done\n",
		"let x: number = a / b;\nconst s = `plain`; // c\n",
	}
	for i := 0; i < 40; i++ {
		src := mutate(r, tsSamples[r.Intn(len(tsSamples))])
		if err := checkRestoresEverywhere(ts, src, r, 6); err != nil {
			t.Fatalf("ts5.8 %q: %v", src, err)
		}
		nested := mutate(r, "a (b (c (d) 'q') e) f ((g))")
		if err := checkRestoresEverywhere(nest, nested, r, 6); err != nil {
			t.Fatalf("nest %q: %v", nested, err)
		}
	}
}

func TestF12ASnapshotCarriesModesBracketsAndPosition(t *testing.T) {
	c := compileSrc(t, nestTokens)
	l := c.NewLexer("a (b (c")
	for i := 0; i < 4; i++ { // a ( b (
		mustNext(t, l, "")
	}
	s := mustSnapshot(t, l)
	if got, want := modeNames(l.modes), []string{"default", "inner", "inner"}; !reflect.DeepEqual(got, want) {
		t.Fatalf("modes %v, want %v", got, want)
	}
	if l.BracketDepth("paren") != 2 || s.Offset() != 6 || l.Offset() != 6 {
		t.Fatalf("depth %d, offsets %d/%d", l.BracketDepth("paren"), s.Offset(), l.Offset())
	}
	mustPull(t, l)
	mustRestore(t, l, s)
	if got := modeNames(l.modes); !reflect.DeepEqual(got, []string{"default", "inner", "inner"}) {
		t.Fatalf("restored modes %v", got)
	}
	if l.BracketDepth("paren") != 2 || l.Offset() != 6 || l.line != 1 || l.column != 7 {
		t.Fatalf("restored depth %d, offset %d, at %d:%d", l.BracketDepth("paren"), l.Offset(), l.line, l.column)
	}
}

func TestF12ACopiedSnapshotRestoresLikeTheOriginal(t *testing.T) {
	c := slashGrammar(t, true)
	l := c.NewLexer("a / b")
	mustNext(t, l, "") // NAME a -> set-mode div
	original := mustSnapshot(t, l)
	copied := original
	if got := mustNext(t, l, ""); got.TypeName != "SLASH" {
		t.Fatalf("got %v", got)
	}
	mustRestore(t, l, copied)
	// The active mode (div) came back with it.
	if got := mustNext(t, l, ""); got.TypeName != "SLASH" {
		t.Fatalf("after restore: %v", got)
	}
	mustRestore(t, l, original)
	if got := mustNext(t, l, ""); got.TypeName != "SLASH" {
		t.Fatalf("after restoring the original: %v", got)
	}
}

func TestF12ASnapshotIsImmutable(t *testing.T) {
	// The lexer pushes, pops and sets modes after the snapshot; the
	// snapshot's view of the stack and its continuation must not change.
	c := compileSrc(t, nestTokens)
	l := c.NewLexer("(a (b) (c ((d))) e)")
	mustNext(t, l, "")
	mustNext(t, l, "")
	s := mustSnapshot(t, l)
	before := modeNames(s.modes)
	nodesBefore := []modeNode{}
	for n := s.modes; n != nil; n = n.below {
		nodesBefore = append(nodesBefore, *n)
	}
	first := mustPull(t, l)
	for round := 0; round < 3; round++ {
		if got := modeNames(s.modes); !reflect.DeepEqual(got, before) {
			t.Fatalf("round %d: snapshot stack became %v, was %v", round, got, before)
		}
		i := 0
		for n := s.modes; n != nil; n = n.below {
			if *n != nodesBefore[i] {
				t.Fatalf("round %d: node %d changed", round, i)
			}
			i++
		}
		mustRestore(t, l, s)
		if got := mustPull(t, l); !reflect.DeepEqual(got, first) {
			t.Fatalf("round %d: %v, want %v", round, got, first)
		}
	}
}

func TestF12AnotherLexersSnapshotIsRefused(t *testing.T) {
	c := slashGrammar(t, false)
	l := c.NewLexer(" abc")
	own := mustSnapshot(t, l)
	other := c.NewLexer(" abc") // same grammar, same text, another lexer
	foreign := mustSnapshot(t, other)
	otherSource := c.NewLexer("zzzzzzzzzz")
	mustPull(t, otherSource)
	fromOtherSource := mustSnapshot(t, otherSource)
	for name, s := range map[string]LexerSnapshot{
		"another lexer":          foreign,
		"another source":         fromOtherSource,
		"the zero LexerSnapshot": {},
	} {
		if err := l.Restore(s); !errors.Is(err, ErrForeignSnapshot) {
			t.Fatalf("%s: err = %v", name, err)
		}
	}
	// The refusals changed nothing, and the genuine one still works.
	if got := mustNext(t, l, ""); got.Value != "abc" || got.Column != 2 {
		t.Fatalf("got %v", got)
	}
	mustRestore(t, l, own)
	if got := mustNext(t, l, ""); got.Value != "abc" || got.Column != 2 {
		t.Fatalf("after restore: %v", got)
	}
}

// ---------------------------------------------------------------------------
// 3. NextTokenInMode(mode) overrides one token
// ---------------------------------------------------------------------------

func TestF12LexesSlashAsDivisionOnlyWhenAsked(t *testing.T) {
	c := slashGrammar(t, false)
	guess := mustPull(t, c.NewLexer("a / b / c / d"))
	if got, want := typeNames(guess), []string{"NAME", "REGEX", "NAME", "SLASH", "NAME", "EOF"}; !reflect.DeepEqual(got, want) {
		t.Fatalf("guess %v", got)
	}

	l := c.NewLexer("a / b / c / d")
	mustNext(t, l, "")
	s := mustSnapshot(t, l)
	if got := mustNext(t, l, ""); got.TypeName != "REGEX" {
		t.Fatalf("got %v", got)
	}
	mustRestore(t, l, s)
	if got := mustNext(t, l, "div"); got.TypeName != "SLASH" || got.Value != "/" || got.Column != 3 {
		t.Fatalf("re-read: %v", got)
	}
	// The override did not leak: the next `/` is the default guess again.
	rest := mustPull(t, l)
	if got, want := typeNames(rest), []string{"NAME", "REGEX", "NAME", "EOF"}; !reflect.DeepEqual(got, want) || rest[1].Value != "/ c /" {
		t.Fatalf("rest %v", rest)
	}
}

func TestF12TransitionsRunAfterAnOverriddenToken(t *testing.T) {
	c := slashGrammar(t, true)
	l := c.NewLexer("= /x/ = y / z")
	mustNext(t, l, "")
	// Force the default-mode reading; the EQUALS that follows then sets
	// mode default and the NAME sets div, exactly as Tokenize would.
	if got := mustNext(t, l, "default"); got.TypeName != "REGEX" {
		t.Fatalf("got %v", got)
	}
	var rest []string
	for i := 0; i < 4; i++ {
		rest = append(rest, mustNext(t, l, "").TypeName)
	}
	if want := []string{"EQUALS", "NAME", "SLASH", "NAME"}; !reflect.DeepEqual(rest, want) {
		t.Fatalf("rest %v", rest)
	}
}

func TestF12RereadsARealGrammarInAnotherMode(t *testing.T) {
	// ts5.8's F10 table guesses SLASH after a NAME. A parser that needs a
	// regular expression there (`a⏎/hi/g` after ASI, say) re-reads the
	// same text in the default mode, and lexing goes on from after it.
	c := compileTokenGrammar(t, "typescript/ts5.8.tokens")
	l := c.NewLexer("a\n/hi/g.exec(c)")
	if a := mustNext(t, l, ""); a.TypeName != "NAME" {
		t.Fatalf("got %v", a)
	}
	// The snapshot sits before the newline: trivia belongs to the token
	// after it, so re-reading skips it again.
	s := mustSnapshot(t, l)
	guess := mustNext(t, l, "")
	mustRestore(t, l, s)
	reread := mustNext(t, l, "default")
	if guess.TypeName != "SLASH" || reread.TypeName != "REGEX" || reread.Value != "/hi/g" {
		t.Fatalf("guess %v, re-read %v", guess, reread)
	}
	if got := typeNames(mustPull(t, l)); !reflect.DeepEqual(got, []string{"DOT", "NAME", "LPAREN", "NAME", "RPAREN", "EOF"}) {
		t.Fatalf("rest %v", got)
	}
}

func TestF12AnUnknownModeIsRefused(t *testing.T) {
	c := slashGrammar(t, false)
	l := c.NewLexer("a")
	_, err := l.NextTokenInMode("nope")
	if !errors.Is(err, ErrUnknownMode) || !strings.HasSuffix(err.Error(), `"nope"`) {
		t.Fatalf("err = %v", err)
	}
	// Nothing was consumed.
	if got := mustNext(t, l, ""); got.Value != "a" {
		t.Fatalf("got %v", got)
	}
	// Refused before the stopped state is consulted, too.
	stopped := c.NewLexer("é")
	if got := mustNext(t, stopped, ""); got.Type != TokenLexError {
		t.Fatalf("got %v", got)
	}
	if _, err := stopped.NextTokenInMode("nope"); !errors.Is(err, ErrUnknownMode) {
		t.Fatalf("stopped: err = %v", err)
	}
}

// ---------------------------------------------------------------------------
// 4. Deferred errors and the stopped stream
// ---------------------------------------------------------------------------

func TestF12AnUnmatchedCharBecomesOneLexErrorAndEndsTheStream(t *testing.T) {
	c := slashGrammar(t, false)
	for _, tc := range []struct{ src, bad string }{
		{"a é b", "é"},
		{"a 😀 b", "😀"},
		{"a \xff b", "\xff"}, // not UTF-8: one byte
	} {
		l := c.NewLexer(tc.src)
		got := []Token{mustNext(t, l, ""), mustNext(t, l, ""), mustNext(t, l, "")}
		end := 3 + len(tc.bad)
		want := []Token{
			{Type: TokenName, Value: "a", Line: 1, Column: 1, TypeName: "NAME"},
			{Type: TokenLexError, Value: tc.bad, Line: 1, Column: 3, TypeName: LexErrorTypeName},
			{Type: TokenEOF, Line: 1, Column: end, TypeName: "EOF"},
		}
		if !reflect.DeepEqual(got, want) {
			t.Fatalf("%q:\n got  %v\n want %v", tc.src, got, want)
		}
		// EOF again, in any mode, at the same place: `b` is never lexed.
		for _, mode := range []string{"", "div", "default", ""} {
			if again := mustNext(t, l, mode); again != want[2] {
				t.Fatalf("%q mode %q: %v", tc.src, mode, again)
			}
		}
		if l.Offset() != end-1 {
			t.Fatalf("offset %d", l.Offset())
		}
		// Tokenize still fails on the same text, at the same place.
		_, err := c.Tokenize(tc.src)
		var le *LexError
		if !errors.As(err, &le) || le.Line != 1 || le.Column != 3 {
			t.Fatalf("Tokenize: %v", err)
		}
	}
}

func TestF12AReservedWordBecomesOneLexErrorToken(t *testing.T) {
	c := compileSrc(t, "NAME = /[a-z]+/\nskip:\n  WS = /[ ]+/\nreserved:\n  class\n")
	got := mustPull(t, c.NewLexer("class x"))
	want := []Token{
		{Type: TokenLexError, Value: "class", Line: 1, Column: 1, TypeName: LexErrorTypeName},
		{Type: TokenEOF, Line: 1, Column: 6, TypeName: "EOF"},
	}
	// The whole word is one token, so "lass" never reads as a NAME, and
	// the stream ends right after it.
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("got %v", got)
	}
	if _, err := c.Tokenize("class"); err == nil || !strings.Contains(err.Error(), `Reserved keyword "class"`) {
		t.Fatalf("Tokenize: %v", err)
	}
	if got := TokenLexError.String(); got != "LexError" {
		t.Fatalf("String() = %q", got)
	}
}

func TestF12RestoringBeforeALexErrorLexesOn(t *testing.T) {
	// `/` is a REGEX only in default mode and a SLASH only in the exclusive
	// `div` group, so `a / b` read in the default mode runs into a
	// LEX_ERROR that the `div` reading avoids.
	c := compileSrc(t, "NAME = /[a-z]+/\nREGEX = /\\/[^\\/\\n]+\\//\nskip:\n  WS = /[ ]+/\n"+
		"group div:\n  SLASH = \"/\"\n  NAME = /[a-z]+/\n")
	l := c.NewLexer("a / b")
	mustNext(t, l, "")
	before := mustSnapshot(t, l)
	if bad := mustNext(t, l, ""); bad.Type != TokenLexError || bad.Value != "/" {
		t.Fatalf("got %v", bad)
	}
	stopped := mustSnapshot(t, l)
	if got := mustNext(t, l, ""); got.Type != TokenEOF {
		t.Fatalf("got %v", got)
	}

	// The earlier snapshot clears the stop; the right reading goes on.
	mustRestore(t, l, before)
	if got := mustNext(t, l, "div"); got.TypeName != "SLASH" {
		t.Fatalf("got %v", got)
	}
	if got := typeNames(mustPull(t, l)); !reflect.DeepEqual(got, []string{"NAME", "EOF"}) {
		t.Fatalf("rest %v", got)
	}

	// A snapshot taken after the LEX_ERROR brings the stop back.
	mustRestore(t, l, stopped)
	if eof := mustNext(t, l, "div"); eof.Type != TokenEOF || eof.Column != 4 {
		t.Fatalf("got %v", eof)
	}
}

func TestF12AnUnterminatedLiteralDoesNotMakeLexingQuadratic(t *testing.T) {
	// Every `'` starts a string that never closes (each quote is escaped),
	// so a failed string attempt scans to the end of the source. Lexing on
	// after the first LEX_ERROR would rescan for every character. The
	// stream ends at the LEX_ERROR instead.
	for _, rel := range []string{"ecmascript/es2025.tokens", "typescript/ts5.8.tokens"} {
		c := compileTokenGrammar(t, rel)
		for _, unit := range []string{`'\`, `"\`} {
			src := strings.Repeat(unit, 100_000)
			started := time.Now()
			got := mustPull(t, c.NewLexer(src))
			elapsed := time.Since(started)
			t.Logf("%s %q x 100000: pulled to EOF in %v", rel, unit, elapsed)
			if names := typeNames(got); !reflect.DeepEqual(names, []string{LexErrorTypeName, "EOF"}) {
				t.Fatalf("%s %q: %v", rel, unit, names)
			}
			if elapsed > 2*time.Second {
				t.Fatalf("%s %q: %v", rel, unit, elapsed)
			}
		}
	}
}

// ---------------------------------------------------------------------------
// 5. Rollback on error
// ---------------------------------------------------------------------------

func TestF12AnErrorLeavesTheLexerWhereItWas(t *testing.T) {
	// OPT matches the empty string at `;`, which Tokenize reports as an
	// error. The step consumed the spaces before it; the failed call must
	// not keep them, nor anything else.
	c := compileSrc(t, "NAME = /[a-z]+/\nOPT = /b*/\n")
	_, whole := c.Tokenize("a  ;")
	l := c.NewLexer("a  ;")
	mustNext(t, l, "")
	entry := l.capture()
	for i := 0; i < 3; i++ {
		_, err := l.NextTokenInMode("")
		if err == nil || err.Error() != whole.Error() {
			t.Fatalf("call %d: err = %v, Tokenize: %v", i, err, whole)
		}
		if l.capture() != entry {
			t.Fatalf("call %d: state moved from %+v to %+v", i, entry, l.capture())
		}
	}
	if l.Offset() != 1 {
		t.Fatalf("offset %d", l.Offset())
	}
	// A different reading from the same place is still possible.
	if _, err := l.NextTokenInMode("default"); err == nil {
		t.Fatal("the default group has the same empty rule")
	}
}

// ---------------------------------------------------------------------------
// 6. Snapshots are O(1)
// ---------------------------------------------------------------------------

func TestF12SnapshotsShareTheGroupStack(t *testing.T) {
	const depth = 2_000
	const count = 100_000
	c := compileSrc(t, nestTokens)
	l := c.NewLexer(strings.Repeat("(", depth) + "x")
	for i := 0; i < depth; i++ {
		mustNext(t, l, "")
	}
	if l.modes.depth != depth+1 {
		t.Fatalf("depth %d", l.modes.depth)
	}

	// Sharing, not copying: every snapshot holds the lexer's own top node.
	for i := 0; i < 3; i++ {
		if s := mustSnapshot(t, l); s.modes != l.modes {
			t.Fatalf("snapshot %d copied the group stack", i)
		}
	}

	var m0, m1 runtime.MemStats
	runtime.GC()
	runtime.ReadMemStats(&m0)
	snaps := make([]LexerSnapshot, 0, count)
	started := time.Now()
	for i := 0; i < count; i++ {
		snaps = append(snaps, mustSnapshot(t, l))
	}
	elapsed := time.Since(started)
	runtime.GC()
	runtime.ReadMemStats(&m1)
	grew := int64(m1.HeapAlloc) - int64(m0.HeapAlloc)
	perSnapshot := unsafe.Sizeof(LexerSnapshot{})
	t.Logf("%d snapshots at depth %d: %v, heap +%.1f MB (%d bytes each)",
		count, depth, elapsed, float64(grew)/(1<<20), perSnapshot)
	// Copying the stack would cost count × depth × 16 bytes (3.2 GB); the
	// snapshots themselves are about 15 MB.
	if limit := int64(count) * int64(perSnapshot) * 2; grew > limit {
		t.Fatalf("heap grew %d bytes, more than %d", grew, limit)
	}
	for i := range snaps {
		if snaps[i].modes != l.modes {
			t.Fatalf("snapshot %d does not share the stack", i)
		}
	}
	// Restoring one is O(1) too, and it still lexes the deep stack right.
	mustRestore(t, l, snaps[count-1])
	if got := mustNext(t, l, ""); got.TypeName != "NAME" {
		t.Fatalf("got %v", got)
	}
	runtime.KeepAlive(snaps)
}

// ---------------------------------------------------------------------------
// 7. Refusals and the pre-tokenize hooks
// ---------------------------------------------------------------------------

func TestF12WholeStreamConfigurationsAreRefused(t *testing.T) {
	plain := slashGrammar(t, false)
	lexers := map[string]*GrammarLexer{
		"indentation":   compileSrc(t, "mode: indentation\nNAME = /[a-z]+/\n").NewLexer("x\n"),
		"python3.12":    compileTokenGrammar(t, "python/python3.12.tokens").NewLexer("x = 1\n"),
		"layout":        compileSrc(t, "mode: layout\nNAME = /[a-z]+/\n").NewLexer("x"),
		"callback":      plain.NewLexer("x"),
		"post-tokenize": plain.NewLexer("x"),
	}
	lexers["callback"].SetOnToken(func(Token, *LexerContext) {})
	lexers["post-tokenize"].AddPostTokenize(func(t []Token) []Token { return t })
	for name, l := range lexers {
		if _, err := l.NextTokenInMode(""); !errors.Is(err, ErrIncrementalUnsupported) {
			t.Errorf("%s: NextTokenInMode err = %v", name, err)
		}
		if _, err := l.Snapshot(); !errors.Is(err, ErrIncrementalUnsupported) {
			t.Errorf("%s: Snapshot err = %v", name, err)
		}
		if err := l.Restore(LexerSnapshot{}); !errors.Is(err, ErrIncrementalUnsupported) {
			t.Errorf("%s: Restore err = %v", name, err)
		}
		if l.incremental {
			t.Errorf("%s: a refusal started the incremental API", name)
		}
	}
	// A callback or hook registered after lexing started is refused too.
	late := plain.NewLexer("x y")
	s := mustSnapshot(t, late)
	late.SetOnToken(func(Token, *LexerContext) {})
	if err := late.Restore(s); !errors.Is(err, ErrIncrementalUnsupported) {
		t.Fatalf("late callback: %v", err)
	}
	late.SetOnToken(nil)
	mustRestore(t, late, s)
	late.AddPostTokenize(func(t []Token) []Token { return t })
	if _, err := late.NextTokenInMode(""); !errors.Is(err, ErrIncrementalUnsupported) {
		t.Fatalf("late hook: %v", err)
	}
}

func TestF12TokenizeAndTheIncrementalAPIExcludeEachOther(t *testing.T) {
	c := slashGrammar(t, false)
	g := mustGrammar(t, "NAME = /[a-z]+/\nskip:\n  WS = /[ ]+/\n")

	afterTokenize := NewGrammarLexer("a b", g)
	afterTokenize.Tokenize()
	if _, err := afterTokenize.NextTokenInMode(""); !errors.Is(err, ErrIncrementalAfterTokenize) {
		t.Fatalf("NextTokenInMode: %v", err)
	}
	if _, err := afterTokenize.Snapshot(); !errors.Is(err, ErrIncrementalAfterTokenize) {
		t.Fatalf("Snapshot: %v", err)
	}

	started := c.NewLexer("a b")
	mustNext(t, started, "")
	func() {
		defer func() {
			if r := recover(); r == nil || !strings.Contains(fmt.Sprint(r), ErrTokenizeAfterIncremental.Error()) {
				t.Fatalf("Tokenize after the incremental API: recover() = %v", r)
			}
		}()
		started.Tokenize()
	}()
	if _, err := started.tokenizeAll(); !errors.Is(err, ErrTokenizeAfterIncremental) {
		t.Fatalf("tokenizeAll: %v", err)
	}
	// Neither refusal disturbed the incremental cursor.
	if got := mustNext(t, started, ""); got.Value != "b" {
		t.Fatalf("got %v", got)
	}
}

func TestF12PreTokenizeHooksRunExactlyOnce(t *testing.T) {
	g := mustGrammar(t, "NAME = /[a-z]+/\nskip:\n  WS = /[ ]+/\n")
	calls := 0
	l := NewGrammarLexer("a", g)
	l.AddPreTokenize(func(s string) string {
		calls++
		return s + " b"
	})
	s := mustSnapshot(t, l)
	if got := mustNext(t, l, ""); got.Value != "a" {
		t.Fatalf("got %v", got)
	}
	mustRestore(t, l, s)
	// A fixed number of calls, not "until EOF": a hook that ran again would
	// grow the source every call and the stream would never end.
	var values []string
	for i := 0; i < 4; i++ {
		values = append(values, mustNext(t, l, "").Value)
	}
	if !reflect.DeepEqual(values, []string{"a", "b", "", ""}) || calls != 1 {
		t.Fatalf("values %q, %d hook calls", values, calls)
	}
}

func TestF12APanickingPreTokenizeHookStartsNothing(t *testing.T) {
	g := mustGrammar(t, "NAME = /[a-z]+/\n")
	l := NewGrammarLexer("a", g)
	l.AddPreTokenize(func(s string) string { return s + "b" })
	l.AddPreTokenize(func(string) string { panic("hook failed") })
	func() {
		defer func() { _ = recover() }()
		_, _ = l.NextTokenInMode("")
	}()
	// All hooks or none: the first hook's output was not kept.
	if l.incremental || l.source != "a" {
		t.Fatalf("incremental=%v source=%q", l.incremental, l.source)
	}
}

// ---------------------------------------------------------------------------
// Concurrency: lexers over one Compiled share its root nodes read-only
// ---------------------------------------------------------------------------

func TestF12ConcurrentLexersShareOneCompiledGrammar(t *testing.T) {
	c := compileTokenGrammar(t, "typescript/ts5.8.tokens")
	nest := compileSrc(t, nestTokens)
	src := "const r = a / b / c; x = /ab+c/g.test(s);\nlet s = `t`; (a) / 2"
	want, err := c.Tokenize(src)
	if err != nil {
		t.Fatal(err)
	}
	var wg sync.WaitGroup
	errs := make(chan error, 8)
	for g := 0; g < 8; g++ {
		wg.Add(1)
		go func(g int) {
			defer wg.Done()
			for i := 0; i < 20; i++ {
				if g%2 == 0 {
					if err := checkRestoresEverywhere(nest, "a (b (c) d) e", nil, 0); err != nil {
						errs <- err
						return
					}
					continue
				}
				got, err := pullUntilEOF(c.NewLexer(src))
				if err != nil || !reflect.DeepEqual(got, want) {
					errs <- fmt.Errorf("goroutine %d: %v", g, err)
					return
				}
				if _, err := c.Tokenize(src); err != nil {
					errs <- err
					return
				}
			}
		}(g)
	}
	wg.Wait()
	close(errs)
	for err := range errs {
		t.Error(err)
	}
}

// TestClaimSucceedsOnce: Claim reports true exactly once, even when many
// goroutines race for it, and claiming changes nothing about lexing.
func TestClaimSucceedsOnce(t *testing.T) {
	l := compileSrc(t, "NAME = /[a-z]+/\n").NewLexer("a b")
	var wins atomic.Int32
	var wg sync.WaitGroup
	for i := 0; i < 32; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if l.Claim() {
				wins.Add(1)
			}
		}()
	}
	wg.Wait()
	if wins.Load() != 1 || l.Claim() {
		t.Fatalf("claims won: %d", wins.Load())
	}
	if l.Offset() != 0 {
		t.Fatalf("claiming moved the lexer to %d", l.Offset())
	}
	if _, err := l.NextTokenInMode(""); err != nil {
		t.Fatalf("a claimed lexer still lexes: %v", err)
	}
}
