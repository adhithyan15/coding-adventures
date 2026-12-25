package parser_test

import (
	"fmt"

	grammartools "github.com/adhithyan15/coding-adventures/code/packages/go/grammar-tools"
	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
)

// A lexer that tries REGEX before SLASH reads "/ b /" in "a / b / c" as one
// regular expression. The relex rule lets the parser, which expects a SLASH
// after `a`, ask the lexer to read that text again in its `div` mode, where
// "/" is a SLASH. The parser pulls tokens from the lexer as it goes, so it
// can do that; over a finished token slice it could not.
func ExampleNewGrammarParserWithLexer() {
	tg, _ := grammartools.ParseTokenGrammar(`NAME = /[a-z]+/
REGEX = /\/[^\/\n]+\//
SLASH = /\//
skip:
  WS = /[ \t]+/
group div:
  SLASH = /\//
`)
	pg, _ := grammartools.ParseParserGrammar("relex:\n  SLASH from REGEX in mode div\n" +
		"expr = NAME { SLASH NAME } ;\n")
	lx, _ := lexer.Compile(tg)

	// The type argument names the lexer's snapshot type: Go cannot infer it
	// from a concrete lexer that implements ResumableLexer.
	p := parser.NewGrammarParserWithLexer[lexer.LexerSnapshot](lx.NewLexer("a / b / c"), pg, parser.Options{})
	ast, err := p.Parse()
	if err != nil {
		fmt.Println(err)
		return
	}
	for _, ch := range ast.Children {
		if t, ok := ch.(lexer.Token); ok {
			fmt.Printf("%s %q\n", t.TypeName, t.Value)
		}
	}
	st := p.RelexStats()
	fmt.Println("re-read attempts:", st.Attempts, "within budget:", st.Work <= st.Budget)
	// Output:
	// NAME "a"
	// SLASH "/"
	// NAME "b"
	// SLASH "/"
	// NAME "c"
	// re-read attempts: 1 within budget: true
}
