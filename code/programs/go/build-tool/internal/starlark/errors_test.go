package starlark

import (
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// evaluate writes files into a repository and evaluates its BUILD file.
func evaluate(t *testing.T, ctx map[string]interface{}, files map[string]string) (*BuildResult, error) {
	t.Helper()
	root := filepath.Join(t.TempDir(), "repo")
	for name, content := range files {
		path := filepath.Join(root, name)
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	return EvaluateBuildFile(filepath.Join(root, "BUILD"), root, root, ctx)
}

func TestContextReachesBuildAndLoadedFiles(t *testing.T) {
	result, err := evaluate(t, BuildContext("linux", "amd64", 2, false, "/r"), map[string]string{
		"r.star": "name = _ctx[\"os\"]\n",
		"BUILD":  "load(\"r.star\", \"name\")\n_targets = [{\"rule\": \"go_library\", \"name\": name + _ctx[\"arch\"]}]\n",
	})
	if err != nil {
		t.Fatal(err)
	}
	if len(result.Targets) != 1 || result.Targets[0].Name != "linuxamd64" {
		t.Errorf("targets = %+v", result.Targets)
	}
}

func TestFailuresThatStopTheRun(t *testing.T) {
	for name, files := range map[string]map[string]string{
		"unsupported builtin": {"BUILD": "x = select({})\n"},
		"missing symbol":      {"BUILD": "load(\"r.star\", \"no\")\n", "r.star": "v = 1\n"},
		"syntax in a rule":    {"BUILD": "load(\"r.star\", \"v\")\n", "r.star": "v = (\n"},
		"leaves the repo":     {"BUILD": "load(\"../outside.star\", \"v\")\n"},
		"absolute label":      {"BUILD": "load(\"/etc/hostname\", \"v\")\n"},
		"endless work":        {"BUILD": "for i in range(3000):\n    for j in range(3000):\n        pass\n"},
	} {
		_, err := evaluate(t, nil, files)
		var stop *PanicError
		if !errors.As(err, &stop) {
			t.Errorf("%s: error = %v, want *PanicError", name, err)
			continue
		}
		if strings.HasPrefix(name, "leaves") && !strings.Contains(stop.Value, "stay inside") {
			t.Errorf("%s: %s", name, stop.Value)
		}
	}
}

func TestShellLikeTextIsNotFatal(t *testing.T) {
	_, err := evaluate(t, nil, map[string]string{"BUILD": "go test ./...\n"})
	var stop *PanicError
	if err == nil || errors.As(err, &stop) {
		t.Errorf("error = %v, want an ordinary error", err)
	}
}

func TestPanicTextAndMessage(t *testing.T) {
	for value, want := range map[any]string{
		"text": "text", errors.New("boom"): "boom", 3: "unprintable panic value",
	} {
		if got := panicText(value); got != want {
			t.Errorf("panicText(%v) = %q", value, got)
		}
	}
	if got := (&PanicError{Value: "x"}).Error(); got != "starlark evaluation failed: x" {
		t.Errorf("Error() = %q", got)
	}
}

func TestBadTargetsAreReported(t *testing.T) {
	root := t.TempDir()
	for name, source := range map[string]string{
		"not a list": "_targets = 1\n",
		"not a dict": "_targets = [1]\n",
	} {
		path := filepath.Join(root, "BUILD")
		if err := os.WriteFile(path, []byte(source), 0o600); err != nil {
			t.Fatal(err)
		}
		if _, err := EvaluateBuildFile(path, root, root, nil); err == nil {
			t.Errorf("%s: no error", name)
		}
	}
	if _, err := EvaluateBuildFile(filepath.Join(root, "absent"), root, root, nil); err == nil {
		t.Error("missing file: no error")
	}
}

// Every rule kind has commands, whatever the runner.
func TestGenerateCommandsForEveryRule(t *testing.T) {
	for _, rule := range []string{"py_library", "py_binary", "go_library", "go_binary", "ruby_library", "ruby_binary",
		"ts_library", "ts_binary", "rust_library", "rust_binary", "elixir_library", "elixir_binary", "unknown"} {
		for _, runner := range []string{"", "unittest", "vitest", "jest", "minitest", "rspec"} {
			if len(GenerateCommands(Target{Rule: rule, Name: "n", TestRunner: runner, EntryPoint: "main"})) == 0 {
				t.Errorf("%s/%s: no commands", rule, runner)
			}
		}
	}
}
