package starlark

import (
	"errors"
	"os"
	"path/filepath"
	"testing"
)

// Valid Starlark that declares its targets wrongly stops the run; only a file
// that is not Starlark is left to the shell.
func TestBadTargetsStopTheRunAndSyntaxErrorsDoNot(t *testing.T) {
	for source, stops := range map[string]bool{
		"_targets = 1\n":          true,
		"_targets = \"name\"\n":   true,
		"_targets = {}\n":         true,
		"_targets = [1]\n":        true,
		"_targets = [{}, None]\n": true,
		"echo \"shell\" && ls\n":  false,
		"_targets = [\n":          false,
	} {
		dir := t.TempDir()
		path := filepath.Join(dir, "BUILD")
		if err := os.WriteFile(path, []byte(source), 0o644); err != nil {
			t.Fatal(err)
		}
		_, err := EvaluateBuildFile(path, dir, dir, nil)
		var panicked *PanicError
		if err == nil || errors.As(err, &panicked) != stops {
			t.Errorf("%q: got %v (stops the run: %v)", source, err, stops)
		}
	}
}
