package main

import (
	"go/ast"
	"go/types"
	"testing"
)

// This source-derived oracle covers a tuple-valued ValueSpec with a blank,
// non-handle middle result and distinct network-handle result ordinals.
func TestA1TupleValueSpecPreservesEachHandleResultOrdinal(t *testing.T) {
	source := `package fixture
import "net"
func swap(left, right net.Conn) (net.Conn, error, net.Conn) { return right, nil, left }
func use() {
    left, _ := net.Dial("tcp", "192.0.2.11:4011")
    right, _ := net.Dial("tcp", "198.51.100.22:4022")
    var first, _, second = swap(left, right)
    _ = first.Close()
    _ = second.Close()
}
`
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
	flow := buildHelperOriginFlow(scope, map[string]*types.Info{"fixture.go": info})

	want := map[string]string{
		"first":  "198.51.100.22:4022",
		"second": "192.0.2.11:4011",
	}
	seen := make(map[string]bool)
	ast.Inspect(file, func(node ast.Node) bool {
		selector, ok := node.(*ast.SelectorExpr)
		if !ok || selector.Sel.Name != "Close" {
			return true
		}
		ident, ok := selector.X.(*ast.Ident)
		if !ok {
			return true
		}
		if _, expected := want[ident.Name]; !expected {
			return true
		}
		object := info.Uses[ident]
		if object == nil {
			t.Errorf("missing typed object for %s.Close", ident.Name)
			return true
		}
		if flow.unknownObjects[object] {
			t.Errorf("%s.Close has an unknown provenance contribution", ident.Name)
			return true
		}
		tokens := flow.tokensForExpr(selector.X, info, "production", "fixture.go")
		if len(tokens) != 1 {
			t.Errorf("%s.Close origin count = %d, want one; tokens=%v", ident.Name, len(tokens), tokens)
			return true
		}
		for token := range tokens {
			if token.target != want[ident.Name] {
				t.Errorf("%s.Close target = %q, want %q", ident.Name, token.target, want[ident.Name])
			}
		}
		seen[ident.Name] = true
		return true
	})
	for name := range want {
		if !seen[name] {
			t.Errorf("independent origin oracle did not observe %s.Close", name)
		}
	}
}
