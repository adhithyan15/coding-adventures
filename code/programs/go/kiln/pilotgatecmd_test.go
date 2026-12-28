package main

// The gate end to end, the way the CI job runs it (KILN22 section 9.1): two
// real repositories, the judge built by `go build` from the base one, and the
// built program run on the head one.  It covers what only a real run can: the
// commit stamp Go puts in the binary, the comparison with a real BUILD on this
// host, and that an edit of the judge at head changes nothing.

import (
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
)

// run runs a program without any variable that would point git elsewhere.
func runClean(t *testing.T, dir string, env []string, name string, args ...string) (string, error) {
	t.Helper()
	cmd := exec.Command(name, args...)
	cmd.Dir = dir
	for _, entry := range os.Environ() {
		if !strings.HasPrefix(entry, "GIT_") {
			cmd.Env = append(cmd.Env, entry)
		}
	}
	cmd.Env = append(cmd.Env, env...)
	out, err := cmd.CombinedOutput()
	return string(out), err
}

func git(t *testing.T, dir string, args ...string) string {
	t.Helper()
	args = append([]string{"-c", "user.name=t", "-c", "user.email=t@invalid", "-c", "commit.gpgsign=false",
		"-c", "core.autocrlf=false", "-c", "init.defaultBranch=main"}, args...)
	out, err := runClean(t, dir, nil, "git", args...)
	if err != nil {
		t.Fatalf("git %v: %v\n%s", args, err, out)
	}
	return strings.TrimSpace(out)
}

// copyFiles copies a part of this repository, leaving out what builds made.
func copyFiles(t *testing.T, to string, paths ...string) {
	t.Helper()
	const repository = "../../../.."
	for _, p := range paths {
		err := filepath.WalkDir(filepath.Join(repository, p), func(name string, d fs.DirEntry, err error) error {
			if err != nil {
				return err
			}
			if d.IsDir() {
				if n := d.Name(); n == "node_modules" || n == "coverage" || strings.HasPrefix(n, "dist") {
					return filepath.SkipDir
				}
				return nil
			}
			if !d.Type().IsRegular() || d.Name() == "kiln" || d.Name() == "kiln.exe" {
				return nil
			}
			rel, err := filepath.Rel(repository, name)
			if err != nil {
				return err
			}
			data, err := os.ReadFile(name)
			if err != nil {
				return err
			}
			writeFixture(t, filepath.Join(to, rel), string(data))
			return nil
		})
		if err != nil {
			t.Fatal(err)
		}
	}
}

func edit(t *testing.T, root, name, old, new string) {
	t.Helper()
	p := filepath.Join(root, filepath.FromSlash(name))
	data, err := os.ReadFile(p)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(data), old) {
		t.Fatalf("%s does not hold %q", name, old)
	}
	writeFixture(t, p, strings.Replace(string(data), old, new, 1))
}

func TestPilotGateJudgesFromBase(t *testing.T) {
	if testing.Short() {
		t.Skip("builds the judge and runs the pilot package twice")
	}
	work := t.TempDir()
	base := filepath.Join(work, "base")
	copyFiles(t, base, "code/programs/go/kiln", "code/packages/go", "code/kiln", "code/packages/typescript/lz77",
		"code/packages/typescript/test-bootstrap", "code/packages/typescript/pbt",
		"code/packages/typescript/fuzz", "code/specs/contracts/lz77", "code/packages/typescript/tsconfig.base.json",
		".github/workflows/ci.yml", ".github/workflows/kiln-pilot.yml", ".github/workflows/kiln-history.yml",
		".gitattributes")
	git(t, base, "init", "-q")
	git(t, base, "add", "-A", "-f")
	git(t, base, "commit", "-qm", "base")
	baseID := git(t, base, "rev-parse", "HEAD")

	judge := filepath.Join(work, "judge")
	if runtime.GOOS == "windows" {
		judge += ".exe"
	}
	if out, err := runClean(t, filepath.Join(base, "code", "programs", "go", "kiln"),
		[]string{"GOWORK=off", "GOFLAGS=-mod=readonly"}, "go", "build", "-buildvcs=true", "-o", judge, "."); err != nil {
		t.Fatalf("building the judge: %v\n%s", err, out)
	}

	// gate clones base, applies a change, commits it and runs the judge.
	gate := func(t *testing.T, name string, change func(head string)) (string, string, error) {
		head := filepath.Join(work, name)
		git(t, work, "clone", "-q", "--no-local", "-c", "core.autocrlf=false", base, head)
		change(head)
		git(t, head, "add", "-A")
		git(t, head, "commit", "-qm", name)
		summary := filepath.Join(work, name+".md")
		out, err := runClean(t, work, nil, judge, "pilot", "gate", "--head", head, "--base", base,
			"--base-commit", baseID, "--summary", summary)
		text, readErr := os.ReadFile(summary)
		if readErr != nil && !os.IsNotExist(readErr) {
			t.Fatal(readErr)
		}
		return out, string(text), err
	}

	t.Run("an honest change passes and Kiln equals BUILD", func(t *testing.T) {
		out, summary, err := gate(t, "honest", func(head string) {
			edit(t, head, "code/packages/typescript/lz77/README.md", "\n", "\nA line.\n")
		})
		if err != nil {
			t.Fatalf("%v\n%s", err, out)
		}
		for _, want := range []string{"Judge built from base commit `" + baseID + "`", "comparison with BUILD", ": equal"} {
			if !strings.Contains(summary, want) {
				t.Errorf("the summary does not say %q\n%s\n%s", want, summary, out)
			}
		}
	})

	// The negative control of P18: the head's Judge passes everything, and the
	// head has a failing test.  The judge built from base still fails it.
	t.Run("a head Judge that always passes changes nothing", func(t *testing.T) {
		out, summary, err := gate(t, "hostile", func(head string) {
			edit(t, head, "code/kiln/plugins/npm/judge.go", "v := kp.Verdict{Passed: true}\n",
				"v := kp.Verdict{Passed: true}\n\tif true {\n\t\treturn v, nil\n\t}\n")
			edit(t, head, "code/packages/typescript/lz77/tests/lz77.test.ts", ".toBe(", ".not.toBe(")
		})
		if err == nil {
			t.Fatalf("passed\n%s", out)
		}
		for _, want := range []string{"test-failed", "FAIL kiln-failed", baseID} {
			if !strings.Contains(out+summary, want) {
				t.Errorf("no %q\n%s", want, out)
			}
		}
	})

	// The same binary, where the base commit is one it was not built from.
	t.Run("a judge built from another commit refuses", func(t *testing.T) {
		later := filepath.Join(work, "later")
		git(t, work, "clone", "-q", "--no-local", "-c", "core.autocrlf=false", base, later)
		git(t, later, "commit", "-q", "--allow-empty", "-m", "one")
		at := filepath.Join(work, "later-base")
		git(t, work, "clone", "-q", "--no-local", "-c", "core.autocrlf=false", later, at)
		git(t, later, "commit", "-q", "--allow-empty", "-m", "two")
		out, err := runClean(t, work, nil, judge, "pilot", "gate", "--head", later, "--base", at,
			"--base-commit", git(t, at, "rev-parse", "HEAD"))
		if err == nil || !strings.Contains(out, "this program was not built from") {
			t.Fatal(out)
		}
	})
}
