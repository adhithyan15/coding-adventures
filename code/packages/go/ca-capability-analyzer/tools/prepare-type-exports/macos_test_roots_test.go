package main

import (
	"path/filepath"
	"testing"
)

func physicalTestDir(t *testing.T) string {
	t.Helper()
	dir, err := filepath.EvalSymlinks(t.TempDir())
	if err != nil {
		t.Fatalf("resolve physical test directory: %v", err)
	}
	return dir
}
