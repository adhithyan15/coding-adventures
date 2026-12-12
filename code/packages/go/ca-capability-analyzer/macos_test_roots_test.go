package main

import (
	"path/filepath"
	"runtime"
	"testing"
)

// physicalTestDir returns the physical spelling of a newly owned test directory.
// Production path checks remain strict; test fixtures use this helper before
// deriving any inputs, outputs, or subprocess paths.
func physicalTestDir(t *testing.T) string {
	t.Helper()
	dir, err := filepath.EvalSymlinks(t.TempDir())
	if err != nil {
		t.Fatalf("resolve physical test directory: %v", err)
	}
	return dir
}

func conflictingArchitectureSelector() (string, bool) {
	switch runtime.GOARCH {
	case "amd64":
		return "GOAMD64=v2", true
	case "arm64":
		return "GOARM64=v8.1", true
	case "arm":
		return "GOARM=6", true
	case "386":
		return "GO386=softfloat", true
	case "mips", "mipsle":
		return "GOMIPS=hardfloat", true
	case "mips64", "mips64le":
		return "GOMIPS64=softfloat", true
	default:
		return "", false
	}
}
