package pilot

// The core takes host services through its ports.  This fails if a core
// package reaches for one itself.  It reads source, so it is a tripwire, not a
// sandbox: a dependency could still do it.

import (
	"go/ast"
	"go/parser"
	"go/token"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"
)

var bannedImports = map[string]bool{"os": true, "os/exec": true, "log": true, "log/slog": true, "syscall": true,
	"net": true, "net/http": true, "time": true, "math/rand": true, "math/rand/v2": true, "crypto/rand": true,
	"io/ioutil": true, "path/filepath": true}

func hostUse(t *testing.T, name string, src any) []string {
	t.Helper()
	f, err := parser.ParseFile(token.NewFileSet(), name, src, 0)
	if err != nil {
		t.Fatal(err)
	}
	var found []string
	for _, i := range f.Imports {
		if p, _ := strconv.Unquote(i.Path.Value); bannedImports[p] {
			found = append(found, "imports "+p)
		}
	}
	ast.Inspect(f, func(n ast.Node) bool {
		if s, ok := n.(*ast.SelectorExpr); ok {
			if x, ok := s.X.(*ast.Ident); ok && x.Name == "fmt" && strings.HasPrefix(s.Sel.Name, "Print") {
				found = append(found, "calls fmt."+s.Sel.Name)
			}
		}
		if c, ok := n.(*ast.CallExpr); ok {
			if i, ok := c.Fun.(*ast.Ident); ok && (i.Name == "print" || i.Name == "println") {
				found = append(found, "calls "+i.Name)
			}
		}
		return true
	})
	return found
}

func TestCoreUsesNoHostService(t *testing.T) {
	// The core, the interface and the pack.
	for _, dir := range []string{".", "../../../../../packages/go/kiln-plugin", "../../../../../kiln/plugins/npm", "../pilotgate"} {
		files, err := filepath.Glob(dir + "/*.go")
		if err != nil {
			t.Fatal(err)
		}
		checked := 0
		for _, f := range files {
			if strings.HasSuffix(f, "_test.go") {
				continue
			}
			checked++
			src, err := os.ReadFile(f)
			if err != nil {
				t.Fatal(err)
			}
			for _, use := range hostUse(t, f, src) {
				t.Error(f + " " + use)
			}
		}
		if checked == 0 {
			t.Error("nothing checked in " + dir)
		}
	}
}

func TestTheBoundaryCheckSees(t *testing.T) {
	got := hostUse(t, "x.go", "package x\nimport (\n\"os/exec\"\n\"fmt\"\n)\nfunc f() { fmt.Println(exec.Command); println() }\n")
	if len(got) != 3 {
		t.Fatal(got)
	}
}
