package main

// The core string check (KILN22 section 3.1).  Kiln's core handles paths,
// bytes, argv, environment pairs and digests; every fact about a language lives
// in its pack.  A string literal is where such a fact would first show up.
// String literals only, because "node" is also a graph term.

import (
	"go/ast"
	"go/parser"
	"go/token"
	"io/fs"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"
)

// assembly is the one file that may name a pack: it imports it.
const assembly = "pilotpacks.go"

var languageWords = []string{"package.json", "npm", "tsc", "typescript", "node_modules", "UV_"}

func languageLiterals(t *testing.T, name string, src []byte) []string {
	t.Helper()
	fset := token.NewFileSet()
	f, err := parser.ParseFile(fset, name, src, 0)
	if err != nil {
		t.Fatal(err)
	}
	var found []string
	ast.Inspect(f, func(n ast.Node) bool {
		lit, ok := n.(*ast.BasicLit)
		if !ok || lit.Kind != token.STRING {
			return true
		}
		text, err := strconv.Unquote(lit.Value)
		if err != nil {
			t.Fatal(err)
		}
		bad := text == "node"
		for _, word := range languageWords {
			bad = bad || strings.Contains(text, word)
		}
		if bad {
			found = append(found, fset.Position(lit.Pos()).String()+": "+lit.Value)
		}
		return true
	})
	return found
}

func TestCoreNamesNoLanguage(t *testing.T) {
	checked := 0
	for _, root := range []string{".", "../../../packages/go/kiln-plugin"} {
		err := filepath.WalkDir(root, func(p string, d fs.DirEntry, err error) error {
			if err != nil {
				return err
			}
			if d.IsDir() && d.Name() == "testdata" {
				return filepath.SkipDir
			}
			if d.IsDir() || !strings.HasSuffix(p, ".go") || strings.HasSuffix(p, "_test.go") || p == assembly {
				return nil
			}
			checked++
			src, err := os.ReadFile(p)
			if err != nil {
				return err
			}
			for _, found := range languageLiterals(t, p, src) {
				t.Error(found)
			}
			return nil
		})
		if err != nil {
			t.Fatal(err)
		}
	}
	if checked < 20 {
		t.Fatalf("only %d files checked", checked)
	}
}

func TestTheStringCheckSees(t *testing.T) {
	src := []byte("package x\n// npm in a comment is fine\nvar a = []string{\"node\", `the tsc`, \"a node of a graph\", \"UV_X\"}\n")
	if got := languageLiterals(t, "x.go", src); len(got) != 3 {
		t.Fatal(got)
	}
}
