package parser

// Tests for the #22360 hardening of the lazy (F12) parse:
//
//   - the relex tables answer in constant work, exactly as the linear scans
//     they replaced did (differential tests against those scans);
//   - a hand-built grammar is held to the `relex:` section's caps;
//   - a lexer that is not fresh, or that another parser claimed, is refused;
//   - a lexer moved behind the parser's back fails the parse;
//   - the reading cache is keyed by mode.

import (
	"errors"
	"fmt"
	"math/rand"
	"strings"
	"testing"

	grammartools "github.com/adhithyan15/coding-adventures/code/packages/go/grammar-tools"
	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
)

// relexKindNames are the kinds the random tests draw from: names with a
// built-in type, the catch-all NAME, names with none, and LEX_ERROR (which
// checkRelexRule refuses, so the tables must never match it even if one
// got through).
var relexKindNames = []string{"NAME", "NUMBER", "STRING", "SLASH", "PLUS", "STAR", "REGEX", "TEMPLATE", "WORD", lexer.LexErrorTypeName}

// randomToken is a token with a random type name (sometimes none, so the
// built-in type's name is used) and a random built-in type, sometimes a
// LEX_ERROR.
func randomToken(r *rand.Rand) lexer.Token {
	types := []lexer.TokenType{lexer.TokenName, lexer.TokenNumber, lexer.TokenString, lexer.TokenSlash, lexer.TokenPlus, lexer.TokenStar}
	t := lexer.Token{Type: types[r.Intn(len(types))]}
	switch r.Intn(4) {
	case 0: // no type name: matched through the built-in type's name
	case 1:
		t.Type, t.TypeName = lexer.TokenLexError, lexer.LexErrorTypeName
	default:
		t.TypeName = relexKindNames[r.Intn(len(relexKindNames))]
	}
	return t
}

// TestRelexKindSetMatchesTheLinearScan: kindSet.has is exactly the OR of
// tokenHasType over the kinds, which is what isRelexable used to compute.
func TestRelexKindSetMatchesTheLinearScan(t *testing.T) {
	r := rand.New(rand.NewSource(22360))
	for trial := 0; trial < 2000; trial++ {
		var kinds []relexKind
		for _, name := range relexKindNames {
			if r.Intn(3) == 0 {
				kinds = append(kinds, relexKind{name, stringToTokenType(name)})
			}
		}
		set := newKindSet(kinds)
		for i := 0; i < 20; i++ {
			tok := randomToken(r)
			want := false
			for _, k := range kinds {
				want = want || tokenHasType(&tok, k.name, k.typ)
			}
			if got := set.has(&tok); got != want {
				t.Fatalf("kinds %v, token %+v: has %v, scan %v", kinds, tok, got, want)
			}
		}
	}
	if (kindSet{}).has(&lexer.Token{TypeName: "NAME"}) || !(kindSet{}).empty() {
		t.Fatal("the zero kindSet is empty")
	}
}

// TestRelexTableMatchesTheFirstMatchScan: modeFor gives the mode of the
// FIRST declared source the token matches, what tryRelex's scan found,
// including when a token matches one source by name and an earlier or later
// one by built-in type.
func TestRelexTableMatchesTheFirstMatchScan(t *testing.T) {
	type alt struct {
		from string
		typ  lexer.TokenType
		mode string
	}
	r := rand.New(rand.NewSource(7))
	for trial := 0; trial < 2000; trial++ {
		var alts []alt
		table := newRelexTable()
		for i := 0; i < 1+r.Intn(8); i++ {
			from := relexKindNames[r.Intn(len(relexKindNames))]
			a := alt{from, stringToTokenType(from), fmt.Sprintf("m%d", i)}
			table.add(len(alts), a.from, a.typ, a.mode)
			alts = append(alts, a)
		}
		for i := 0; i < 20; i++ {
			tok := randomToken(r)
			want := ""
			for _, a := range alts {
				if tokenHasType(&tok, a.from, a.typ) {
					want = a.mode
					break
				}
			}
			if got := table.modeFor(&tok); got != want {
				t.Fatalf("alts %v, token %+v: modeFor %q, scan %q", alts, tok, got, want)
			}
		}
	}
	// The case the tie-break exists for: SLASH by built-in type is declared
	// first, the token's own type name second.
	table := newRelexTable()
	table.add(0, "SLASH", lexer.TokenSlash, "first")
	table.add(1, "REGEX", stringToTokenType("REGEX"), "second")
	if got := table.modeFor(&lexer.Token{Type: lexer.TokenSlash, TypeName: "REGEX"}); got != "first" {
		t.Fatalf("tie-break: %q", got)
	}
}

// TestRelexRefusesOversizedHandBuiltRules: a grammar built in code is held
// to the caps a `relex:` section is parsed under.
func TestRelexRefusesOversizedHandBuiltRules(t *testing.T) {
	sources := func(n int) []string {
		out := make([]string, n)
		for i := range out {
			out[i] = fmt.Sprintf("T%d", i)
		}
		return out
	}
	rules := func(n, from int) []grammartools.RelexRule {
		out := make([]grammartools.RelexRule, n)
		for i := range out {
			out[i] = grammartools.RelexRule{Target: fmt.Sprintf("X%d", i), From: sources(from), Mode: "m", LineNumber: i + 1}
		}
		return out
	}
	for _, tc := range []struct {
		name  string
		rules []grammartools.RelexRule
		want  string // "" = accepted
	}{
		{"at the pair cap", rules(grammartools.MaxRelexPairs/grammartools.MaxRelexFrom, grammartools.MaxRelexFrom), ""},
		{"one pair over", append(rules(grammartools.MaxRelexPairs/grammartools.MaxRelexFrom, grammartools.MaxRelexFrom),
			grammartools.RelexRule{Target: "Z", From: []string{"T0"}, Mode: "m", LineNumber: 99}), "too many relex (target, from) pairs: 4097 (max 4096)"},
		{"too many sources", rules(1, grammartools.MaxRelexFrom+1), "has 65 sources (max 64)"},
		{"too many rules", rules(grammartools.MaxRelexRules+1, 0), "too many relex rules: 4097 (max 4096)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			pg := mustParserGrammar(t, relexRules)
			pg.Relex = tc.rules
			_, err := CompileGrammar(pg)
			if tc.want == "" {
				if err != nil {
					t.Fatalf("refused at the cap: %v", err)
				}
				return
			}
			if err == nil || !strings.Contains(err.Error(), tc.want) {
				t.Fatalf("want %q, got %v", tc.want, err)
			}
		})
	}
}

// TestRelexRefusesALexerThatIsNotFresh: the Python port's repro. A parse
// that fails part way leaves its lexer behind the start; a second parser on
// that lexer once parsed the rest and returned a tree for a suffix.
func TestRelexRefusesALexerThatIsNotFresh(t *testing.T) {
	pg := mustParserGrammar(t, relexDiv+relexRules)
	lc := mustCompileLexer(t, mustTokenGrammar(t, relexTokens))

	t.Run("reused after a failed parse", func(t *testing.T) {
		lx := lc.NewLexer("a ) b; c;")
		if _, err := NewGrammarParserWithLexer[lexer.LexerSnapshot](lx, pg, Options{}).Parse(); err == nil {
			t.Fatal("the first parse should fail at ')'")
		}
		_, err := NewGrammarParserWithLexer[lexer.LexerSnapshot](lx, pg, Options{}).Parse()
		wantErr(t, err, ErrLexerInUse, ErrLexerInUse.Error())
	})
	t.Run("not at the start", func(t *testing.T) {
		lx := lc.NewLexer("a; b;")
		if _, err := lx.NextTokenInMode(""); err != nil {
			t.Fatal(err)
		}
		_, err := NewGrammarParserWithLexer[lexer.LexerSnapshot](lx, pg, Options{}).Parse()
		wantErr(t, err, ErrLexerInUse, "(offset 1)")
		// Refused on the offset, so the lexer was not claimed.
		if !lx.Claim() {
			t.Fatal("a lexer refused for its offset must be left unclaimed")
		}
	})
	t.Run("claimed by another parser", func(t *testing.T) {
		lx := lc.NewLexer("a; b;")
		first := NewGrammarParserWithLexer[lexer.LexerSnapshot](lx, pg, Options{})
		_, err := NewGrammarParserWithLexer[lexer.LexerSnapshot](lx, pg, Options{}).Parse()
		wantErr(t, err, ErrLexerInUse, "another parser claimed it")
		// The first parser still owns it and parses.
		mustLeaves(t)(first.Parse())
	})
	t.Run("no lexer", func(t *testing.T) {
		_, err := NewGrammarParserWithLexer[lexer.LexerSnapshot](nil, pg, Options{}).Parse()
		wantErr(t, err, ErrLexerInUse, "(no lexer)")
		var typedNil *lexer.GrammarLexer
		_, err = NewGrammarParserWithLexer[lexer.LexerSnapshot](typedNil, pg, Options{}).Parse()
		wantErr(t, err, ErrLexerInUse, "panicked")
	})
	t.Run("a compile error wins and claims nothing", func(t *testing.T) {
		lx := lc.NewLexer("a;")
		bad := mustParserGrammar(t, relexRules)
		bad.Relex = []grammartools.RelexRule{{Target: "SLASH", From: []string{"SLASH"}, Mode: "div"}}
		if _, err := NewGrammarParserWithLexer[lexer.LexerSnapshot](lx, bad, Options{}).Parse(); err == nil || errors.Is(err, ErrLexerInUse) {
			t.Fatalf("want the compile error, got %v", err)
		}
		if !lx.Claim() {
			t.Fatal("a parser that failed to compile must not claim its lexer")
		}
	})
}

// sneakyLexer moves itself one token on, behind the parser's back, the
// skipAt-th time the parser asks it for a snapshot.
type sneakyLexer struct {
	*lexer.GrammarLexer
	snaps, skipAt int
}

func (l *sneakyLexer) Snapshot() (lexer.LexerSnapshot, error) {
	l.snaps++
	if l.snaps == l.skipAt {
		if _, err := l.GrammarLexer.NextTokenInMode(""); err != nil {
			return lexer.LexerSnapshot{}, err
		}
	}
	return l.GrammarLexer.Snapshot()
}

// TestRelexRefusesALexerMovedBehindItsBack: the claim stops other parsers,
// not the caller, who still holds the lexer. Moving it between parser
// construction and Parse, or during the parse, fails the parse instead of
// letting it continue from wherever the lexer was left.
func TestRelexRefusesALexerMovedBehindItsBack(t *testing.T) {
	pg := mustParserGrammar(t, relexDiv+relexRules)
	lc := mustCompileLexer(t, mustTokenGrammar(t, relexTokens))

	t.Run("before Parse", func(t *testing.T) {
		lx := lc.NewLexer("a; b;")
		p := NewGrammarParserWithLexer[lexer.LexerSnapshot](lx, pg, Options{})
		if _, err := lx.NextTokenInMode(""); err != nil { // "a"
			t.Fatal(err)
		}
		_, err := p.Parse()
		wantErr(t, err, ErrLexerFailed, ErrLexerMoved.Error())
	})
	t.Run("during the parse", func(t *testing.T) {
		for skipAt := 1; skipAt <= 6; skipAt++ {
			lx := &sneakyLexer{GrammarLexer: lc.NewLexer("a; b / c; d;"), skipAt: skipAt}
			_, err := NewGrammarParserWithLexer[lexer.LexerSnapshot](lx, pg, Options{}).Parse()
			wantErr(t, err, ErrLexerFailed, ErrLexerMoved.Error())
		}
	})
	t.Run("control: an honest lexer parses", func(t *testing.T) {
		lx := &sneakyLexer{GrammarLexer: lc.NewLexer("a; b / c; d;"), skipAt: -1}
		mustLeaves(t)(NewGrammarParserWithLexer[lexer.LexerSnapshot](lx, pg, Options{}).Parse())
	})
}

// countingScripted counts the lexing calls of a scriptedLexer.
type countingScripted struct {
	*scriptedLexer
	lexes int
}

func (l *countingScripted) NextTokenInMode(mode string) (lexer.Token, error) {
	l.lexes++
	return l.scriptedLexer.NextTokenInMode(mode)
}

// TestRelexReadingCacheIsKeyedByMode: after 512 modes have been tried at a
// token, peeking it again in the first one is one cache hit: one unit of
// work and no lexing, as it is after one mode.
func TestRelexReadingCacheIsKeyedByMode(t *testing.T) {
	lx := &countingScripted{scriptedLexer: scripted("REGEX", "NAME")}
	s := newLexerTokenSource[int](lx, newKindSet([]relexKind{{"REGEX", stringToTokenType("REGEX")}}))
	buf := &[]lexer.Token{}
	for i := 0; i < 512; i++ {
		if _, ok := s.peekAt(buf, 0, fmt.Sprintf("m%d", i)); !ok {
			t.Fatalf("peek %d: %v", i, s.failure())
		}
	}
	lexes, work := lx.lexes, s.workCount()
	tok, ok := s.peekAt(buf, 0, "m0")
	if !ok || tok.TypeName != "SLASH" {
		t.Fatalf("cached peek: %+v %v", tok, ok)
	}
	if lx.lexes != lexes || s.workCount()-work != 1 {
		t.Fatalf("a cached reading lexed %d times and cost %d", lx.lexes-lexes, s.workCount()-work)
	}
	if len(s.readings[0]) != 513 { // 512 modes and the first reading ("")
		t.Fatalf("%d readings at token 0", len(s.readings[0]))
	}
}
