package parser

// F12: GrammarParser never consumes a LEX_ERROR token
// ====================================================
//
// The lexer's one-token-at-a-time API (lexer.GrammarLexer.NextTokenInMode)
// turns text it cannot lex into a LEX_ERROR token instead of failing, so that
// a parse fails only if it needs that text. That only holds if no grammar
// element accepts one. A LEX_ERROR carries the raw text as its Value, so a
// literal, which matches by value, would take `enum` in `x.enum` (with `enum`
// reserved) as the keyword "enum". These tests are modelled on the Rust
// port's tests/lex_error_tokens.rs, plus the Go engine's own matchers (the
// leading-token alternative run) and the end-of-input check.

import (
	"strings"
	"testing"

	grammartools "github.com/adhithyan15/coding-adventures/code/packages/go/grammar-tools"
	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
)

const lexErrorTokens = "NAME = /[a-z]+/\nDOT = \".\"\nskip:\n  WS = /[ ]+/\n"

// pullLexErrorTokens lexes source one token at a time, as F12's token source
// will, until EOF.
func pullLexErrorTokens(t *testing.T, source string, reserved bool) []lexer.Token {
	t.Helper()
	src := lexErrorTokens
	if reserved {
		src += "reserved:\n  enum\n"
	}
	tg, err := grammartools.ParseTokenGrammar(src)
	if err != nil {
		t.Fatal(err)
	}
	c, err := lexer.Compile(tg)
	if err != nil {
		t.Fatal(err)
	}
	l := c.NewLexer(source)
	var out []lexer.Token
	for i := 0; i <= len(source)+1; i++ {
		tok, err := l.NextTokenInMode("")
		if err != nil {
			t.Fatal(err)
		}
		out = append(out, tok)
		if tok.Type == lexer.TokenEOF {
			return out
		}
	}
	t.Fatal("no EOF")
	return nil
}

func parseLexErrorGrammar(t *testing.T, grammar string, tokens []lexer.Token) (*ASTNode, error) {
	t.Helper()
	pg, err := grammartools.ParseParserGrammar(grammar)
	if err != nil {
		t.Fatal(err)
	}
	return NewGrammarParser(tokens, pg).Parse()
}

const memberGrammar = `prog = NAME DOT ( "enum" | NAME ) ;`

func TestLexErrorALiteralMatchesARealTokenWithThatValue(t *testing.T) {
	// Control: without `enum` reserved, `enum` is a NAME and the literal
	// (first alternative) takes it.
	tokens := pullLexErrorTokens(t, "x.enum", false)
	if _, err := parseLexErrorGrammar(t, memberGrammar, tokens); err != nil {
		t.Fatal(err)
	}
}

func TestLexErrorALiteralNeverMatchesALexErrorWithThatValue(t *testing.T) {
	tokens := pullLexErrorTokens(t, "x.enum", true)
	if bad := tokens[2]; bad.TypeName != lexer.LexErrorTypeName || bad.Value != "enum" || bad.Type != lexer.TokenLexError {
		t.Fatalf("token 2 is %v", bad)
	}
	if _, err := parseLexErrorGrammar(t, memberGrammar, tokens); err == nil {
		t.Fatal("a literal consumed a LEX_ERROR token")
	}
}

func TestLexErrorNoTokenReferenceMatchesALexError(t *testing.T) {
	// Not even a reference spelled LEX_ERROR, and not through the
	// leading-token run of an alternation of token references.
	for _, grammar := range []string{
		"prog = NAME DOT LEX_ERROR ;",
		"prog = NAME DOT NAME ;",
		"prog = NAME DOT ( NAME | DOT | LEX_ERROR ) ;",
		"prog = NAME DOT ( LEX_ERROR | NAME ) NAME ;",
	} {
		tokens := pullLexErrorTokens(t, "x.enum", true)
		if _, err := parseLexErrorGrammar(t, grammar, tokens); err == nil {
			t.Errorf("%s: a LEX_ERROR token was consumed", grammar)
		}
	}
}

func TestLexErrorTheEOFAfterALexErrorIsNeverASuccessfulEnd(t *testing.T) {
	// The lexer returns EOF right after a LEX_ERROR. Grammars that would
	// accept an end of input there (a nullable rule, an explicit EOF, a
	// negative lookahead) must still fail: the LEX_ERROR stands between.
	for _, tc := range []struct{ grammar, source string }{
		{"prog = { NAME } ;", "x y §"},
		{"prog = { NAME } ;", "§"},
		{"prog = NAME EOF ;", "x §"},
		{"prog = NAME !NAME ;", "x §"},
		{"prog = NAME [ DOT ] ;", "x §"},
	} {
		tokens := pullLexErrorTokens(t, tc.source, false)
		last := tokens[len(tokens)-2]
		if last.Type != lexer.TokenLexError || tokens[len(tokens)-1].Type != lexer.TokenEOF {
			t.Fatalf("%q lexed to %v", tc.source, tokens)
		}
		if _, err := parseLexErrorGrammar(t, tc.grammar, tokens); err == nil {
			t.Errorf("%s on %q: the EOF after a LEX_ERROR ended the parse successfully", tc.grammar, tc.source)
		}
		// Control: the same grammar accepts the input without the bad text.
		clean := pullLexErrorTokens(t, strings.TrimSuffix(tc.source, "§"), false)
		if _, err := parseLexErrorGrammar(t, tc.grammar, clean); err != nil {
			t.Errorf("%s on the clean input: %v", tc.grammar, err)
		}
	}
}

func TestLexErrorEitherMarkIsEnough(t *testing.T) {
	// A hand-built token with only the TokenLexError type, or only the
	// LEX_ERROR type name (a grammar may declare a token of that name), is
	// refused just the same, by a token reference and by a literal (which
	// looks at the value alone); the lexer-built controls parse.
	for _, pg := range []string{`prog = NAME NAME ;`, `prog = NAME "y" ;`} {
		for name, bad := range map[string]lexer.Token{
			"type only":      {Type: lexer.TokenLexError, Value: "y", Line: 1, Column: 3},
			"type name only": {Type: lexer.TokenName, Value: "y", Line: 1, Column: 3, TypeName: lexer.LexErrorTypeName},
		} {
			tokens := []lexer.Token{
				{Type: lexer.TokenName, Value: "x", Line: 1, Column: 1, TypeName: "NAME"},
				bad,
				{Type: lexer.TokenEOF, Line: 1, Column: 4, TypeName: "EOF"},
			}
			if _, err := parseLexErrorGrammar(t, pg, tokens); err == nil {
				t.Errorf("%s, %s: consumed", pg, name)
			}
		}
		if _, err := parseLexErrorGrammar(t, pg, pullLexErrorTokens(t, "x y", false)); err != nil {
			t.Fatalf("%s control: %v", pg, err)
		}
	}
	if got := tokenTypeName(lexer.Token{Type: lexer.TokenLexError}); got != lexer.LexErrorTypeName {
		t.Errorf("tokenTypeName = %q", got)
	}
}
