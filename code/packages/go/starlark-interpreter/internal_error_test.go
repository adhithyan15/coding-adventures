package starlarkinterpreter

import (
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
	starlarkcompiler "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-ast-to-bytecode-compiler"
	starlarkparser "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-parser"
	starlarkvm "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-vm"
	vm "github.com/adhithyan15/coding-adventures/code/packages/go/virtual-machine"
)

// A panic in the parser or the compiler is reported as an internal error,
// never as a syntax error.
func TestAPanicInTheFrontEndIsAnInternalError(t *testing.T) {
	for name, parse := range map[string]func(string) (*parser.ASTNode, error){
		"panic in the parse step": func(string) (*parser.ASTNode, error) { panic("index out of range") },
		"panic inside the parser": func(source string) (*parser.ASTNode, error) {
			p, err := starlarkparser.CreateStarlarkParser(source)
			if err != nil {
				return nil, err
			}
			p.AddPreParse(nil) // calling it panics
			return p.Parse()
		},
		"panic in the compiler": func(string) (*parser.ASTNode, error) {
			var missing *parser.ASTNode
			return &parser.ASTNode{RuleName: "file", Children: []interface{}{missing}}, nil
		},
	} {
		interp := NewInterpreter(WithCompiler(func(source string) (vm.CodeObject, error) {
			return starlarkcompiler.CompileStarlarkWith(source, parse)
		}))
		t.Log(name)
		wantError(t, interp, "x = 1\n", starlarkvm.InternalError, "")
	}
}
