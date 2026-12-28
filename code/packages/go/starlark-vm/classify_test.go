package starlarkvm

import (
	"errors"
	"fmt"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
	starlarkcompiler "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-ast-to-bytecode-compiler"
)

// Only what is known to mean "this text is not Starlark" is a syntax error. A
// host may treat a syntax error leniently, so a bug must not look like one.
func TestOnlyKnownErrorTypesAreSyntaxErrors(t *testing.T) {
	for name, c := range map[string]struct {
		err  error
		kind ErrorKind
	}{
		"lexer":            {&lexer.LexError{Line: 2, Column: 3, Message: "bad"}, SyntaxError},
		"parser":           {&parser.GrammarParseError{Message: "bad"}, SyntaxError},
		"compiler":         {&starlarkcompiler.SyntaxError{Msg: "bad"}, SyntaxError},
		"depth":            {&parser.GrammarParseError{Err: parser.ErrMaxDepth}, LimitError},
		"tokens":           {&parser.GrammarParseError{Err: parser.ErrMaxTokens}, LimitError},
		"memo":             {&parser.GrammarParseError{Err: parser.ErrMaxMemoSlots}, LimitError},
		"parser panic":     {errors.New("parser: internal error: index out of range"), InternalError},
		"compiler panic":   {errors.New("starlark compiler: nil pointer dereference"), InternalError},
		"swallowed panic":  {errors.New(`operation "x" failed unexpectedly`), InternalError},
		"wrapped compiler": {fmt.Errorf("parse error: %w", &starlarkcompiler.SyntaxError{Msg: "bad"}), SyntaxError},
	} {
		if got := SyntaxFailure(c.err).Kind; got != c.kind {
			t.Errorf("%s: %v, want %v", name, got, c.kind)
		}
	}
}
