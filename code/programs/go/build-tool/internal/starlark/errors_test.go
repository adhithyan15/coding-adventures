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
