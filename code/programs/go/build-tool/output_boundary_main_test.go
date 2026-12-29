package main

// The files the tool's flags name are bounded by where their directory really
// is, not by how the operator spells it (boundaryOf), and the plan it consumes
// is read as a bounded regular file.

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/plan"
)

// anyFiles reads a file a test made itself, wherever it put it.
func anyFiles(path string, maxBytes int) ([]byte, error) {
	return boundedFiles(filepath.Dir(path))(path, maxBytes)
}

// linkedLayout is a checkout with links in it, and two places outside it:
//
//	base/repo/sub/                  a directory of the checkout
//	base/repo/esc   -> ../outside   a committed link that leaves
//	base/repo/in    -> sub          a committed link that stays
//	base/alias      -> repo         the operator's other spelling of the root
//	base/outside/                   must stay empty
//	base/temp/                      an ordinary place outside, like RUNNER_TEMP
//	base/templink   -> temp         the same place through a link of its own
func linkedLayout(t *testing.T, repo string) (base string) {
	t.Helper()
	base = filepath.Dir(repo)
	for _, dir := range []string{filepath.Join(repo, "sub"), filepath.Join(base, "outside"), filepath.Join(base, "temp")} {
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	for link, target := range map[string]string{
		filepath.Join(repo, "esc"):      filepath.Join("..", "outside"),
		filepath.Join(repo, "in"):       "sub",
		filepath.Join(base, "alias"):    repo,
		filepath.Join(base, "templink"): "temp",
	} {
		if err := os.Symlink(target, link); err != nil {
			t.Skipf("cannot create a symlink here: %v", err)
		}
	}
	return base
}

func TestBoundaryOfGoesByWhereTheDirectoryReallyIs(t *testing.T) {
	repo := filepath.Join(realTemp(t), "repo")
	if err := os.Mkdir(repo, 0o755); err != nil {
		t.Fatal(err)
	}
	base := linkedLayout(t, repo)
	alias := filepath.Join(base, "alias")
	temp := filepath.Join(base, "temp")
	sub := filepath.Join("sub", "p.json")

	// Both spellings of the root, as -root and in the path.
	for _, root := range []string{repo, alias} {
		for _, spelled := range []string{repo, alias} {
			for path, want := range map[string]struct{ root, name string }{
				filepath.Join(spelled, "p.json"):        {repo, "p.json"},
				filepath.Join(spelled, "sub", "p.json"): {repo, sub},
				filepath.Join(spelled, "in", "p.json"):  {repo, sub},
				filepath.Join(temp, "p.json"):           {temp, "p.json"},
				filepath.Join(base, "templink", "p"):    {temp, "p"},
			} {
				gotRoot, gotName, err := boundaryOf(root, path)
				if err != nil || gotRoot != want.root || gotName != want.name {
					t.Errorf("boundaryOf(%s, %s) = %s, %s, %v; want %s, %s", root, path, gotRoot, gotName, err, want.root, want.name)
				}
			}
			escaping := filepath.Join(spelled, "esc", "p.json")
			if _, _, err := boundaryOf(root, escaping); err == nil || !strings.Contains(err.Error(), escaping+": a link under the repository root") {
				t.Errorf("boundaryOf(%s, %s) was not refused by name: %v", root, escaping, err)
			}
			if err := replacedFiles(root, 0o644)(escaping, []byte("x")); err == nil {
				t.Errorf("wrote %s", escaping)
			}
			if _, err := boundedFiles(root)(escaping, 9); err == nil {
				t.Errorf("read %s", escaping)
			}
		}
	}

	// A relative path is taken from the working directory.
	t.Chdir(alias)
	if root, name, err := boundaryOf(repo, "p.json"); err != nil || root != repo || name != "p.json" {
		t.Errorf("relative: %s, %s, %v", root, name, err)
	}
	if _, _, err := boundaryOf(repo, filepath.Join("esc", "p.json")); err == nil {
		t.Error("a relative path through the link was not refused")
	}

	// A directory that is not there, and a root that is not there.
	if _, _, err := boundaryOf(repo, filepath.Join(repo, "no", "p.json")); !os.IsNotExist(err) {
		t.Errorf("missing directory: %v", err)
	}
	if _, _, err := boundaryOf(filepath.Join(base, "no"), filepath.Join(temp, "p.json")); !os.IsNotExist(err) {
		t.Errorf("missing root: %v", err)
	}
}

func outputFixture(t *testing.T) (root, base string) {
	t.Helper()
	root = fixtureRepo(t, map[string]string{
		"code/packages/python/demo/BUILD": "echo hi\n",
		"code/specs/data/ci-gates.json":   `{"schema_version":1,"gates":{"demo":{"description":"d","packages":["python/demo"]}}}`,
	})
	// fixtureRepo's directory shares its parent with other temporary
	// directories, so move it under one of its own.
	base = realTemp(t)
	moved := filepath.Join(base, "repo")
	if err := os.Rename(root, moved); err != nil {
		t.Fatal(err)
	}
	linkedLayout(t, moved)
	return moved, base
}

func TestRunWritesThePlanOnlyWhereThePathReallyLeads(t *testing.T) {
	root, base := outputFixture(t)
	alias := filepath.Join(base, "alias")
	for _, path := range []string{
		filepath.Join(alias, "esc", "p.json"),
		filepath.Join(root, "esc", "p.json"),
	} {
		err, out := runBounded(t, "-root", root, "-force", "-emit-plan", path)
		if err == nil || !strings.Contains(out, path+": a link under the repository root leads outside it") {
			t.Errorf("%s: %v\n%.2000s", path, err, out)
		}
		if entries, err := os.ReadDir(filepath.Join(base, "outside")); err != nil || len(entries) != 0 {
			t.Fatalf("something was written outside: %v, %v", entries, err)
		}
	}

	// The controls: each is written, and then consumed.
	t.Chdir(root) // the child runs here, as CI does with -root .
	for _, c := range []struct{ root, path string }{
		{".", "build-plan.json"},
		{root, filepath.Join(root, "sub", "absolute.json")},
		{root, filepath.Join(alias, "aliased.json")},
		{root, filepath.Join(base, "temp", "outside.json")},
		{root, filepath.Join(base, "templink", "linked.json")},
	} {
		err, out := runBounded(t, "-root", c.root, "-force", "-emit-plan", c.path)
		if err != nil {
			t.Fatalf("emit %s: %v\n%.2000s", c.path, err, out)
		}
		err, out = runBounded(t, "-root", c.root, "-force", "-dry-run", "-plan-file", c.path)
		if err != nil || !strings.Contains(out, "Loaded plan: 1 packages from "+c.path) {
			t.Fatalf("consume %s: %v\n%.2000s", c.path, err, out)
		}
	}
}

func TestRunRefusesAHostilePlanFile(t *testing.T) {
	root, base := outputFixture(t)
	oversized := filepath.Join(base, "temp", "oversized.json")
	if err := os.WriteFile(oversized, nil, 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.Truncate(oversized, plan.MaxFileBytes+1); err != nil {
		t.Fatal(err)
	}
	type refusal struct{ path, why string }
	cases := map[string]refusal{
		"too large":   {oversized, "file is larger than 67108864 bytes"},
		"a directory": {filepath.Join(root, "sub"), "not a regular file"},
	}
	if _, err := os.Stat("/dev/zero"); err == nil {
		for name, path := range map[string]string{
			"a link in the checkout": filepath.Join(root, "build-plan.json"),
			"a link outside it":      filepath.Join(base, "temp", "zero.json"),
		} {
			if err := os.Symlink("/dev/zero", path); err != nil {
				t.Fatal(err)
			}
			cases[name] = refusal{path, "path escapes"}
		}
		cases["a device"] = refusal{"/dev/zero", "not a regular file"}
	}
	for name, c := range cases {
		t.Run(name, func(t *testing.T) {
			// The refusal is reported, and discovery takes over.
			err, out := runBounded(t, "-root", root, "-force", "-dry-run", "-plan-file", c.path)
			if err != nil || !strings.Contains(out, "could not read plan file "+c.path) ||
				!strings.Contains(out, c.why) || strings.Contains(out, "Loaded plan") {
				t.Errorf("%v\n%.2000s", err, out)
			}
		})
	}
}

// kilnOutputFixture is outputFixture plus a package for every consumer the
// repository's selector tables name, without which the whole tool will not
// export a Kiln graph.
func kilnOutputFixture(t *testing.T) (root, base string) {
	t.Helper()
	root, base = outputFixture(t)
	consumers := map[string]string{}
	for name := range repositoryInputsByPackage() {
		parts := strings.Split(name, "/")
		dir := "code/packages/" + name
		if len(parts) == 3 && parts[1] == "programs" {
			dir = "code/programs/" + parts[0] + "/" + parts[2]
		}
		consumers[dir+"/BUILD"] = "echo hi\n"
	}
	writeFixture(t, root, consumers)
	return root, base
}

// The other files a flag names. Each is also removed or replaced, so the
// outside directory holds a file at the same name that must survive.
func TestRunBoundsKilnAndResultsOutputs(t *testing.T) {
	for _, c := range []struct {
		flag  string
		kiln  bool
		extra []string // the flags the one under test needs
	}{
		{"-emit-results", false, []string{"-force", "-validate-build-files=false"}},
		{"-emit-kiln-graph", true, []string{"-validate-build-files=false"}},
		{"-emit-kiln-steps", true, []string{"-validate-build-files=false"}},
	} {
		t.Run(c.flag, func(t *testing.T) {
			fixture := outputFixture
			if c.kiln {
				fixture = kilnOutputFixture
			}
			root, base := fixture(t)
			alias := filepath.Join(base, "alias")
			victim := filepath.Join(base, "outside", "out.json")
			if err := os.WriteFile(victim, []byte("keep"), 0o644); err != nil {
				t.Fatal(err)
			}
			run := func(rootFlag, path string) (error, string) {
				args := append([]string{"-root", rootFlag}, c.extra...)
				if c.flag == "-emit-kiln-steps" {
					args = append(args, "-emit-kiln-graph", filepath.Join(base, "temp", "graph.json"))
				}
				return runBounded(t, append(args, c.flag, path)...)
			}

			for _, path := range []string{
				filepath.Join(alias, "esc", "out.json"),
				filepath.Join(root, "esc", "out.json"),
			} {
				err, out := run(root, path)
				if err == nil || !strings.Contains(out, path+": a link under the repository root leads outside it") {
					t.Errorf("%s: %v\n%.2000s", path, err, out)
				}
				if got, err := os.ReadFile(victim); err != nil || string(got) != "keep" {
					t.Fatalf("the file outside was touched: %q, %v", got, err)
				}
				if entries, err := os.ReadDir(filepath.Dir(victim)); err != nil || len(entries) != 1 {
					t.Fatalf("something was written outside: %v, %v", entries, err)
				}
			}

			t.Chdir(root)
			for _, ok := range []struct{ root, path string }{
				{".", "out.json"},
				{root, filepath.Join(root, "sub", "absolute.json")},
				{root, filepath.Join(alias, "aliased.json")},
				{root, filepath.Join(base, "temp", "outside.json")},
				{root, filepath.Join(base, "templink", "linked.json")},
			} {
				// Twice: the second run meets the first one's file.
				for range 2 {
					err, out := run(ok.root, ok.path)
					written, readErr := os.ReadFile(ok.path)
					if err != nil || readErr != nil || !strings.Contains(string(written), `"schema"`) {
						t.Fatalf("%s: %v, %v\n%.2000s", ok.path, err, readErr, out)
					}
				}
			}
		})
	}
}
