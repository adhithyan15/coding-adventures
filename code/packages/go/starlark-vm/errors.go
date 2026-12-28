// errors.go -- every failure is a typed *EvalError.
//
// The evaluator's one rule (issue #24128) is that it never answers with a
// made-up value.  A construct is either evaluated as Starlark says, or the
// whole evaluation stops with one of these errors.
//
// Inside the evaluator errors travel by panic, which keeps a tree-walking
// interpreter readable: an expression can fail at any depth without every
// caller testing for it.  The panic never leaves the package; guard() turns it
// back into an ordinary Go error at the public boundary.
package starlarkvm

import (
	"errors"
	"fmt"
	"strings"
	"unicode/utf8"

	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
	starlarkcompiler "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-ast-to-bytecode-compiler"
)

// ErrorKind says which stage refused the program.
type ErrorKind int

const (
	// SyntaxError: the source does not lex, parse or pass the static checks.
	// Nothing was executed.
	SyntaxError ErrorKind = iota
	// RuntimeError: execution started and then failed.
	RuntimeError
	// LimitError: a resource bound (steps, memory, depth) was exceeded.
	LimitError
	// InternalError: a bug in the evaluator or a library below it.
	InternalError
)

var kindNames = [...]string{"syntax error", "runtime error", "limit exceeded", "internal error"}

func (k ErrorKind) String() string { return kindNames[k] }

// EvalError is the only error type Interpret returns.  Msg can quote text from
// the evaluated file, so escape it before printing it somewhere that
// interprets control sequences.
type EvalError struct {
	Kind   ErrorKind
	Msg    string
	File   string // load() label, or "" for the source passed to Interpret
	Line   int    // 1-based; 0 when unknown
	Column int
	Err    error // underlying cause, for errors.Is / errors.As
}

func (e *EvalError) Error() string {
	var where strings.Builder
	if e.File != "" {
		where.WriteString(e.File + ":")
	}
	if e.Line > 0 {
		fmt.Fprintf(&where, "%d:%d:", e.Line, e.Column)
	}
	if where.Len() > 0 {
		return fmt.Sprintf("starlark %s: %s %s", e.Kind, where.String(), e.Msg)
	}
	return fmt.Sprintf("starlark %s: %s", e.Kind, e.Msg)
}

// Unwrap exposes the underlying cause.
func (e *EvalError) Unwrap() error { return e.Err }

// maxMessage bounds how much of a program's own data an error repeats.
const maxMessage = 300

func clip(s string) string {
	if len(s) <= maxMessage {
		return s
	}
	cut := maxMessage
	for cut > 0 && !utf8.RuneStart(s[cut]) {
		cut--
	}
	return s[:cut] + "..."
}

// fail stops evaluation with a runtime error.
func fail(format string, args ...interface{}) {
	panic(&EvalError{Kind: RuntimeError, Msg: clip(fmt.Sprintf(format, args...))})
}

// exceeded stops evaluation because a resource bound was hit.
func exceeded(format string, args ...interface{}) {
	panic(&EvalError{Kind: LimitError, Msg: fmt.Sprintf(format, args...)})
}

// guard runs fn and turns anything it panics with into an *EvalError.
//
// The recover is what makes "the interpreter never panics" true even for a bug
// we have not found: it surfaces as InternalError, which the fuzz test treats
// as a failure.  (A Go stack overflow cannot be recovered, which is why depth
// is bounded explicitly instead.)
func guard(fn func()) (err error) {
	defer func() {
		r := recover()
		if r == nil {
			return
		}
		switch v := r.(type) {
		case *EvalError:
			err = v
		case error:
			err = &EvalError{Kind: InternalError, Msg: clip(v.Error()), Err: v}
		default:
			err = &EvalError{Kind: InternalError, Msg: clip(fmt.Sprint(v))}
		}
	}()
	fn()
	return nil
}

// syntaxError classifies what the lexer or parser reported.
func syntaxError(cause error) *EvalError {
	// The three types below mean "this text is not Starlark". Anything else
	// is a bug or a recovered panic somewhere under us, and must not pass for
	// a syntax error: a host may treat those leniently (the build tool falls
	// back to reading the file as shell).
	e := &EvalError{Kind: InternalError, Msg: clip(cause.Error()), Err: cause}
	var le *lexer.LexError
	if errors.As(cause, &le) {
		e.Kind, e.Line, e.Column = SyntaxError, le.Line, le.Column
	}
	var pe *parser.GrammarParseError
	if errors.As(cause, &pe) {
		e.Kind, e.Line, e.Column = SyntaxError, pe.Tok.Line, pe.Tok.Column
	}
	var ce *starlarkcompiler.SyntaxError
	if errors.As(cause, &ce) {
		e.Kind, e.Line, e.Column, e.Msg = SyntaxError, ce.Line, ce.Column, clip(ce.Msg)
	}
	for _, limit := range []error{parser.ErrMaxDepth, parser.ErrMaxTokens, parser.ErrMaxMemoSlots} {
		if errors.Is(cause, limit) {
			e.Kind = LimitError
		}
	}
	return e
}

// SyntaxFailure wraps an error from the lexer, parser or compiler.
func SyntaxFailure(cause error) *EvalError { return syntaxError(cause) }
