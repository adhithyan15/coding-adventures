package parser

// Tests for F12 phase 2: a GrammarParser fed by a lexer, which re-reads a
// token in another lexer mode when the grammar's relex rules say so.
//
// The toy language has the classic ambiguity: `/` may start a regular
// expression or be division. The toy lexer has no F10 transitions, so its
// first guess is always "regular expression" where one fits; the grammar's
// `relex:` rules correct it. Each property is tested with a negative control:
// the same input without the rule, or without the lazy source, fails. The
// tests follow the TypeScript port's tests/relex.test.ts and the Rust port's
// tests/relex.rs, so the three agree case by case.

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"reflect"
	"regexp"
	"sort"
	"strings"
	"testing"
	"time"

	grammartools "github.com/adhithyan15/coding-adventures/code/packages/go/grammar-tools"
	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
)

const relexTokens = `NAME = /[a-z]+/
NUMBER = /[0-9]+/
REGEX = /\/[^\/\n]+\//
SLASH = /\//
LPAREN = /\(/
RPAREN = /\)/
SEMI = /;/
skip:
  WS = /[ \t]+/
group div:
  SLASH = /\//
`

const relexRules = `program = { stmt } ;
stmt = expr SEMI ;
expr = term { SLASH term } ;
term = NAME | NUMBER | REGEX | LPAREN expr RPAREN ;
`

const relexDiv = "relex:\n  SLASH from REGEX in mode div\n"

func mustTokenGrammar(t testing.TB, src string) *grammartools.TokenGrammar {
	t.Helper()
	tg, err := grammartools.ParseTokenGrammar(src)
	if err != nil {
		t.Fatal(err)
	}
	return tg
}

func mustParserGrammar(t testing.TB, src string) *grammartools.ParserGrammar {
	t.Helper()
	pg, err := grammartools.ParseParserGrammar(src)
	if err != nil {
		t.Fatal(err)
	}
	return pg
}

func mustCompileLexer(t testing.TB, tg *grammartools.TokenGrammar) *lexer.Compiled {
	t.Helper()
	c, err := lexer.Compile(tg)
	if err != nil {
		t.Fatal(err)
	}
	return c
}

// lazyParser builds a lazy parser over source with the toy tokens.
func lazyParser(t testing.TB, source string, pg *grammartools.ParserGrammar) *GrammarParser {
	t.Helper()
	return NewGrammarParserWithLexer[lexer.LexerSnapshot](
		mustCompileLexer(t, mustTokenGrammar(t, relexTokens)).NewLexer(source), pg, Options{})
}

func parseLazily(t testing.TB, source string, pg *grammartools.ParserGrammar) (*ASTNode, error) {
	t.Helper()
	return lazyParser(t, source, pg).Parse()
}

// leaves lists the tokens of a tree as TYPE:value, left to right.
func leaves(n *ASTNode) []string {
	var out []string
	var walk func(*ASTNode)
	walk = func(n *ASTNode) {
		for _, ch := range n.Children {
			switch c := ch.(type) {
			case *ASTNode:
				walk(c)
			case lexer.Token:
				out = append(out, tokenTypeName(c)+":"+c.Value)
			}
		}
	}
	walk(n)
	return out
}

// mustLeaves(t)(parse()) is the leaves of a parse that must succeed.
func mustLeaves(t testing.TB) func(*ASTNode, error) []string {
	return func(ast *ASTNode, err error) []string {
		t.Helper()
		if err != nil {
			t.Fatal(err)
		}
		return leaves(ast)
	}
}

func wantLeaves(t testing.TB, got []string, want ...string) {
	t.Helper()
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("leaves\n got %q\nwant %q", got, want)
	}
}

func wantErr(t testing.TB, err error, cause error, text string) {
	t.Helper()
	if err == nil {
		t.Fatalf("want an error containing %q, got none", text)
	}
	if cause != nil && !errors.Is(err, cause) {
		t.Fatalf("want cause %v, got %v", cause, err)
	}
	if !strings.Contains(err.Error(), text) {
		t.Fatalf("want an error containing %q, got %v", text, err)
	}
}

// ---------------------------------------------------------------------------
// Relex on mismatch
// ---------------------------------------------------------------------------

func TestRelexReReadsARegexGuessAsDivision(t *testing.T) {
	pg := mustParserGrammar(t, relexDiv+relexRules)
	wantLeaves(t, mustLeaves(t)(parseLazily(t, "a / b / c;", pg)),
		"NAME:a", "SLASH:/", "NAME:b", "SLASH:/", "NAME:c", "SEMI:;")
}

func TestRelexKeepsTheRegexWhereTheGrammarWantsOne(t *testing.T) {
	pg := mustParserGrammar(t, relexDiv+relexRules)
	wantLeaves(t, mustLeaves(t)(parseLazily(t, "/re/; a / b;", pg)),
		"REGEX:/re/", "SEMI:;", "NAME:a", "SLASH:/", "NAME:b", "SEMI:;")
}

func TestRelexNegativeControlWithoutTheRule(t *testing.T) {
	if _, err := parseLazily(t, "a / b / c;", mustParserGrammar(t, relexRules)); err == nil {
		t.Fatal("parsed without the relex rule")
	}
}

func TestRelexNegativeControlFromATokenSlice(t *testing.T) {
	// The rule is there, but a token slice cannot be re-read.
	tokens := lexer.NewGrammarLexer("a / b / c;", mustTokenGrammar(t, relexTokens)).Tokenize()
	p := NewGrammarParser(tokens, mustParserGrammar(t, relexDiv+relexRules))
	if _, err := p.Parse(); err == nil {
		t.Fatal("a token slice was re-read")
	}
	if p.RelexStats() != (RelexStats{}) {
		t.Fatalf("token-slice stats %+v", p.RelexStats())
	}
}

// outcome is a parse's leaves, or its error text.
func outcome(ast *ASTNode, err error) string {
	if err != nil {
		return "error: " + err.Error()
	}
	return strings.Join(leaves(ast), " ")
}

func TestRelexParsesLikeTheTokenSliceWhenNothingNeedsReReading(t *testing.T) {
	pg := mustParserGrammar(t, relexRules)
	tg := mustTokenGrammar(t, relexTokens)
	for _, source := range []string{"a;", "(a);", "/re/; 1;", "(a) /re/;", "a b", "", "a;;", "(a"} {
		tokens := lexer.NewGrammarLexer(source, tg).Tokenize()
		want := outcome(NewGrammarParser(tokens, pg).Parse())
		if got := outcome(parseLazily(t, source, pg)); got != want {
			t.Errorf("%q\n lazy  %s\n slice %s", source, got, want)
		}
	}
}

func TestRelexRefusesPreParseHooks(t *testing.T) {
	p := lazyParser(t, "a;", mustParserGrammar(t, relexDiv+relexRules))
	p.AddPreParse(func(tokens []lexer.Token) []lexer.Token { return tokens })
	_, err := p.Parse()
	wantErr(t, err, ErrLazyPreParseHooks, "pre-parse hooks need the whole token list")

	// Options.PreParse too, through Compiled.
	p = NewGrammarParserWithLexer[lexer.LexerSnapshot](
		mustCompileLexer(t, mustTokenGrammar(t, relexTokens)).NewLexer("a;"),
		mustParserGrammar(t, relexDiv+relexRules),
		Options{PreParse: []PreParseHook{func(tokens []lexer.Token) []lexer.Token { return tokens }}})
	_, err = p.Parse()
	wantErr(t, err, ErrLazyPreParseHooks, "pre-parse hooks")
}

func TestRelexIsSingleUse(t *testing.T) {
	p := lazyParser(t, "a;", mustParserGrammar(t, relexDiv+relexRules))
	if _, err := p.Parse(); err != nil {
		t.Fatal(err)
	}
	_, err := p.Parse()
	wantErr(t, err, ErrLazyParserReused, "already ran")
	if got := NewGrammarParser(nil, mustParserGrammar(t, relexDiv+relexRules)).RelexStats(); got != (RelexStats{}) {
		t.Fatalf("stats of a token-slice parser: %+v", got)
	}
}

func TestRelexRunsPostParseHooks(t *testing.T) {
	p := lazyParser(t, "a / b;", mustParserGrammar(t, relexDiv+relexRules))
	p.AddPostParse(func(n *ASTNode) *ASTNode { n.RuleName = "hooked"; return n })
	ast, err := p.Parse()
	if err != nil || ast.RuleName != "hooked" {
		t.Fatalf("%v %v", ast, err)
	}
}

func TestRelexReportsACompileError(t *testing.T) {
	p := NewGrammarParserWithLexer[lexer.LexerSnapshot](
		mustCompileLexer(t, mustTokenGrammar(t, relexTokens)).NewLexer("a;"), nil, Options{})
	if _, err := p.Parse(); err == nil {
		t.Fatal("a nil grammar parsed")
	}
}

func TestRelexRefusesMalformedHandBuiltRules(t *testing.T) {
	base := mustParserGrammar(t, relexRules)
	for _, r := range []grammartools.RelexRule{
		{Target: "", From: []string{"REGEX"}, Mode: "div"},
		{Target: "SLASH", From: nil, Mode: "div"},
		{Target: "SLASH", From: []string{"REGEX"}, Mode: ""},
		{Target: "EOF", From: []string{"REGEX"}, Mode: "div"},
		{Target: "SLASH", From: []string{lexer.LexErrorTypeName}, Mode: "div"},
		{Target: "SLASH", From: []string{""}, Mode: "div"},
		{Target: "SLASH", From: []string{"SLASH"}, Mode: "div"},
	} {
		g := *base
		g.Relex = []grammartools.RelexRule{r}
		if _, err := CompileGrammar(&g); err == nil || !strings.Contains(err.Error(), "malformed relex rule") {
			t.Errorf("%+v: %v", r, err)
		}
	}
	// Control: a well-formed rule compiles, and one whose target the grammar
	// never expects is accepted and inert.
	g := *base
	g.Relex = []grammartools.RelexRule{{Target: "SLASH", From: []string{"REGEX"}, Mode: "div"},
		{Target: "UNUSED", From: []string{"NAME"}, Mode: "div"}}
	if _, err := CompileGrammar(&g); err != nil {
		t.Fatal(err)
	}
}

func TestRelexRulesArePartOfTheCachedGrammarsFingerprint(t *testing.T) {
	// Adding a relex rule to a grammar that was already used is noticed.
	pg := mustParserGrammar(t, relexRules)
	if _, err := parseLazily(t, "a / b / c;", pg); err == nil {
		t.Fatal("parsed without the rule")
	}
	pg.Relex = []grammartools.RelexRule{{Target: "SLASH", From: []string{"REGEX"}, Mode: "div"}}
	wantLeaves(t, mustLeaves(t)(parseLazily(t, "a / b / c;", pg)),
		"NAME:a", "SLASH:/", "NAME:b", "SLASH:/", "NAME:c", "SEMI:;")
	pg.Relex[0].Mode = "nope" // an in-place edit of the rule is noticed too
	_, err := parseLazily(t, "a / b / c;", pg)
	wantErr(t, err, ErrLexerFailed, "the lexer failed: ")
}

// ---------------------------------------------------------------------------
// Undo on backtrack
// ---------------------------------------------------------------------------

func TestRelexRestoresTheOriginalTokensForTheNextAlternative(t *testing.T) {
	// Alternative 1 re-reads `/b/` as SLASH NAME SLASH, then fails at `;`.
	// Alternative 2 needs the original REGEX; without undo it would see a
	// SLASH and fail.
	pg := mustParserGrammar(t, relexDiv+"program = NAME SLASH NAME SLASH NAME SEMI | NAME REGEX SEMI ;")
	wantLeaves(t, mustLeaves(t)(parseLazily(t, "a /b/ ;", pg)), "NAME:a", "REGEX:/b/", "SEMI:;")
}

func TestRelexUndoesReReadsInsideALookahead(t *testing.T) {
	pg := mustParserGrammar(t, relexDiv+"program = NAME & ( SLASH NAME ) REGEX SEMI ;")
	wantLeaves(t, mustLeaves(t)(parseLazily(t, "a /b/ ;", pg)), "NAME:a", "REGEX:/b/", "SEMI:;")
}

func TestRelexUndoesReReadsInsideANegativeLookahead(t *testing.T) {
	pg := mustParserGrammar(t, relexDiv+"program = NAME ! ( SLASH NUMBER ) REGEX SEMI ;")
	wantLeaves(t, mustLeaves(t)(parseLazily(t, "a /b/ ;", pg)), "NAME:a", "REGEX:/b/", "SEMI:;")
}

func TestRelexKeepsALeftRecursiveRulesTokensConsistentWhenGrowthStops(t *testing.T) {
	// `e` grows `e SLASH NUMBER`; the last growth attempt re-reads `/x/` and
	// then fails, so its re-read must be undone before the result is kept.
	pg := mustParserGrammar(t, relexDiv+"program = e REGEX SEMI ;\ne = e SLASH NUMBER | NAME ;")
	wantLeaves(t, mustLeaves(t)(parseLazily(t, "a / 1 /x/ ;", pg)),
		"NAME:a", "SLASH:/", "NUMBER:1", "REGEX:/x/", "SEMI:;")
}

func TestRelexUndoesAGrowthAttemptThatMatchesWithoutGrowing(t *testing.T) {
	// The seed of `e` is `NAME REGEX` (the first alternative's `& e` fails
	// against the left-recursion guard). The growth attempt takes the first
	// alternative, which re-reads `/x/` as SLASH and MATCHES, but ends where
	// the seed ended, so growth stops. Its re-read must still be undone, or
	// `program` would find NAME x where the seed left SEMI.
	pg := mustParserGrammar(t, relexDiv+"program = e SEMI ;\ne = & e NAME SLASH | NAME REGEX ;")
	c, err := CompileGrammar(pg)
	if err != nil {
		t.Fatal(err)
	}
	if !c.rules[c.byName["e"]].leftRec {
		t.Fatal("e is not in the growth loop, so this tests nothing")
	}
	p := lazyParser(t, "a /x/ ;", pg)
	wantLeaves(t, mustLeaves(t)(p.Parse()), "NAME:a", "REGEX:/x/", "SEMI:;")
	if p.RelexStats().Attempts != 1 {
		t.Fatalf("attempts %d: the growth attempt did not re-read", p.RelexStats().Attempts)
	}
}

func TestRelexUndoesASeparatorsReReadWhenNoElementFollows(t *testing.T) {
	// `.grammar` text cannot spell `{ x // sep }`, so build the rule.
	// list = { NAME // SLASH }+ ; rest = REGEX SEMI | SLASH NUMBER SLASH SEMI
	// On `a /1/;` the separator re-reads `/1/` as SLASH, then NUMBER is no
	// NAME, so the repetition stops; `rest` must see the original REGEX.
	tok := func(name string) grammartools.GrammarElement {
		return grammartools.RuleReference{Name: name, IsToken: true}
	}
	rule := func(name string) grammartools.GrammarElement { return grammartools.RuleReference{Name: name} }
	pg := &grammartools.ParserGrammar{
		Relex: []grammartools.RelexRule{{Target: "SLASH", From: []string{"REGEX"}, Mode: "div", LineNumber: 1}},
		Rules: []grammartools.GrammarRule{
			{Name: "program", Body: grammartools.Sequence{Elements: []grammartools.GrammarElement{rule("list"), rule("rest")}}},
			{Name: "list", Body: grammartools.SeparatedRepetition{Element: tok("NAME"), Separator: tok("SLASH"), AtLeastOne: true}},
			{Name: "rest", Body: grammartools.Alternation{Choices: []grammartools.GrammarElement{
				grammartools.Sequence{Elements: []grammartools.GrammarElement{tok("REGEX"), tok("SEMI")}},
				grammartools.Sequence{Elements: []grammartools.GrammarElement{tok("SLASH"), tok("NUMBER"), tok("SLASH"), tok("SEMI")}},
			}}},
		},
	}
	tokens := lexer.NewGrammarLexer("a /1/;", mustTokenGrammar(t, relexTokens)).Tokenize()
	fromSlice := mustLeaves(t)(NewGrammarParser(tokens, pg).Parse())
	wantLeaves(t, fromSlice, "NAME:a", "REGEX:/1/", "SEMI:;")
	wantLeaves(t, mustLeaves(t)(parseLazily(t, "a /1/;", pg)), fromSlice...)
}

// ---------------------------------------------------------------------------
// Memo invalidation
// ---------------------------------------------------------------------------

func TestRelexDoesNotReuseAResultComputedFromReplacedTokens(t *testing.T) {
	// Alternative 1 memoizes `w` at token 2 as NAME c (first guess: NAME a,
	// REGEX /b/, NAME c). Alternative 2 re-reads token 1, which makes token 2
	// NAME b. A stale memo entry would put `c` there.
	pg := mustParserGrammar(t, relexDiv+"program = NAME REGEX w NUMBER | NAME SLASH w SLASH w ;\nw = NAME ;")
	wantLeaves(t, mustLeaves(t)(parseLazily(t, "a /b/ c", pg)),
		"NAME:a", "SLASH:/", "NAME:b", "SLASH:/", "NAME:c")
}

// countingLexer counts NextTokenInMode calls, in total and by mode.
type countingLexer struct {
	*lexer.GrammarLexer
	calls  int
	byMode map[string]int
}

func (c *countingLexer) NextTokenInMode(mode string) (lexer.Token, error) {
	c.calls++
	if c.byMode == nil {
		c.byMode = map[string]int{}
	}
	c.byMode[mode]++
	return c.GrammarLexer.NextTokenInMode(mode)
}

func alternativesGrammar(t testing.TB, n int) *grammartools.ParserGrammar {
	names := make([]string, n)
	var rules strings.Builder
	for i := range names {
		names[i] = fmt.Sprintf("r%d", i)
		fmt.Fprintf(&rules, "%s = SLASH NUMBER ;\n", names[i])
	}
	return mustParserGrammar(t, relexDiv+"program = "+strings.Join(names, " | ")+" | REGEX ;\n"+rules.String())
}

func TestRelexPutsBackWhatAnUndoneReReadMadeStale(t *testing.T) {
	// Each alternative re-reads token 0 and fails. Its failure, memoized for
	// the original tokens, must survive the next alternative's re-read and
	// undo; otherwise work would repeat. The div reading of token 0 is lexed
	// once: every later peek, and every commit, reuses the cached reading.
	lx := &countingLexer{GrammarLexer: mustCompileLexer(t, mustTokenGrammar(t, relexTokens)).NewLexer("/b/")}
	p := NewGrammarParserWithLexer[lexer.LexerSnapshot](lx, alternativesGrammar(t, 30), Options{})
	wantLeaves(t, mustLeaves(t)(p.Parse()), "REGEX:/b/")
	if got := p.RelexStats().Attempts; got != 30 {
		t.Fatalf("attempts %d, want 30", got)
	}
	if got := lx.byMode["div"]; got != 1 {
		t.Fatalf("div lexed %d times, want 1", got)
	}
}

func TestRelexRestoresAStashedEntryOverANewerOne(t *testing.T) {
	// `w` at token 2 is memoized from the original tokens (NAME c) by the
	// first alternative's lookahead, invalidated by the second
	// alternative's re-read (which recomputes it as NAME b), and must come
	// back as NAME c when that re-read is undone for the third.
	pg := mustParserGrammar(t, relexDiv+
		"program = NAME REGEX & ( w ) NUMBER | NAME SLASH w SLASH NUMBER | NAME REGEX w ;\nw = NAME ;")
	p := lazyParser(t, "a /b/ c", pg)
	wantLeaves(t, mustLeaves(t)(p.Parse()), "NAME:a", "REGEX:/b/", "NAME:c")
	if got := p.RelexStats().Attempts; got != 1 {
		t.Fatalf("attempts %d, want 1", got)
	}
}

// ---------------------------------------------------------------------------
// Deferred lexing errors
// ---------------------------------------------------------------------------

func TestRelexNeverMatchesALexErrorByTypeOrLiteral(t *testing.T) {
	for _, g := range []string{`program = NAME "@" NAME ;`, "program = NAME LEX_ERROR NAME ;", "program = NAME ;", "program = NAME [ NAME ] ;"} {
		if _, err := parseLazily(t, "a @ b", mustParserGrammar(t, g)); err == nil {
			t.Errorf("%s: parsed across a LEX_ERROR", g)
		}
	}
	// Control: a prefix that ends before the bad text parses.
	if _, err := parseLazily(t, "a", mustParserGrammar(t, "program = NAME ;")); err != nil {
		t.Fatal(err)
	}
}

func TestRelexTheStoppedEOFIsNeverASuccessfulEnd(t *testing.T) {
	// The lexer's EOF after a LEX_ERROR is not the end of the input: a
	// nullable grammar, an explicit EOF and a negative lookahead all fail.
	for _, g := range []string{"program = { NAME } ;", "program = NAME EOF ;", "program = NAME ! NAME ;"} {
		_, err := parseLazily(t, "a @", mustParserGrammar(t, g))
		if err == nil {
			t.Errorf("%s: parsed", g)
		}
	}
	// Control: the same grammars accept the clean input.
	for _, g := range []string{"program = { NAME } ;", "program = NAME EOF ;", "program = NAME ! NAME ;"} {
		if _, err := parseLazily(t, "a", mustParserGrammar(t, g)); err != nil {
			t.Errorf("%s clean: %v", g, err)
		}
	}
}

func TestRelexEndCheckRefusesAStreamThatDidNotEndAtEOF(t *testing.T) {
	// The second, independent check: a parse that "succeeded" while the last
	// token held is not a real EOF fails with ErrInputDoesNotLex.
	s := &parseState{lz: newLazyState(nil, Options{})}
	for _, tokens := range [][]lexer.Token{
		nil,
		{{Type: lexer.TokenName, TypeName: "NAME", Value: "a"}},
		{{Type: lexer.TokenEOF, TypeName: lexer.LexErrorTypeName}},
	} {
		s.tokens = tokens
		wantErr(t, s.lazyEnd(), ErrInputDoesNotLex, "the input does not lex to its end")
	}
	s.tokens = []lexer.Token{{Type: lexer.TokenEOF, TypeName: "EOF"}}
	if err := s.lazyEnd(); err != nil {
		t.Fatal(err)
	}
}

func TestRelexRecoversFromTextThatOnlyLexesUnderTheRightReading(t *testing.T) {
	tg := mustTokenGrammar(t, `NAME = /[a-z]+/
REGEX = /\/[^\/\n]+\//
SLASH = /\//
STRING = /'[^'\n]*'/
skip:
  WS = /[ \t]+/
group div:
  SLASH = /\//
`)
	// First guess: NAME a, REGEX "/'/", then `b '` cannot close a STRING:
	// LEX_ERROR. Re-read as division: SLASH, STRING "'/ b '", fine.
	pg := mustParserGrammar(t, relexDiv+"program = NAME SLASH STRING ;")
	p := NewGrammarParserWithLexer[lexer.LexerSnapshot](mustCompileLexer(t, tg).NewLexer("a /'/ b '"), pg, Options{})
	got := mustLeaves(t)(p.Parse())
	if len(got) != 3 || got[0] != "NAME:a" || got[1] != "SLASH:/" || !strings.HasPrefix(got[2], "STRING:") {
		t.Fatalf("leaves %q", got)
	}
	// Negative control: without the rule the parse fails on the LEX_ERROR.
	p = NewGrammarParserWithLexer[lexer.LexerSnapshot](mustCompileLexer(t, tg).NewLexer("a /'/ b '"),
		mustParserGrammar(t, "program = NAME SLASH STRING ;"), Options{})
	if _, err := p.Parse(); err == nil {
		t.Fatal("parsed without the rule")
	}
}

// ---------------------------------------------------------------------------
// The cap and the budget
// ---------------------------------------------------------------------------

func TestRelexCapFailsClosedPastFourTimesRelexablePlus64(t *testing.T) {
	// Each of 80 alternatives re-reads the same REGEX as SLASH, then fails
	// and undoes it. One relexable token gives a cap of 68.
	if RelexCapFactor*1+RelexCapBase != 68 {
		t.Fatal("cap constants changed")
	}
	_, err := parseLazily(t, "/b/", alternativesGrammar(t, 80))
	wantErr(t, err, ErrRelexLimit, "re-lex limit exceeded; the input is too ambiguous to parse (68 attempts)")
	// Negative control: 60 alternatives stay under the cap and parse.
	wantLeaves(t, mustLeaves(t)(parseLazily(t, "/b/", alternativesGrammar(t, 60))), "REGEX:/b/")
	// Exactly at the cap: 68 attempts are allowed, the 69th is refused.
	p := lazyParser(t, "/b/", alternativesGrammar(t, 68))
	wantLeaves(t, mustLeaves(t)(p.Parse()), "REGEX:/b/")
	if p.RelexStats().Attempts != 68 {
		t.Fatalf("attempts %d", p.RelexStats().Attempts)
	}
	_, err = parseLazily(t, "/b/", alternativesGrammar(t, 69))
	wantErr(t, err, ErrRelexLimit, "(68 attempts)")
}

func relexStatementSource(statements int) string {
	return strings.Repeat("a / b / c;\n", statements)
}

const relexStatementTokens = relexTokens + "  NL = /\\n/\n"

func TestRelexStaysLinearWithOneCorrectionPerStatement(t *testing.T) {
	// Each `/ b /` is first lexed as REGEX and corrected. Quadratic memo
	// invalidation took 16 s for 16,000 statements in the TypeScript port's
	// first draft. The deterministic counters must scale exactly (attempts)
	// or nearly (work) linearly; the clock only gets a wide bound.
	tg := mustTokenGrammar(t, strings.Replace(relexTokens, "  WS = /[ \\t]+/", "  WS = /[ \\t\\n]+/", 1))
	pg := mustParserGrammar(t, relexDiv+relexRules)
	run := func(n int) (RelexStats, time.Duration) {
		p := NewGrammarParserWithLexer[lexer.LexerSnapshot](mustCompileLexer(t, tg).NewLexer(relexStatementSource(n)), pg, Options{})
		start := time.Now()
		ast, err := p.Parse()
		elapsed := time.Since(start)
		if err != nil {
			t.Fatal(err)
		}
		slashes := 0
		for _, l := range leaves(ast) {
			if l == "SLASH:/" {
				slashes++
			}
		}
		if slashes != 2*n {
			t.Fatalf("%d statements gave %d SLASH", n, slashes)
		}
		return p.RelexStats(), elapsed
	}
	run(100) // warm up
	small, smallTime := run(500)
	large, largeTime := run(4000)
	if small.Attempts*8 != large.Attempts {
		t.Errorf("attempts %d then %d: not exactly 8x", small.Attempts, large.Attempts)
	}
	if large.Work > small.Work*9 {
		t.Errorf("work %d then %d: more than 9x for 8x the input", small.Work, large.Work)
	}
	if large.Work > large.Budget {
		t.Errorf("work %d over budget %d", large.Work, large.Budget)
	}
	// Quadratic would be about 64x; allow loaded machines a lot of noise.
	if largeTime > 24*smallTime && largeTime > 2*time.Second {
		t.Errorf("time %v then %v", smallTime, largeTime)
	}
}

func TestRelexChargesUndoAndTheReLexingAfterIt(t *testing.T) {
	// Descending stacks one accepted re-read per level (QA read as QB);
	// unwinding undoes them one by one, and at each level the fallback
	// re-lexes and reads the whole tail again without re-reading anything.
	// Work is levels x tail; only the checks on undo and on token reads can
	// stop it. (TypeScript security review: 8 s for 17 KB before they
	// existed.)
	tg := mustTokenGrammar(t, "QA = /q/\nNAME = /[a-z]+/\nBANG = /!/\nskip:\n  WS = /[ \\t]+/\ngroup m:\n  QB = /q/\n")
	pg := mustParserGrammar(t, "relex:\n  QB from QA in mode m\nprogram = level ;\nlevel = QB level | alt ;\nalt = rest BANG ;\nrest = item { item } ;\nitem = NAME | QA ;\n")
	parse := func(source string) (*GrammarParser, error) {
		p := NewGrammarParserWithLexer[lexer.LexerSnapshot](mustCompileLexer(t, tg).NewLexer(source), pg, Options{MaxDepth: HardMaxDepth})
		_, err := p.Parse()
		return p, err
	}
	start := time.Now()
	p, err := parse(strings.Repeat("q ", 200) + strings.Repeat("z ", 5000))
	wantErr(t, err, ErrRelexBudget, "re-lex work budget exceeded; the input is too ambiguous to parse (")
	if st := p.RelexStats(); st.Work <= st.Budget {
		t.Errorf("stats %+v: refused within budget", st)
	}
	if d := time.Since(start); d > 10*time.Second {
		t.Errorf("took %v", d)
	}
	// Negative control: a short tail stays inside the budget and the parse
	// simply fails for want of a BANG.
	_, err = parse(strings.Repeat("q ", 5) + "z z")
	wantErr(t, err, nil, "Expected")
	if errors.Is(err, ErrRelexBudget) {
		t.Fatal(err)
	}
}

func TestRelexChargesReWalkingMemoizedResultsAfterAnUndo(t *testing.T) {
	// Each undone re-read drops the memo entries computed above it, and
	// `lv = LP lv RP BANG | LP lv RP | mm` then re-walks a long, already
	// lexed span of `aa` results once per alternative per level. No token is
	// lexed and no re-read attempted, so only charging every parser step can
	// stop it (TypeScript round-3 review: 17 s for 12 KB).
	tg := mustTokenGrammar(t, "A = /a/\nB = /b/\nLP = /\\(/\nRP = /\\)/\nBANG = /!/\nskip:\n  WS = /[ \\t]+/\ngroup m:\n  Y = /b/\n")
	pg := mustParserGrammar(t, "relex:\n  Y from B in mode m\ntop = { B } lv ;\nlv = LP lv RP BANG | LP lv RP | mm ;\nmm = { aa } Y ;\naa = A ;\n")
	attack := func(k, depth, n int) string {
		return strings.Repeat("b ", k) + strings.Repeat("( ", depth) + strings.Repeat("a ", n) + "b " + strings.Repeat(") ", depth)
	}
	parse := func(source string) (*ASTNode, error) {
		return NewGrammarParserWithLexer[lexer.LexerSnapshot](mustCompileLexer(t, tg).NewLexer(source), pg, Options{}).Parse()
	}
	start := time.Now()
	_, err := parse(attack(2000, 14, 2000))
	wantErr(t, err, ErrRelexBudget, "re-lex work budget exceeded")
	if d := time.Since(start); d > 10*time.Second {
		t.Errorf("took %v", d)
	}
	// Negative control: shallow nesting is ordinary work and parses.
	got := mustLeaves(t)(parse(attack(3, 2, 5)))
	ys := 0
	for _, l := range got {
		if strings.HasPrefix(l, "Y:") {
			ys++
		}
	}
	if ys != 1 {
		t.Fatalf("leaves %q", got)
	}
}

func TestRelexTriesAReadingWithoutMovingTheOverridesAfterIt(t *testing.T) {
	// A failed attempt used to commit the re-read and undo it, moving every
	// accepted override after the token twice, uncharged. The left-recursion
	// growth loop puts `walk` below n accepted Q re-reads and it tries
	// Y-from-Q at each one: O(n^2), 28 s for 16 KB in the TypeScript port.
	tg := mustTokenGrammar(t, "X = /x/\nSEMI = /;/\nSTOP = /!/\nY = /y/\ngroup q:\n  Q = /x/\ngroup r:\n  R = /x/\n")
	pg := mustParserGrammar(t, "relex:\n  Q from X in mode q\n  Y from Q in mode r\nfile = e ;\ne = walk STOP | e SEMI | qs ;\nqs = Q { Q } ;\nwalk = { Y | \"x\" } ;\n")
	run := func(n int) (RelexStats, time.Duration) {
		p := NewGrammarParserWithLexer[lexer.LexerSnapshot](mustCompileLexer(t, tg).NewLexer(strings.Repeat("x", n)+";"), pg, Options{})
		start := time.Now()
		ast, err := p.Parse()
		elapsed := time.Since(start)
		qs := 0
		for _, l := range mustLeaves(t)(ast, err) {
			if strings.HasPrefix(l, "Q:") {
				qs++
			}
		}
		if qs != n {
			t.Fatalf("%d Q for %d", qs, n)
		}
		return p.RelexStats(), elapsed
	}
	run(500)
	small, smallTime := run(2000)
	large, largeTime := run(8000)
	if float64(large.Work)/float64(small.Work) >= 4.5 {
		t.Errorf("work %d then %d: not linear", small.Work, large.Work)
	}
	if largeTime > 16*smallTime && largeTime > 2*time.Second {
		t.Errorf("time %v then %v", smallTime, largeTime)
	}
}

func TestRelexChargesSkippedNewlines(t *testing.T) {
	// Skipping a run of NEWLINE tokens used to be one charged step, so each
	// left-recursion growth re-skipped m newlines for free (TypeScript
	// round-4 review). Each skipped newline is a step now; this input fails
	// closed.
	tg := mustTokenGrammar(t, "X = /x/\nSEMI = /;/\nSTOP = /!/\nNEWLINE = /\\n/\ngroup q:\n  Q = /x/\n")
	pg := mustParserGrammar(t, "relex:\n  Q from X in mode q\nfile = Q e ;\ne = \"x\" STOP | e \";\" | \"x\" ;\n")
	parse := func(n int) (*ASTNode, error) {
		return NewGrammarParserWithLexer[lexer.LexerSnapshot](mustCompileLexer(t, tg).NewLexer("xx"+strings.Repeat("\n", n)+strings.Repeat(";", n)), pg, Options{}).Parse()
	}
	start := time.Now()
	_, err := parse(16000)
	wantErr(t, err, ErrRelexBudget, "re-lex work budget exceeded")
	if d := time.Since(start); d > 10*time.Second {
		t.Errorf("took %v", d)
	}
	semis := 0
	for _, l := range mustLeaves(t)(parse(5)) {
		if strings.HasSuffix(l, ":;") {
			semis++
		}
	}
	if semis != 5 {
		t.Fatalf("%d semicolons", semis)
	}
}

func TestRelexDoesNotRedoTheLexersWorkAtAPositionItKeepsTrying(t *testing.T) {
	// The growth loop retries `Y STOP` at one position once per growth, and
	// each failing peek re-did the lexer's work there: skipping a long
	// whitespace run (A) or a pattern that scans to the end of the input and
	// fails (B). Readings are cached, so the lexer runs about once per
	// token, and the characters it skips are charged.
	const k = 4000
	trivia := mustTokenGrammar(t, "X = /x/\nSTOP = /!/\nY = /y/\nskip:\n  WS = /[ ]+/\ngroup q:\n  Q = /x/\ngroup r:\n  R = /x/\n")
	triviaGrammar := mustParserGrammar(t, "relex:\n  Q from X in mode q\n  Y from X in mode r\nfile = Q e ;\ne = Y STOP | e \"x\" | \"x\" ;\n")
	a := &countingLexer{GrammarLexer: mustCompileLexer(t, trivia).NewLexer("x" + strings.Repeat(" ", 1<<18) + strings.Repeat("x", k))}
	pa := NewGrammarParserWithLexer[lexer.LexerSnapshot](a, triviaGrammar, Options{})
	if _, err := pa.Parse(); err != nil {
		t.Fatal(err)
	}
	if a.calls >= 3*k {
		t.Errorf("A: %d lexer calls for %d tokens", a.calls, k)
	}
	if pa.RelexStats().Work <= 1<<18 {
		t.Errorf("A: work %d does not charge the whitespace", pa.RelexStats().Work)
	}

	scan := mustTokenGrammar(t, "X = /x/\nSL = /\\//\nSTOP = /!/\nY = /y/\nskip:\n  WS = /[ ]+/\ngroup q:\n  Q = /x/\ngroup r:\n  RX = /\\/[^\\/\\n]+\\//\n  SL2 = /\\//\n")
	scanGrammar := mustParserGrammar(t, "relex:\n  Q from X in mode q\n  Y from SL in mode r\nfile = Q e ;\ne = Y STOP | e \"x\" | \"/\" ;\n")
	b := &countingLexer{GrammarLexer: mustCompileLexer(t, scan).NewLexer("x/" + strings.Repeat("x", k) + strings.Repeat(" ", 1<<18))}
	pb := NewGrammarParserWithLexer[lexer.LexerSnapshot](b, scanGrammar, Options{})
	if _, err := pb.Parse(); err != nil {
		t.Fatal(err)
	}
	if b.calls >= 3*k {
		t.Errorf("B: %d lexer calls for %d tokens", b.calls, k)
	}
	// And the lexer itself scanned each (position, pattern list) once: its
	// scan count is linear in the tokens, not in tokens x retries.
	if scans := b.GrammarLexer.ScanCount(); scans >= 8*k {
		t.Errorf("B: %d regex scans for %d tokens", scans, k)
	}
}

func TestRelexDoesNotRescanAfterRewinding(t *testing.T) {
	// The tokens after every accepted re-read are lexed again from the
	// re-read token on; the lexer's scan cache makes that replay, not
	// rescanning. ScanCount is the number of pattern scans the lexer ran.
	tg := mustTokenGrammar(t, strings.Replace(relexTokens, "  WS = /[ \\t]+/", "  WS = /[ \\t\\n]+/", 1))
	pg := mustParserGrammar(t, relexDiv+relexRules)
	scans := func(n int) int {
		lx := mustCompileLexer(t, tg).NewLexer(relexStatementSource(n))
		p := NewGrammarParserWithLexer[lexer.LexerSnapshot](lx, pg, Options{})
		if _, err := p.Parse(); err != nil {
			t.Fatal(err)
		}
		return lx.ScanCount()
	}
	small, large := scans(100), scans(800)
	if large > small*9 {
		t.Errorf("scans %d then %d for 8x the input", small, large)
	}
}

func TestRelexLeavesRealCodeFarInsideTheBudget(t *testing.T) {
	// Every file of the ES2025 number-log corpus that parses, repeated, with
	// a misprediction first (`)` then a regex) so the whole parse is
	// charged. Ordinary code costs a small multiple of rules x tokens; the
	// budget allows RelexWorkFactor (16) x rules x tokens.
	dir := filepath.Join(grammarsDir(t), "ecmascript")
	grammarText, err := os.ReadFile(filepath.Join(dir, "es2025.grammar"))
	if err != nil {
		t.Skip("es2025.grammar not in this checkout:", err)
	}
	tg := loadRepoTokenGrammar(t, filepath.Join("ecmascript", "es2025.tokens"))
	pg := mustParserGrammar(t, "relex:\n  REGEX from SLASH | SLASH_EQUALS in mode default\n  SLASH from REGEX in mode div\n"+string(grammarText))
	lc := mustCompileLexer(t, tg)
	files, _ := filepath.Glob(filepath.Join(dir, "corpus", "es-number-log", "*.js"))
	sort.Strings(files)
	var program strings.Builder
	for _, f := range files {
		text, err := os.ReadFile(f)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := NewGrammarParserWithLexer[lexer.LexerSnapshot](lc.NewLexer(string(text)), pg, Options{}).Parse(); err == nil {
			program.Write(text)
			program.WriteString("\n")
		}
	}
	if program.Len() < 500 {
		t.Fatalf("only %d bytes of the corpus parse", program.Len())
	}
	source := "if (x) /re/.test(s);\n" + strings.Repeat(program.String(), 20)
	p := NewGrammarParserWithLexer[lexer.LexerSnapshot](lc.NewLexer(source), pg, Options{})
	if _, err := p.Parse(); err != nil {
		t.Fatal(err)
	}
	st := p.RelexStats()
	tokens := lc.NewLexer(source).Tokenize()
	if st.Attempts == 0 {
		t.Fatal("nothing was re-read")
	}
	perRuleToken := float64(st.Work) / float64(len(pg.Rules)*len(tokens))
	if perRuleToken >= RelexWorkFactor/4 {
		t.Errorf("%.2f work per rule x token", perRuleToken)
	}
	if st.Work >= st.Budget/4 {
		t.Errorf("work %d is over a quarter of the budget %d", st.Work, st.Budget)
	}
	t.Logf("ES2025 calibration: %d tokens, %.3f work per rule x token, %d attempts, work %d of %d",
		len(tokens), perRuleToken, st.Attempts, st.Work, st.Budget)
}

var jsUnicodeEscape = regexp.MustCompile(`\\u([0-9a-fA-F]{4})`)

// loadRepoTokenGrammar reads code/grammars/<rel> and rewrites JavaScript's
// `\uXXXX` regex escape as Go's `\x{XXXX}` (the same meaning; the lexer
// package's F12 tests do the same), so the real es20xx grammars compile.
func loadRepoTokenGrammar(t testing.TB, rel string) *grammartools.TokenGrammar {
	t.Helper()
	data, err := os.ReadFile(filepath.Join(grammarsDir(t), rel))
	if err != nil {
		t.Skipf("%s not in this checkout: %v", rel, err)
	}
	tg, err := adaptTokenGrammar(string(data))
	if err != nil {
		t.Fatal(err)
	}
	return tg
}

// adaptTokenGrammar parses a token grammar with loadRepoTokenGrammar's
// escape rewrite.
func adaptTokenGrammar(text string) (*grammartools.TokenGrammar, error) {
	tg, err := grammartools.ParseTokenGrammar(text)
	if err != nil {
		return nil, err
	}
	adapt := func(defs []grammartools.TokenDefinition) {
		for i := range defs {
			if defs[i].IsRegex {
				defs[i].Pattern = jsUnicodeEscape.ReplaceAllString(defs[i].Pattern, `\x{$1}`)
			}
		}
	}
	adapt(tg.Definitions)
	adapt(tg.SkipDefinitions)
	for _, g := range tg.Groups {
		adapt(g.Definitions)
	}
	return tg, nil
}

// grammarsDir is code/grammars.
func grammarsDir(t testing.TB) string {
	t.Helper()
	dir, err := filepath.Abs(filepath.Join("..", "..", "..", "grammars"))
	if err != nil {
		t.Fatal(err)
	}
	return dir
}

// ---------------------------------------------------------------------------
// Limits, failures and the token source's contract
// ---------------------------------------------------------------------------

// fakeSource is a tokenSource whose work can be inflated.
type fakeSource struct {
	tokenSource
	extra   int64
	relexed bool
}

func (f *fakeSource) relexAt(buf *[]lexer.Token, i int, mode string) (relexUndo, bool) {
	f.relexed = true
	return f.tokenSource.relexAt(buf, i, mode)
}

func (f *fakeSource) workCount() int64 {
	if f.relexed {
		return f.tokenSource.workCount() + f.extra
	}
	return f.tokenSource.workCount()
}

func TestRelexFailsClosedWhenReReadingCostsMoreThanTheBudget(t *testing.T) {
	pg := mustParserGrammar(t, relexDiv+relexRules)
	c, err := CompileGrammar(pg)
	if err != nil {
		t.Fatal(err)
	}
	newSrc := func() tokenSource {
		return newLexerTokenSource[lexer.LexerSnapshot](
			mustCompileLexer(t, mustTokenGrammar(t, relexTokens)).NewLexer("a /b/ c;"), c.relexable)
	}
	_, st, err := c.parseLazy(&fakeSource{tokenSource: newSrc(), extra: 1e12}, Options{})
	wantErr(t, err, ErrRelexBudget, "re-lex work budget exceeded")
	if st.Work <= st.Budget {
		t.Fatalf("stats %+v", st)
	}
	// Saturating: an absurd charge cannot wrap into a small number.
	_, _, err = c.parseLazy(&fakeSource{tokenSource: newSrc(), extra: 1 << 62}, Options{})
	wantErr(t, err, ErrRelexBudget, "re-lex work budget exceeded")
	// Control: honest accounting parses.
	if _, _, err := c.parseLazy(&fakeSource{tokenSource: newSrc()}, Options{}); err != nil {
		t.Fatal(err)
	}
}

func TestRelexSaturatingArithmetic(t *testing.T) {
	const big = int64(1) << 62
	for _, tc := range []struct{ got, want int64 }{
		{satAdd(big, big), 1<<63 - 1},
		{satAdd(1, 2), 3},
		{satMul(big, 4), 1<<63 - 1},
		{satMul(0, big), 0},
		{satMul(3, 5), 15},
	} {
		if tc.got != tc.want {
			t.Errorf("got %d want %d", tc.got, tc.want)
		}
	}
	lz := newLazyState(&fakeSource{tokenSource: newLexerTokenSource[int](nil, kindSet{})}, Options{})
	if b := lz.budget(0); b != RelexWorkBase {
		t.Errorf("empty budget %d", b)
	}
}

func TestRelexHonoursMaxTokens(t *testing.T) {
	pg := mustParserGrammar(t, relexDiv+relexRules)
	p := NewGrammarParserWithLexer[lexer.LexerSnapshot](
		mustCompileLexer(t, mustTokenGrammar(t, relexTokens)).NewLexer(strings.Repeat("a;", 50)), pg, Options{MaxTokens: 20})
	_, err := p.Parse()
	wantErr(t, err, ErrMaxTokens, "(20)")
	// Control: under the limit it parses.
	p = NewGrammarParserWithLexer[lexer.LexerSnapshot](
		mustCompileLexer(t, mustTokenGrammar(t, relexTokens)).NewLexer(strings.Repeat("a;", 5)), pg, Options{MaxTokens: 20})
	if _, err := p.Parse(); err != nil {
		t.Fatal(err)
	}
	// And the int32 index space, through the test knob.
	old := flatIndexLimit
	flatIndexLimit = 8
	defer func() { flatIndexLimit = old }()
	// (A one-rule grammar, so the tree's own index space is not hit first.)
	p = NewGrammarParserWithLexer[lexer.LexerSnapshot](
		mustCompileLexer(t, mustTokenGrammar(t, relexTokens)).NewLexer(strings.Repeat("a;", 10)),
		mustParserGrammar(t, "program = { NAME SEMI } ;"), Options{})
	_, err = p.Parse()
	wantErr(t, err, ErrMaxTokens, "(8)")
}

func TestRelexHonoursMaxDepthAndStartRule(t *testing.T) {
	pg := mustParserGrammar(t, relexDiv+relexRules)
	p := NewGrammarParserWithLexer[lexer.LexerSnapshot](
		mustCompileLexer(t, mustTokenGrammar(t, relexTokens)).NewLexer(strings.Repeat("(", 100)+"a"+strings.Repeat(")", 100)+";"),
		pg, Options{MaxDepth: 50})
	_, err := p.Parse()
	wantErr(t, err, ErrMaxDepth, "nests deeper")
	p = NewGrammarParserWithLexer[lexer.LexerSnapshot](
		mustCompileLexer(t, mustTokenGrammar(t, relexTokens)).NewLexer("a / b"), pg, Options{StartRule: "expr"})
	wantLeaves(t, mustLeaves(t)(p.Parse()), "NAME:a", "SLASH:/", "NAME:b")
	p = NewGrammarParserWithLexer[lexer.LexerSnapshot](
		mustCompileLexer(t, mustTokenGrammar(t, relexTokens)).NewLexer("a"), pg, Options{StartRule: "nope"})
	_, err = p.Parse()
	wantErr(t, err, ErrUnknownStartRule, "nope")
}

func TestRelexTraceWorksLazily(t *testing.T) {
	old := os.Stderr
	r, w, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	os.Stderr = w
	p := NewGrammarParserWithLexer[lexer.LexerSnapshot](
		mustCompileLexer(t, mustTokenGrammar(t, relexTokens)).NewLexer("a / b;"), mustParserGrammar(t, relexDiv+relexRules), Options{Trace: true})
	_, perr := p.Parse()
	w.Close()
	os.Stderr = old
	out := make([]byte, 1<<16)
	n, _ := r.Read(out)
	if perr != nil || !strings.Contains(string(out[:n]), "[TRACE] rule 'program'") {
		t.Fatalf("%v %q", perr, out[:n])
	}
}

// scriptedLexer is a ResumableLexer over a fixed token list, with injectable
// faults: it proves the source depends only on the interface.
type scriptedLexer struct {
	script                    []lexer.Token
	at                        int
	snapErr, restoreErr, next error
	offsets                   []int // Offset results, in order, when set
	claimed                   bool
}

func (l *scriptedLexer) Claim() bool {
	if l.claimed {
		return false
	}
	l.claimed = true
	return true
}

func (l *scriptedLexer) Snapshot() (int, error) { return l.at, l.snapErr }
func (l *scriptedLexer) Restore(s int) error {
	if l.restoreErr != nil {
		return l.restoreErr
	}
	l.at = s
	return nil
}
func (l *scriptedLexer) NextTokenInMode(mode string) (lexer.Token, error) {
	if l.next != nil {
		return lexer.Token{}, l.next
	}
	tok := l.script[min(l.at, len(l.script)-1)]
	if mode != "" && tok.TypeName == "REGEX" {
		tok = lexer.Token{TypeName: "SLASH", Value: "/", Line: tok.Line, Column: tok.Column}
	}
	l.at++
	return tok, nil
}
func (l *scriptedLexer) Offset() int {
	if len(l.offsets) > 0 {
		o := l.offsets[0]
		l.offsets = l.offsets[1:]
		return o
	}
	return l.at
}

func scripted(types ...string) *scriptedLexer {
	l := &scriptedLexer{}
	for i, ty := range types {
		l.script = append(l.script, lexer.Token{TypeName: ty, Value: strings.ToLower(ty), Line: 1, Column: i + 1})
	}
	l.script = append(l.script, lexer.Token{Type: lexer.TokenEOF, TypeName: "EOF", Line: 1, Column: len(types) + 1})
	return l
}

func TestRelexDrivesAnyResumableLexer(t *testing.T) {
	pg := mustParserGrammar(t, relexDiv+"program = NAME SLASH NAME ;")
	p := NewGrammarParserWithLexer[int](scripted("NAME", "REGEX", "NAME"), pg, Options{})
	wantLeaves(t, mustLeaves(t)(p.Parse()), "NAME:name", "SLASH:/", "NAME:name")
}

func TestRelexReportsLexerFailures(t *testing.T) {
	pg := mustParserGrammar(t, relexDiv+"program = NAME SLASH NAME ;")
	boom := errors.New("boom")
	for name, l := range map[string]*scriptedLexer{
		"next":     func() *scriptedLexer { l := scripted("NAME"); l.next = boom; return l }(),
		"snapshot": func() *scriptedLexer { l := scripted("NAME"); l.snapErr = boom; return l }(),
		"restore":  func() *scriptedLexer { l := scripted("NAME", "REGEX", "NAME"); l.restoreErr = boom; return l }(),
	} {
		_, err := NewGrammarParserWithLexer[int](l, pg, Options{}).Parse()
		if err == nil || !errors.Is(err, ErrLexerFailed) || !strings.Contains(err.Error(), "the lexer failed: boom") {
			t.Errorf("%s fault: %v", name, err)
		}
	}
	// An unknown mode is the lexer's own refusal.
	pgBad := mustParserGrammar(t, "relex:\n  SLASH from REGEX in mode nope\nprogram = NAME SLASH NAME ;")
	_, err := parseLazily(t, "a /b/", pgBad)
	wantErr(t, err, ErrLexerFailed, "unknown")
}

func TestRelexRefusesALexerWhoseOffsetMovesBackwards(t *testing.T) {
	l := scripted("NAME")
	// Construction (0), then NAME from 0 to 5, then EOF from 5 back to 2.
	l.offsets = []int{0, 0, 5, 5, 2}
	_, perr := NewGrammarParserWithLexer[int](l, mustParserGrammar(t, "program = NAME ;"), Options{}).Parse()
	wantErr(t, perr, ErrLexerFailed, ErrOffsetBackwards.Error())
}

func TestRelexLexerTokenSourceContract(t *testing.T) {
	newSrc := func(text string) (*lexerTokenSource[lexer.LexerSnapshot], *[]lexer.Token) {
		lx := mustCompileLexer(t, mustTokenGrammar(t, relexTokens)).NewLexer(text)
		return newLexerTokenSource[lexer.LexerSnapshot](lx, newKindSet([]relexKind{{"REGEX", stringToTokenType("REGEX")}})), &[]lexer.Token{}
	}
	all := func(s *lexerTokenSource[lexer.LexerSnapshot], buf *[]lexer.Token) []string {
		s.fill(buf, 1<<20)
		var out []string
		for _, tok := range *buf {
			out = append(out, tokenTypeName(tok)+":"+tok.Value)
		}
		return out
	}

	t.Run("re-reads and undoes deterministically", func(t *testing.T) {
		s, buf := newSrc("a /b/ c")
		before := all(s, buf)
		u, ok := s.relexAt(buf, 1, "div")
		if !ok || (*buf)[1].TypeName != "SLASH" {
			t.Fatalf("%v %v", ok, *buf)
		}
		if got := all(s, buf); !reflect.DeepEqual(got, []string{"NAME:a", "SLASH:/", "NAME:b", "SLASH:/", "NAME:c", "EOF:"}) {
			t.Fatalf("%q", got)
		}
		s.undo(buf, u)
		if got := all(s, buf); !reflect.DeepEqual(got, before) {
			t.Fatalf("%q", got)
		}
	})

	t.Run("restores later re-reads when an earlier one is undone", func(t *testing.T) {
		s, buf := newSrc("a /b/ c /d/ e")
		all(s, buf)
		s.relexAt(buf, 3, "div")
		afterLater := all(s, buf)
		if !reflect.DeepEqual(afterLater, []string{"NAME:a", "REGEX:/b/", "NAME:c", "SLASH:/", "NAME:d", "SLASH:/", "NAME:e", "EOF:"}) {
			t.Fatalf("%q", afterLater)
		}
		u, _ := s.relexAt(buf, 1, "div")
		s.undo(buf, u)
		if got := all(s, buf); !reflect.DeepEqual(got, afterLater) {
			t.Fatalf("%q", got)
		}
	})

	t.Run("refuses a token it kept no state for", func(t *testing.T) {
		s, buf := newSrc("a /b/")
		if _, ok := s.relexAt(buf, 0, "div"); ok {
			t.Fatal("re-read a NAME")
		}
		if _, ok := s.relexAt(buf, 9, "div"); ok {
			t.Fatal("re-read past the end")
		}
		if _, ok := s.peekAt(buf, 0, "div"); ok {
			t.Fatal("peeked at a NAME")
		}
		if s.failure() != nil {
			t.Fatal(s.failure())
		}
	})

	t.Run("peeks without changing anything, and caches the reading", func(t *testing.T) {
		s, buf := newSrc("a /b/ c")
		before := all(s, buf)
		work := s.workCount()
		peeked, ok := s.peekAt(buf, 1, "div")
		if !ok || tokenTypeName(peeked)+":"+peeked.Value != "SLASH:/" {
			t.Fatalf("%v %v", ok, peeked)
		}
		if got := s.workCount() - work; got != 1+2 { // one unit plus " /"
			t.Fatalf("peek cost %d", got)
		}
		s.peekAt(buf, 1, "div")
		if got := s.workCount() - work; got != 1+2+1 {
			t.Fatalf("cached peek cost %d", got-3)
		}
		if got := all(s, buf); !reflect.DeepEqual(got, before) {
			t.Fatalf("%q", got)
		}
		s.relexAt(buf, 1, "div")
		if (*buf)[1] != peeked {
			t.Fatalf("committed %v, peeked %v", (*buf)[1], peeked)
		}
	})

	t.Run("charges moving overrides", func(t *testing.T) {
		s, buf := newSrc("/a/ /b/ /c/")
		all(s, buf)
		s.relexAt(buf, 1, "default")
		s.relexAt(buf, 2, "default")
		work := s.workCount()
		u, _ := s.relexAt(buf, 0, "default")
		if len(u.saved) != 2 {
			t.Fatalf("saved %v", u.saved)
		}
		after := s.workCount()
		if after-work < 2 {
			t.Fatalf("moving 2 overrides cost %d", after-work)
		}
		s.undo(buf, u)
		if s.workCount()-after < 2 {
			t.Fatalf("undo cost %d", s.workCount()-after)
		}
		if s.modeAt(1) != "default" || s.modeAt(2) != "default" || s.modeAt(0) != "" {
			t.Fatalf("overrides %v", s.overrides)
		}
	})

	t.Run("counts relexable tokens once", func(t *testing.T) {
		s, buf := newSrc("/a/ /b/")
		all(s, buf)
		if s.relexableCount() != 2 {
			t.Fatal(s.relexableCount())
		}
		u, _ := s.relexAt(buf, 0, "div")
		all(s, buf)
		s.undo(buf, u)
		all(s, buf)
		if s.relexableCount() != 2 {
			t.Fatal(s.relexableCount())
		}
	})

	t.Run("reuses a reading instead of lexing it again", func(t *testing.T) {
		s, buf := newSrc("a" + strings.Repeat(" ", 10000) + "/b/")
		s.fill(buf, 2)
		first := s.workCount()
		s.peekAt(buf, 1, "div")
		once := s.workCount() - first
		if once <= 10000 {
			t.Fatalf("whitespace not charged: %d", once)
		}
		for i := 0; i < 100; i++ {
			s.peekAt(buf, 1, "div")
		}
		if got := s.workCount() - first - once; got != 100 {
			t.Fatalf("100 cached peeks cost %d", got)
		}
		before := s.workCount()
		if _, ok := s.relexAt(buf, 1, "div"); !ok || (*buf)[1].TypeName != "SLASH" {
			t.Fatal(*buf)
		}
		if s.workCount()-before >= 10 {
			t.Fatalf("commit cost %d", s.workCount()-before)
		}
		if s.charsSeen() <= 10000 || s.tokensSeen() < 3 {
			t.Fatal(s.charsSeen(), s.tokensSeen())
		}
	})

	t.Run("stops at a LEX_ERROR and hides the stopped EOF", func(t *testing.T) {
		s, buf := newSrc("a @ b")
		got := all(s, buf)
		if len(got) != 2 || !strings.HasPrefix(got[1], lexer.LexErrorTypeName+":") {
			t.Fatalf("%q", got)
		}
	})

	t.Run("a broken rewind fails closed", func(t *testing.T) {
		s, buf := newSrc("a /b/")
		all(s, buf)
		s.truncate(buf, 0) // token 0 (a NAME) has no snapshot
		if !errors.Is(s.failure(), errNoSnapshot) {
			t.Fatal(s.failure())
		}
		if last := (*buf)[len(*buf)-1]; !isLexError(&last) {
			t.Fatalf("stream not ended: %v", *buf)
		}
	})
}

func TestRelexTokenHasTypeMirrorsMatchToken(t *testing.T) {
	for _, tc := range []struct {
		tok  lexer.Token
		name string
		want bool
	}{
		{lexer.Token{TypeName: "SLASH"}, "SLASH", true},
		{lexer.Token{TypeName: "REGEX"}, "SLASH", false},
		{lexer.Token{Type: lexer.TokenNumber}, "NUMBER", true},
		{lexer.Token{Type: lexer.TokenName}, "NAME", true},
		{lexer.Token{Type: lexer.TokenName, TypeName: "IDENT"}, "NAME", false},
		{lexer.Token{Type: lexer.TokenLexError, TypeName: "SLASH"}, "SLASH", false},
		{lexer.Token{TypeName: lexer.LexErrorTypeName}, lexer.LexErrorTypeName, false},
	} {
		if got := tokenHasType(&tc.tok, tc.name, stringToTokenType(tc.name)); got != tc.want {
			t.Errorf("%+v as %s: %v", tc.tok, tc.name, got)
		}
	}
}

// disagreeingSource is a tokenSource whose commit does not do what its peek
// promised: relexAt either refuses (refuse) or reads in the default mode.
type disagreeingSource struct {
	tokenSource
	refuse bool
	undone int
}

func (d *disagreeingSource) relexAt(buf *[]lexer.Token, i int, mode string) (relexUndo, bool) {
	if d.refuse {
		return relexUndo{}, false
	}
	return d.tokenSource.relexAt(buf, i, "")
}

func (d *disagreeingSource) undo(buf *[]lexer.Token, u relexUndo) {
	d.undone++
	d.tokenSource.undo(buf, u)
}

func TestRelexNeverKeepsAReadingItsSourceDidNotPromise(t *testing.T) {
	pg := mustParserGrammar(t, relexDiv+relexRules)
	c, err := CompileGrammar(pg)
	if err != nil {
		t.Fatal(err)
	}
	for _, refuse := range []bool{false, true} {
		src := &disagreeingSource{refuse: refuse, tokenSource: newLexerTokenSource[lexer.LexerSnapshot](
			mustCompileLexer(t, mustTokenGrammar(t, relexTokens)).NewLexer("a / b / c;"), c.relexable)}
		_, st, err := c.parseLazy(src, Options{})
		wantErr(t, err, nil, "Expected")
		if st.Attempts == 0 || (!refuse && src.undone == 0) {
			t.Fatalf("refuse=%v: stats %+v, %d undone", refuse, st, src.undone)
		}
	}
}

func TestRelexRecoversAPanickingPostParseHook(t *testing.T) {
	p := lazyParser(t, "a / b / c;", mustParserGrammar(t, relexDiv+relexRules))
	p.AddPostParse(func(*ASTNode) *ASTNode { panic("hook") })
	_, err := p.Parse()
	wantErr(t, err, nil, "internal error: hook")
}

func TestRelexPastTheEndAndEndChecks(t *testing.T) {
	s := &parseState{lz: newLazyState(nil, Options{})}
	s.setPastEnd()
	if !isEOF(&s.eof) || s.eof.Line != 0 {
		t.Fatalf("empty stream: %+v", s.eof)
	}
	bad := lexer.Token{Type: lexer.TokenLexError, TypeName: lexer.LexErrorTypeName, Value: "@", Line: 1, Column: 3}
	s.tokens = []lexer.Token{{TypeName: "NAME", Value: "a", Line: 1, Column: 1}, bad}
	s.setPastEnd()
	if s.eof != bad {
		t.Fatalf("after a LEX_ERROR: %+v", s.eof)
	}
	s.tokens = []lexer.Token{{TypeName: "EOF", Line: 2, Column: 4}}
	s.setPastEnd()
	if !isEOF(&s.eof) || s.eof.Line != 2 || s.eof.Column != 4 {
		t.Fatalf("after EOF: %+v", s.eof)
	}
	// A limit raised at the very end still wins over success.
	s.failWith(ErrRelexBudget, "9 > 8")
	wantErr(t, s.lazyEnd(), ErrRelexBudget, "(9 > 8)")
}

// faultyLexer fails its n-th Snapshot or Restore (counting from 1).
type faultyLexer struct {
	sliceLexer
	snaps, restores       int
	failSnap, failRestore int
}

func (f *faultyLexer) Snapshot() (int, error) {
	f.snaps++
	if f.snaps == f.failSnap {
		return 0, errors.New("snapshot fault")
	}
	return f.sliceLexer.Snapshot()
}

func (f *faultyLexer) Restore(s int) error {
	f.restores++
	if f.restores == f.failRestore {
		return errors.New("restore fault")
	}
	return f.sliceLexer.Restore(s)
}

func TestRelexTokenSourceFailsClosedOnLexerFaults(t *testing.T) {
	toks := []lexer.Token{{TypeName: "REGEX", Value: "/b/"}, {TypeName: "EOF"}}
	relexable := newKindSet([]relexKind{{"REGEX", stringToTokenType("REGEX")}})
	for _, tc := range []struct {
		name                  string
		failSnap, failRestore int
		run                   func(*lexerTokenSource[int], *[]lexer.Token)
	}{
		// fillOne takes the state before token 0 (snapshot 1), then lex
		// caches the reading after it (snapshot 2).
		{"snapshot after a token", 2, 0, func(s *lexerTokenSource[int], b *[]lexer.Token) { s.fill(b, 0) }},
		// A cached reading is restored to its after-state.
		{"restore of a cached reading", 0, 4, func(s *lexerTokenSource[int], b *[]lexer.Token) {
			s.fill(b, 1)
			s.peekAt(b, 0, "m") // restores 1 (before) and 2 (resume)
			s.peekAt(b, 0, "m") // restore 3 (before), then 4: the cached reading
		}},
		// truncate rewinds to the state before the token.
		{"restore on truncate", 0, 1, func(s *lexerTokenSource[int], b *[]lexer.Token) {
			s.fill(b, 1)
			s.truncate(b, 0)
		}},
	} {
		lx := &faultyLexer{sliceLexer: sliceLexer{toks: toks}, failSnap: tc.failSnap, failRestore: tc.failRestore}
		s := newLexerTokenSource[int](lx, relexable)
		buf := &[]lexer.Token{}
		tc.run(s, buf)
		if s.failure() == nil {
			t.Errorf("%s: no failure", tc.name)
			continue
		}
		if last := (*buf)[len(*buf)-1]; !isLexError(&last) {
			t.Errorf("%s: the stream was not ended: %v", tc.name, *buf)
		}
	}
}

// lateSource is a tokenSource whose work explodes once token index `at` is
// lexed: it raises the budget refusal during the end-of-parse checks.
type lateSource struct {
	tokenSource
	at   int
	late bool
}

func (l *lateSource) fill(buf *[]lexer.Token, index int) {
	l.tokenSource.fill(buf, index)
	if len(*buf) > l.at {
		l.late = true
	}
}

func (l *lateSource) workCount() int64 {
	if l.late {
		return l.tokenSource.workCount() + 1e12
	}
	return l.tokenSource.workCount()
}

func TestRelexALimitRaisedByTheEndChecksWins(t *testing.T) {
	pg := mustParserGrammar(t, relexDiv+"program = NAME SLASH NAME [ SLASH ] ;")
	c, err := CompileGrammar(pg)
	if err != nil {
		t.Fatal(err)
	}
	src := func(text string, at int) tokenSource {
		return &lateSource{at: at, tokenSource: newLexerTokenSource[lexer.LexerSnapshot](
			mustCompileLexer(t, mustTokenGrammar(t, relexTokens)).NewLexer(text), c.relexable)}
	}
	// `/b/` is re-read as SLASH NAME SLASH; then the end check lexes token
	// 4: trailing text (NAME c) or a clean end (EOF). Either way the
	// refusal, not a syntax error or a success, is the answer.
	for _, text := range []string{"a /b/ c", "a /b/"} {
		_, _, err := c.parseLazy(src(text, 4), Options{})
		wantErr(t, err, ErrRelexBudget, "re-lex work budget exceeded")
	}
	// Controls: with honest accounting the first is a syntax error and the
	// second parses.
	_, _, err = c.parseLazy(src("a /b/ c", 1<<20), Options{})
	wantErr(t, err, nil, "Unexpected token")
	if _, _, err := c.parseLazy(src("a /b/", 1<<20), Options{}); err != nil {
		t.Fatal(err)
	}
}

func TestRelexALimitPastTheLastTokenQuotesTheEnd(t *testing.T) {
	// MaxDepth fires after EOF was consumed, so the error's token is the
	// synthetic EOF past the end, exactly as for a token slice.
	pg := mustParserGrammar(t, "program = NAME EOF a ;\na = b ;\nb = c ;\nc = NAME ;")
	tokens := lexer.NewGrammarLexer("x", mustTokenGrammar(t, relexTokens)).Tokenize()
	_, sliceErr := NewGrammarParserWithOptions(tokens, pg, Options{MaxDepth: 2}).Parse()
	_, lazyErr := NewGrammarParserWithLexer[lexer.LexerSnapshot](
		mustCompileLexer(t, mustTokenGrammar(t, relexTokens)).NewLexer("x"), pg, Options{MaxDepth: 2}).Parse()
	wantErr(t, lazyErr, ErrMaxDepth, "nests deeper")
	if diffOutcome(nil, lazyErr) != diffOutcome(nil, sliceErr) {
		t.Fatalf("lazy %v\nslice %v", lazyErr, sliceErr)
	}
}

func TestRelexMatchingIsRefusedOnceOverBudget(t *testing.T) {
	// The charge for an element match is checked before the element runs.
	pg := mustParserGrammar(t, relexDiv+relexRules)
	c, err := CompileGrammar(pg)
	if err != nil {
		t.Fatal(err)
	}
	src := &fakeSource{tokenSource: newLexerTokenSource[int](scripted("NAME"), kindSet{}), extra: 1e12, relexed: true}
	s := &parseState{c: c, lz: newLazyState(src, Options{}), slow: true}
	s.lz.attempts = 1 // something was re-read, so work counts
	if s.match(c.rules[0].body) {
		t.Fatal("matched over budget")
	}
	if !s.exceeded || s.limitErr != ErrRelexBudget {
		t.Fatalf("exceeded=%v cause=%v", s.exceeded, s.limitErr)
	}
}

func TestRelexPutBackKeepsOneEntryPerKey(t *testing.T) {
	// Should a chain ever hold another entry for the stashed entry's rule
	// and position, putting the stashed one back replaces it.
	s := &parseState{lz: newLazyState(nil, Options{}), head: []int32{-1}}
	s.slots = []memoSlot{{rule: 7, next: -1}, {rule: 3, next: -1}, {rule: 7, next: -1}}
	s.head[0] = 1
	s.slots[1].next = 0 // chain at 0: slot 1 (rule 3), slot 0 (rule 7)
	s.lz.file(memoRef{0, 0, 0})
	s.lz.file(memoRef{0, 1, 0})
	walked := s.putBack(memoRef{0, 2, 4})
	if walked < 2 {
		t.Fatalf("walked %d", walked)
	}
	var chain []int32
	for i := s.head[0]; i >= 0; i = s.slots[i].next {
		chain = append(chain, i)
	}
	if !reflect.DeepEqual(chain, []int32{2, 1}) {
		t.Fatalf("chain %v", chain)
	}
	if s.lz.state[0] != slotRemoved || s.lz.state[2] != 4 {
		t.Fatalf("state %v", s.lz.state)
	}
	// And the removed one is skipped by the next invalidation.
	taken, _ := s.takeFrom(0)
	if len(taken) != 2 {
		t.Fatalf("took %v", taken)
	}
}

func TestRelexAStashPutBackSavesTheGrowthLoopFromRepeatingAttempts(t *testing.T) {
	// `program` is left-recursive, so after its seed the growth loop runs
	// the body again. Each r_i failed (after a re-read of token 0, undone)
	// in the seed; those failures, memoized for the original tokens, were
	// moved aside by the next alternative's re-read and must be put back on
	// its undo, so the growth attempt finds them in the memo. Without the
	// put-back every alternative is retried: 40 attempts, not 20.
	names := make([]string, 20)
	var rules strings.Builder
	for i := range names {
		names[i] = fmt.Sprintf("r%d", i)
		fmt.Fprintf(&rules, "%s = SLASH NUMBER ;\n", names[i])
	}
	pg := mustParserGrammar(t, relexDiv+"program = program SEMI | "+strings.Join(names, " | ")+" | REGEX ;\n"+rules.String())
	p := lazyParser(t, "/b/", pg)
	wantLeaves(t, mustLeaves(t)(p.Parse()), "REGEX:/b/")
	if got := p.RelexStats().Attempts; got != 20 {
		t.Fatalf("attempts %d, want 20", got)
	}
}

func TestRelexMovingOverridesIsChargedOnePerEntry(t *testing.T) {
	lx := mustCompileLexer(t, mustTokenGrammar(t, relexTokens)).NewLexer("/a/ /b/ /c/")
	s := newLexerTokenSource[lexer.LexerSnapshot](lx, newKindSet([]relexKind{{"REGEX", stringToTokenType("REGEX")}}))
	buf := &[]lexer.Token{}
	s.fill(buf, 10)
	s.relexAt(buf, 1, "default")
	s.relexAt(buf, 2, "default")
	work := s.workCount()
	cut := s.cutOverridesFrom(1)
	if len(cut) != 2 || s.workCount()-work != 2 {
		t.Fatalf("cut %v cost %d", cut, s.workCount()-work)
	}
	s.overrides = append(s.overrides, cut...)
	// Undo charges the saved entries it moves back, on top of the cut.
	u, _ := s.relexAt(buf, 0, "default")
	work = s.workCount()
	s.overrides = append(s.overrides, override{5, "div"}) // a later entry undo must cut
	before := len(s.overrides)
	s.undo(buf, u)
	if before != 2 || len(u.saved) != 2 {
		t.Fatalf("setup: %d overrides, %d saved", before, len(u.saved))
	}
	// Cut 2 (the re-read at 0 and the entry at 5), put back the 2 saved;
	// the tokens refill lazily, later.
	if got := s.workCount() - work; got != 2+2 {
		t.Fatalf("undo cost %d", got)
	}
}

func TestRelexAStickyRefusalStopsEveryMatcher(t *testing.T) {
	// fail raises `slow` with `exceeded`, which is the one flag match
	// tests: after a refusal not even a plain token matches.
	pg := mustParserGrammar(t, "program = NAME ;")
	c, err := CompileGrammar(pg)
	if err != nil {
		t.Fatal(err)
	}
	s := c.pool.Get().(*parseState)
	s.reset([]lexer.Token{{TypeName: "NAME", Value: "a"}}, Options{})
	if !s.match(c.rules[0].body) {
		t.Fatal("control: NAME did not match")
	}
	s.pos = 0
	s.fail(ErrMaxDepth)
	if s.match(c.rules[0].body) {
		t.Fatal("matched after a sticky refusal")
	}
}

func TestRelexDoesNotReuseAStaleResultOfAnotherShape(t *testing.T) {
	// The first alternative memoizes `w` at token 2 as just NAME c (the
	// first guess: NAME a, REGEX /b/, NAME c, EOF). The second re-reads
	// token 1, after which token 2 is NAME b and `w` there is NAME b SLASH
	// NAME c. Reusing the stale entry would end `program` at token 3 and
	// fail on the trailing tokens. (The flat tree refers to tokens by index,
	// so a stale entry of the SAME shape would even print right: this test
	// needs one of another length.)
	pg := mustParserGrammar(t, relexDiv+"program = NAME REGEX w NUMBER | NAME SLASH w ;\nw = NAME SLASH NAME | NAME ;")
	wantLeaves(t, mustLeaves(t)(parseLazily(t, "a /b/ c", pg)),
		"NAME:a", "SLASH:/", "NAME:b", "SLASH:/", "NAME:c")
}
