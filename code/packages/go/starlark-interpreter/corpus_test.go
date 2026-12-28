// The repository's own Starlark files, and the fuzz test seeded from them.
package starlarkinterpreter

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"

	starlarkvm "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-vm"
)

func starFiles(t testing.TB) map[string]string {
	t.Helper()
	files := map[string]string{}
	root := filepath.Join(repoRoot, "code/packages/starlark")
	err := filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() || !strings.HasSuffix(path, ".star") {
			return err
		}
		data, err := os.ReadFile(path)
		files[path] = string(data)
		return err
	})
	if err != nil || len(files) < 10 {
		t.Fatalf("found %d .star files: %v", len(files), err)
	}
	return files
}

func context(goos string) InterpreterOption {
	return WithGlobals(map[string]interface{}{"_ctx": map[string]interface{}{"version": 1, "os": goos, "arch": "arm64"}})
}

func TestEveryRepositoryStarFileEvaluates(t *testing.T) {
	for path, source := range starFiles(t) {
		if _, err := NewInterpreter(context("linux"), WithFileResolver(repoResolver)).Interpret(source); err != nil {
			t.Errorf("%s: %v", path, err)
		}
	}
}

func TestCmdStarFiltersByPlatform(t *testing.T) {
	const program = `
load("code/packages/starlark/builtins/cmd.star", "cmd", "cmd_windows", "cmd_linux", "cmd_macos", "cmd_unix", "filter_commands")
x = [c["program"] for c in filter_commands([cmd("all"), cmd_windows("win"), cmd_linux("linux"), cmd_macos("mac"), cmd_unix("unix")])]
`
	for goos, want := range map[string]string{
		"linux": "all,linux,unix", "darwin": "all,mac,unix", "windows": "all,win", "freebsd": "all,unix",
	} {
		result, err := NewInterpreter(context(goos), WithFileResolver(repoResolver)).Interpret(program)
		if err != nil {
			t.Fatalf("%s: %v", goos, err)
		}
		var got []string
		for _, p := range result.Variables["x"].([]interface{}) {
			got = append(got, p.(string))
		}
		if strings.Join(got, ",") != want {
			t.Errorf("%s: %v, want %s", goos, got, want)
		}
	}
}

// Any input must produce a result or a typed error: no panic, no internal
// error, and bounded work.
func FuzzInterpret(f *testing.F) {
	for _, source := range starFiles(f) {
		f.Add(source)
	}
	for _, source := range []string{
		"x = [v * 2 for v in [1, 2, 3] if v]\ny = {v: str(v) for v in x}\n",
		"def f(a, b = 1, *c, **d):\n    return (a, b, c, d, lambda: a)\nl = []\nfor i, j in [(1, 2)]:\n    l.append(f(i, *[j], k = 3))\n    break\n",
		"l = [1]\nd = {}\ns = \"a{}\"\nd[\"k\"] = l\nd[\"k\"] += [s.format(l[::-1])]\nl.sort\n",
		"x = sorted([3, 1], key = lambda v: -v, reverse = True)\nload(\"self\", \"x\")\n",
		"x = []\nx.append(x)\ny = str(x)\n", "x = \"%s%(a)d{0!r}\".format(1) % {}\n",
		"x = [1][-9223372036854775807::-9223372036854775807]\n", "x = range(9223372036854775806, -9223372036854775807, -1)\n",
		"def f(*a, **k):\n    return f\nf(*[f], **{\"a\": f})()\n", "x = ((((\n\"\"\"", "x = '''\\", "[\n#\n\"\n]",
	} {
		f.Add(source)
	}
	limits := starlarkvm.Limits{MaxSourceBytes: 1 << 14, MaxTokens: 4000, MaxSteps: 50_000, MaxAllocBytes: 1 << 20, MaxModules: 4}
	f.Fuzz(func(t *testing.T, source string) {
		files := func(label string) (string, error) {
			if label == "self" {
				return source, nil
			}
			return "v = [1]\n", nil
		}
		_, err := NewInterpreter(WithLimits(limits), WithFileResolver(files), context("linux")).Interpret(source)
		var e *EvalError
		if err != nil && (!errors.As(err, &e) || e.Kind == starlarkvm.InternalError) {
			t.Fatalf("%q: %v", source, err)
		}
	})
}
