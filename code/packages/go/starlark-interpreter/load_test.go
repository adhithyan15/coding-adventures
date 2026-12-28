// load(), limits on files, and error reporting.
package starlarkinterpreter

import (
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"

	starlarkvm "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-vm"
)

func wantError(t *testing.T, interp *StarlarkInterpreter, source string, kind starlarkvm.ErrorKind, contains string) {
	t.Helper()
	_, err := interp.Interpret(source)
	var e *EvalError
	if !errors.As(err, &e) || e.Kind != kind || !strings.Contains(e.Error(), contains) {
		t.Errorf("%.80q: got %v, want %v containing %q", source, err, kind, contains)
	}
}

func TestLoadErrorsNameTheFile(t *testing.T) {
	cause := errors.New("disk on fire")
	broken := NewInterpreter(WithFileResolver(func(string) (string, error) { return "", cause }))
	if _, err := broken.Interpret("load(\"x\", \"y\")\n"); !errors.Is(err, cause) {
		t.Errorf("cause lost: %v", err)
	}
	files := DictResolver(map[string]string{
		"a": "load(\"b\", \"v\")\n", "b": "load(\"a\", \"v\")\n",
		"bad": "x = 1\ny = x // 0\n", "syn": "def\n",
		"lib": "v = [1]\n", "again": "load(\"lib\", \"v\")\n",
	})
	interp := NewInterpreter(WithFileResolver(files))
	wantError(t, interp, "load(\"a\", \"v\")\n", starlarkvm.RuntimeError, "circular")
	wantError(t, interp, "load(\"bad\", \"x\")\n", starlarkvm.RuntimeError, "bad:")
	wantError(t, interp, "load(\"syn\", \"x\")\n", starlarkvm.SyntaxError, "syn:")
	// A failed load is not remembered as a success or as "in progress".
	wantError(t, interp, "load(\"bad\", \"x\")\n", starlarkvm.RuntimeError, "division")
	// No re-export, and loaded values are frozen.
	wantError(t, interp, "load(\"again\", \"v\")\n", starlarkvm.RuntimeError, "no symbol")
	wantError(t, interp, "load(\"lib\", \"v\")\nv.append(2)\n", starlarkvm.RuntimeError, "frozen")
}

func TestFileLimits(t *testing.T) {
	small := NewInterpreter(WithLimits(starlarkvm.Limits{MaxSourceBytes: 100, MaxTokens: 50, MaxModules: 1}),
		WithFileResolver(DictResolver(map[string]string{"a": "v = 1\n", "b": "v = 2\n"})))
	wantError(t, small, strings.Repeat("#", 101), starlarkvm.LimitError, "larger")
	wantError(t, small, "x = 1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1\n", starlarkvm.LimitError, "tokens")
	wantError(t, small, "load(\"a\", a = \"v\")\nload(\"b\", b = \"v\")\n", starlarkvm.LimitError, "files")
	wantError(t, NewInterpreter(), "x = "+strings.Repeat("1+", 200000)+"1\n", starlarkvm.LimitError, "")
	wantError(t, NewInterpreter(), "#"+strings.Repeat("a", 2<<20), starlarkvm.LimitError, "larger")
	wantError(t, NewInterpreter(WithMaxRecursionDepth(1)), "def a():\n    pass\ndef b():\n    a()\nb()\n", starlarkvm.LimitError, "call depth")
	// Text that cannot be lexed is a syntax error, not a limit.
	wantError(t, NewInterpreter(), "class = 1\n", starlarkvm.SyntaxError, "")
}

// A result too large to convert, and a file that fails to evaluate, are errors.
func TestResultAndFileFailures(t *testing.T) {
	source := "def f():\n    x = (1,)\n    for i in range(60):\n        x = (x, x)\n    return x\ny = f()\n"
	wantError(t, NewInterpreter(), source, starlarkvm.LimitError, "")
	path := filepath.Join(t.TempDir(), "bad.star")
	if err := os.WriteFile(path, []byte("x = y\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := InterpretFile(path); err == nil || !strings.Contains(err.Error(), "not defined") {
		t.Errorf("error = %v", err)
	}
}
