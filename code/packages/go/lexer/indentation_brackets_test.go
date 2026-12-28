package lexer

// Indentation mode ends a logical line at a newline only outside brackets, and
// only a real bracket token changes the depth (issue #24128).

import (
	"strings"
	"testing"

	grammartools "github.com/adhithyan15/coding-adventures/code/packages/go/grammar-tools"
)

const indentationBracketGrammar = `
mode: indentation
NAME = /[a-z]+/
INT = /[0-9]+/
STRING_DQ = /"[^"]*"/ -> STRING
EQUALS = "="
MINUS = "-"
LPAREN = "("
RPAREN = ")"
LBRACKET = "["
RBRACKET = "]"
skip:
  WHITESPACE = /[ \t]+/
  COMMENT = /#[^\n]*/
`

func TestIndentationNewlinesAroundBrackets(t *testing.T) {
	grammar, err := grammartools.ParseTokenGrammar(indentationBracketGrammar)
	if err != nil {
		t.Fatal(err)
	}
	cases := []struct{ source, want string }{
		// A closing bracket on its own line must not swallow the NEWLINE.
		{"x = (1\n)\n-5\n", "NAME EQUALS LPAREN INT RPAREN NEWLINE MINUS INT NEWLINE EOF"},
		{"x = [\n  1 # c\n]\ny = 2\n", "NAME EQUALS LBRACKET INT RBRACKET NEWLINE NAME EQUALS INT NEWLINE EOF"},
		// A string that spells a bracket is not a bracket.
		{"x = \"(\"\ny = 2\n", "NAME EQUALS STRING NEWLINE NAME EQUALS INT NEWLINE EOF"},
		{"x = (\")\"\n)\ny = 2\n", "NAME EQUALS LPAREN STRING RPAREN NEWLINE NAME EQUALS INT NEWLINE EOF"},
	}
	for _, c := range cases {
		var got []string
		for _, tok := range NewGrammarLexer(c.source, grammar).Tokenize() {
			got = append(got, tok.TypeName)
		}
		if strings.Join(got, " ") != c.want {
			t.Errorf("%q:\n got %s\nwant %s", c.source, strings.Join(got, " "), c.want)
		}
	}
}
