package main

// A Starlark BUILD file that evaluates and declares no target fails its
// package. It is never run as shell lines (issue #24229). The steps are driven
// directly, with no process-wide state swapped.

import (
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/executor"
)

// noTargetBuilds evaluate cleanly and declare nothing. The first is the usual
// mistake: a rule returns its target, so a call whose result is dropped
// declares nothing.
var noTargetBuilds = map[string]string{
	"dropped result": "def py_library(name):\n    return {\"rule\": \"py_library\", \"name\": name}\n\npy_library(name = \"x\")\n",
	"empty list":     "def helper():\n    pass\n\n_targets = []\n",
	"late def":       "X = 1\ndef helper():\n    pass\n",
}

func TestAStarlarkBuildWithNoTargetsFailsAndKeepsNoCommands(t *testing.T) {
	for name, build := range noTargetBuilds {
		t.Run(name, func(t *testing.T) {
			root := t.TempDir()
			dir := filepath.Join(root, "pkg")
			if err := os.Mkdir(dir, 0o755); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(filepath.Join(dir, "BUILD"), []byte(build), 0o644); err != nil {
				t.Fatal(err)
			}
			pkg := discovery.Package{
				Name: "python/x", Path: dir, Root: root,
				BuildContent:  build,
				BuildCommands: discovery.ParseLines([]byte(build)),
			}
			want := "STARLARK_NO_TARGETS: pkg/BUILD: no target declared; "

			// A normal build, and a platform view of one.
			packages := []discovery.Package{pkg}
			var failures []string
			count, panicked := evaluateStarlarkBuilds(packages, root, false, func(_ string, err error) {
				failures = append(failures, err.Error())
			})
			platform := []discovery.Package{pkg}
			if other := evaluatePlatformBuilds(platform, runtime.GOOS, root, false); other != nil {
				t.Fatal(other.err)
			}
			if panicked != nil || count != 0 || len(failures) != 1 || !strings.HasPrefix(failures[0], want) {
				t.Fatalf("count %d, panic %v, failures %q", count, panicked, failures)
			}
			for _, got := range []discovery.Package{packages[0], platform[0]} {
				if !got.IsStarlark || len(got.BuildCommands) != 0 || !strings.HasPrefix(got.EvalError, want) {
					t.Errorf("package: %+v", got)
				}
			}

			result := executor.RunPackage(packages[0])
			if result.Status != "failed" || result.ReasonCode != executor.StarlarkNoTargets || result.StepsRun != 0 {
				t.Errorf("result: %+v", result)
			}
		})
	}
}
