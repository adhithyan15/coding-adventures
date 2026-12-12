package main

import (
	"go/ast"
	"testing"
)

func TestNormalizedSourcePathsMixedWindowsVolumes(t *testing.T) {
	left, right := `C:\pkg\a.go`, `D:\pkg\a.go`
	got := normalizedSourcePaths(map[string]*ast.File{left: {}, right: {}})
	if got[left] != "C/pkg/a.go" || got[right] != "D/pkg/a.go" {
		t.Fatalf("mixed-drive paths were not kept distinct and normalized: %#v", got)
	}
}
