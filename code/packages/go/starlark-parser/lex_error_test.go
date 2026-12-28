package starlarkparser

import (
	"errors"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
)

// A refusal by the lexer keeps its type and position.
func TestLexErrorUnwraps(t *testing.T) {
	_, err := ParseStarlark("x = $\n")
	var wrapped *LexError
	var refused *lexer.LexError
	if !errors.As(err, &wrapped) || !errors.As(err, &refused) || refused.Column != 5 {
		t.Errorf("got %v", err)
	}
}
