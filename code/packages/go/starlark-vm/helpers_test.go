// Shared helpers: run a program on a Thread, with a loader over a map.
package starlarkvm

import (
	"errors"
	"strings"
	"testing"

	starlarkcompiler "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-ast-to-bytecode-compiler"
)

// interpretWith compiles and runs source; load() reads from files.
func interpretWith(config Config, source string, files map[string]string) (*StarlarkResult, error) {
	var thread *Thread
	run := func(text string) (*Module, error) {
		code, err := starlarkcompiler.CompileStarlark(text)
		if err != nil {
			return nil, SyntaxFailure(err)
		}
		return thread.Run(code)
	}
	config.Load = func(label string) (*Module, error) {
		text, ok := files[label]
		if !ok {
			return nil, errors.New("no file " + label)
		}
		return run(text)
	}
	thread = NewThread(config)
	module, err := run(source)
	if err != nil {
		return nil, err
	}
	variables, err := module.Variables()
	if err != nil {
		return nil, err
	}
	return &StarlarkResult{Variables: variables, Output: thread.Output()}, nil
}

func interpret(source string) (*StarlarkResult, error) {
	return interpretWith(Config{}, source, nil)
}

// wantError runs source and checks the kind and text of its error.
func wantError(t *testing.T, config Config, files map[string]string, source string, kind ErrorKind, contains string) {
	t.Helper()
	_, err := interpretWith(config, source, files)
	var e *EvalError
	if !errors.As(err, &e) || e.Kind != kind || !strings.Contains(e.Error(), contains) {
		t.Errorf("%.80q: got %v, want %v containing %q", source, err, kind, contains)
	}
}
