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

// The rest of a line that a closing bracket is on still belongs to the logical
// line: its spaces are skipped even in a grammar with no whitespace skip (most
// of the Python grammars), as they are inside the brackets.
func TestSpacesAfterAContinuedLineClosesItsBracket(t *testing.T) {
	grammar, err := grammartools.ParseTokenGrammar(strings.Replace(indentationBracketGrammar, "  WHITESPACE = /[ \\t]+/\n", "", 1))
	if err != nil {
		t.Fatal(err)
	}
	compiled, err := Compile(grammar)
	if err != nil {
		t.Fatal(err)
	}
	tokens, err := compiled.Tokenize("(1\n)  -2 \t# c\n(3\n)\n")
	if err != nil {
		t.Fatal(err)
	}
	var names []string
	for _, tok := range tokens {
		names = append(names, tok.TypeName)
	}
	if got := strings.Join(names, " "); got != "LPAREN INT RPAREN MINUS INT NEWLINE LPAREN INT RPAREN NEWLINE EOF" {
		t.Errorf("got %s", got)
	}
}
