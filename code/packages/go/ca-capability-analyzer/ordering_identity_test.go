package main

import (
	"go/ast"
	"go/parser"
	"go/token"
	"path/filepath"
	"testing"
)

// TestNormalizedSourceIdentityCarriesNamespaceAndAliasRank keeps the
// implementation metadata assertions beside the public regression without
// changing the frozen public ordering oracle.
func TestNormalizedSourceIdentityCarriesNamespaceAndAliasRank(t *testing.T) {
	absolute, err := filepath.Abs(filepath.Join(t.TempDir(), "p", "a.go"))
	if err != nil {
		t.Fatal(err)
	}
	names := []string{"@absolute/a.go", "./a.go", "a.go", absolute}
	fset := token.NewFileSet()
	files := make(map[string]*ast.File, len(names))
	for _, name := range names {
		parsed, err := parser.ParseFile(fset, name, "package fixture\n", 0)
		if err != nil {
			t.Fatal(err)
		}
		files[name] = parsed
	}
	got := normalizedSourceIdentities(files)
	want := map[string]sourceIdentity{
		"@absolute/a.go": {path: "@absolute/a.go", namespace: sourceNamespaceRelative, aliasRank: 0},
		"./a.go":         {path: "a.go", namespace: sourceNamespaceRelative, aliasRank: 0},
		"a.go":           {path: "a.go", namespace: sourceNamespaceRelative, aliasRank: 1},
		absolute:         {path: "a.go", namespace: sourceNamespaceAbsolute, aliasRank: 0},
	}
	for _, name := range names {
		if got[name] != want[name] {
			t.Errorf("%q identity = %#v, want %#v", name, got[name], want[name])
		}
	}
	relative := sourcePosition{path: "a.go", offset: 44, namespace: sourceNamespaceRelative, aliasRank: 1}
	absolutePosition := sourcePosition{path: "a.go", offset: 44, namespace: sourceNamespaceAbsolute, aliasRank: 0}
	if !sourcePositionLess(relative, absolutePosition) || sourcePositionLess(absolutePosition, relative) {
		t.Errorf("relative source identity must precede absolute at an equal normalized key and offset")
	}
}
