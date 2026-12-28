package starlark

import (
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
	starlarkcompiler "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-ast-to-bytecode-compiler"
	interpreter "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-interpreter"
	vm "github.com/adhithyan15/coding-adventures/code/packages/go/virtual-machine"
)

// A syntax error lets the caller fall back to reading the file as shell. A bug
// in the front end must not: it stops the run.
func TestAFrontEndPanicStopsTheBuild(t *testing.T) {
	root := t.TempDir()
	path := filepath.Join(root, "BUILD")
	if err := os.WriteFile(path, []byte("echo hello\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	var stop *PanicError
	if _, err := EvaluateBuildFile(path, root, root, nil); err == nil || errors.As(err, &stop) {
		t.Errorf("a shell line is a plain syntax error: %v", err)
	}
	broken := interpreter.WithCompiler(func(source string) (vm.CodeObject, error) {
		return starlarkcompiler.CompileStarlarkWith(source, func(string) (*parser.ASTNode, error) {
			panic("index out of range")
		})
	})
	_, err := evaluateBuildFile(path, root, nil, broken)
	if !errors.As(err, &stop) || !strings.Contains(stop.Value, "internal error") {
		t.Errorf("got %v", err)
	}
}
