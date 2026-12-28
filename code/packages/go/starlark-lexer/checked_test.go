package starlarklexer

import (
	"errors"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
)

// Bad input is a *lexer.LexError with a position; a bug is still a panic.
func TestTokenizeStarlarkChecked(t *testing.T) {
	for _, source := range []string{"x = \"\\q\"\n", "class = 1\n", "x = $\n"} {
		tokens, err := TokenizeStarlarkChecked(source)
		var refused *lexer.LexError
		if !errors.As(err, &refused) || refused.Line != 1 || tokens != nil {
			t.Errorf("%q: %v", source, err)
		}
	}
	if tokens, err := TokenizeStarlarkChecked("x = 1\n"); err != nil || len(tokens) != 5 {
		t.Errorf("valid source: %d tokens, %v", len(tokens), err)
	}
	broken, err := CreateStarlarkLexer("x = 1\n")
	if err != nil {
		t.Fatal(err)
	}
	// A hook standing for a bug in the lexer.
	broken.AddPostTokenize(func([]lexer.Token) []lexer.Token { panic("index out of range") })
	defer func() {
		if recover() != "index out of range" {
			t.Error("the panic was swallowed")
		}
	}()
	_, err = tokenizeChecked(broken)
	t.Errorf("returned %v", err)
}
