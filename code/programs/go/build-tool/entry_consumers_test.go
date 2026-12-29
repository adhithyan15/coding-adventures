package main

import (
	"bytes"
	"context"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/plan"
)

// consumerFixture is a repository whose last commit points lib's entry from
// its source file into dist/, as #23913 did. stale loads whatever the entry
// names, good builds lib first, broken fails either way, and bare has no
// BUILD but leads to far.
func consumerFixture(t *testing.T) (repo, base string) {
	t.Helper()
	if runtime.GOOS == "windows" {
		t.Skip("the fixture BUILD lines are POSIX sh; the Linux and macOS runs cover the wiring")
	}
	repo = filepath.Join(realTemp(t), "repo")
	git := func(dir string, args ...string) {
		t.Helper()
		cmd := exec.Command("git", append([]string{"-c", "user.name=t", "-c", "user.email=t@example.invalid"}, args...)...)
		cmd.Dir = dir
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git %v: %v\n%s", args, err, out)
		}
	}
	file := func(name, content string) {
		t.Helper()
		path := filepath.Join(repo, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	const root = "code/packages/typescript/"
	manifest := func(name, dependency string) {
		body := `{"name":"` + name + `"`
		if dependency != "" {
			body += `,"dependencies":{"` + dependency + `":"file:../` + dependency + `"}`
		}
		file(root+name+"/package.json", body+"}")
	}
	file(".gitignore", "dist/\n")
	file(root+"lib/package.json", `{"name":"lib","main":"source.js"}`)
	file(root+"lib/source.js", "")
	file(root+"lib/BUILD", "mkdir -p dist && echo ok > dist/index.js\n")
	load := `test -f "../lib/$(sed 's/.*"main":"\([^"]*\)".*/\1/' ../lib/package.json)"` + "\n"
	for name, build := range map[string]string{
		"good":   "cd ../lib && mkdir -p dist && echo ok > dist/index.js\n" + load,
		"stale":  load,
		"broken": "false\n",
	} {
		manifest(name, "lib")
		file(root+name+"/BUILD", build)
	}
	manifest("bare", "lib")
	manifest("far", "bare")
	file(root+"far/BUILD", "true\n")
	file("code/specs/data/ci-package-durations.json",
		`{"schema":"ci-package-durations-v1","unit":"seconds","durations":{"typescript/lib":3}}`)
	if err := os.MkdirAll(repo, 0o755); err != nil {
		t.Fatal(err)
	}
	git(repo, "init", "-q", "-b", "main")
	git(repo, "add", "-A")
	git(repo, "commit", "-q", "-m", "base")
	base = filepath.Join(filepath.Dir(repo), "base")
	git(repo, "worktree", "add", "-q", "--detach", base, "HEAD")
	file(root+"lib/package.json", `{"name":"lib","main":"dist/index.js"}`)
	git(repo, "commit", "-q", "-a", "-m", "point lib at dist")
	return repo, base
}

func TestCleanConsumersEndToEnd(t *testing.T) {
	repo, base := consumerFixture(t)
	run := func(o consumerOptions) (int, string) {
		var out, errs bytes.Buffer
		if o.seed == "" {
			o.seed = "1"
		}
		if o.diffBase == "" {
			o.diffBase = "HEAD^"
		}
		code := runCleanConsumers(repo, newHostGit(repo), o, &out, &errs)
		return code, out.String() + errs.String()
	}

	code, text := run(consumerOptions{dryRun: true})
	if code != 0 || !strings.Contains(text, "Selected (not run) 5 of 5") || !strings.Contains(text, "`package.json: main`") {
		t.Fatalf("dry run: %d\n%s", code, text)
	}

	report := filepath.Join(repo, "report.md")
	code, text = run(consumerOptions{baselineRoot: base, report: report})
	if code != 1 {
		t.Fatalf("exit %d\n%s", code, text)
	}
	for _, want := range []string{
		"typescript/stale: NEW FAILURE", "typescript/broken: pre-existing failure",
		"typescript/good: passed", "typescript/far: passed", "Ran 5 of 5",
	} {
		if !strings.Contains(text, want) {
			t.Errorf("missing %q in\n%s", want, text)
		}
	}
	if data, err := os.ReadFile(report); err != nil || !strings.Contains(string(data), "### New failures (1)") {
		t.Errorf("report: %v\n%s", err, data)
	}
	if err := os.Remove(report); err != nil {
		t.Fatal(err)
	}

	code, text = run(consumerOptions{all: true, shard: "1/4", dryRun: true})
	if code != 0 || !strings.Contains(text, "Shard 1 of 4") {
		t.Errorf("all: %d\n%s", code, text)
	}

	for name, o := range map[string]consumerOptions{
		"seed":               {seed: "x"},
		"shard":              {shard: "0/4"},
		"shard syntax":       {shard: "1"},
		"cap":                {capCount: -1},
		"diff base":          {diffBase: "no-such-ref"},
		"weights":            {weights: "absent.json"},
		"baseline is head":   {baselineRoot: repo},
		"baseline absent":    {baselineRoot: filepath.Join(base, "absent")},
		"baseline not a git": {baselineRoot: t.TempDir()},
		"baseline below top": {baselineRoot: filepath.Join(base, "code")},
		"report outside":     {dryRun: true, report: filepath.Join(repo, "no", "such", "report.md")},
	} {
		if code, text := run(o); code != 2 {
			t.Errorf("%s: exit %d\n%s", name, code, text)
		}
	}

	// A directory inside a checkout is not a checkout.
	below := filepath.Join(base, "code")
	if code, text := run(consumerOptions{baselineRoot: below}); code != 2 || !strings.Contains(text, "is not the top level of a worktree") {
		t.Errorf("baseline subdirectory: %d\n%s", code, text)
	}

	// Git passes over an empty .git directory and answers from the checkout
	// above, so it does not make a directory a checkout. Nor does a .git file
	// that names no git directory.
	ownGit := filepath.Join(below, ".git")
	if err := os.Mkdir(ownGit, 0o755); err != nil {
		t.Fatal(err)
	}
	refused := func(name string) {
		t.Helper()
		code, text := run(consumerOptions{baselineRoot: below})
		if code != 2 || !strings.Contains(text, strconv.Quote(below)+" is not the top level of a worktree") {
			t.Errorf("%s: %d\n%s", name, code, text)
		}
	}
	refused("empty .git directory")
	if err := os.Remove(ownGit); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(ownGit, []byte("not a pointer\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	refused("junk .git file")
	if err := os.Remove(ownGit); err != nil {
		t.Fatal(err)
	}
	// Even a link to the very git directory git would use.
	if err := os.Symlink(filepath.Join(repo, ".git"), ownGit); err != nil {
		t.Fatal(err)
	}
	refused(".git symlink to a directory")
	if err := os.Remove(ownGit); err != nil {
		t.Fatal(err)
	}
	// Nor a link, inside the root, to a file that names that directory.
	pointer := filepath.Join(below, "pointer")
	if err := os.WriteFile(pointer, []byte("gitdir: "+filepath.Join(repo, ".git")+"\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink("pointer", ownGit); err != nil {
		t.Fatal(err)
	}
	refused(".git symlink to a gitdir file")
	for _, top := range []string{repo, base} { // a .git directory, a .git file
		if !ownsGitDir(context.Background(), newHostGit(repo), top) {
			t.Errorf("%s is refused", top)
		}
	}

	// A baseline at the wrong commit would call new failures old.
	cmd := exec.Command("git", "checkout", "-q", "--detach", "main")
	cmd.Dir = base
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("%v\n%s", err, out)
	}
	if code, text := run(consumerOptions{baselineRoot: base}); code != 2 || !strings.Contains(text, "not at the merge base") {
		t.Errorf("stale baseline: %d\n%s", code, text)
	}

	// Work in the way is never removed.
	work := filepath.Join(repo, "code", "packages", "typescript", "lib", "notes.txt")
	if err := os.WriteFile(work, []byte("mine"), 0o644); err != nil {
		t.Fatal(err)
	}
	if code, text := run(consumerOptions{}); code != 2 || !strings.Contains(text, "refusing to clean") {
		t.Errorf("dirty tree: %d\n%s", code, text)
	}
	if _, err := os.Stat(work); err != nil {
		t.Errorf("the untracked file is gone: %v", err)
	}
}

func TestTypescriptNamesAndFileTargets(t *testing.T) {
	if got := typescriptPackageName("code/programs/typescript/x"); got != "typescript/programs/x" {
		t.Error(got)
	}
	if got := typescriptPackageName("code/packages/typescript/x"); got != "typescript/x" {
		t.Error(got)
	}
	got := fileTargets("code/programs/typescript/p", []byte(`{"dependencies":{"a":"file:../../../packages/typescript/a","b":"^1"}}`))
	if len(got) != 1 || got[0] != "code/packages/typescript/a" {
		t.Error(got)
	}
	if fileTargets("d", []byte("{")) != nil {
		t.Error("broken manifest")
	}
}

// commitAll records everything in a test repository.
func commitAll(t *testing.T, repo string) {
	t.Helper()
	for _, args := range [][]string{{"add", "-A"}, {"commit", "-q", "-m", "change"}} {
		cmd := exec.Command("git", append([]string{"-c", "user.name=t", "-c", "user.email=t@example.invalid"}, args...)...)
		cmd.Dir = repo
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git %v: %v\n%s", args, err, out)
		}
	}
}

// A manifest that cannot be read at head must never vanish: it triggers, or,
// when the resolver refuses it too, leaves the run undecided.
func TestUnreadableHeadManifestTriggers(t *testing.T) {
	for name, spoil := range map[string]func(t *testing.T, manifest string){
		"symlink": func(t *testing.T, manifest string) {
			if err := os.WriteFile(manifest+".real", []byte(`{"name":"lib"}`), 0o644); err != nil {
				t.Fatal(err)
			}
			symlinkOrSkip(t, "package.json.real", manifest)
		},
		"dangling symlink": func(t *testing.T, manifest string) {
			symlinkOrSkip(t, "nowhere", manifest)
		},
		"over 1 MiB": func(t *testing.T, manifest string) {
			body := `{"name":"lib","x":"` + strings.Repeat("a", 1<<20) + `"}`
			if err := os.WriteFile(manifest, []byte(body), 0o644); err != nil {
				t.Fatal(err)
			}
		},
	} {
		t.Run(name, func(t *testing.T) {
			repo, _ := consumerFixture(t)
			manifest := filepath.Join(repo, "code", "packages", "typescript", "lib", "package.json")
			if err := os.Remove(manifest); err != nil {
				t.Fatal(err)
			}
			spoil(t, manifest)
			commitAll(t, repo)
			var out, errs bytes.Buffer
			code := runCleanConsumers(repo, newHostGit(repo), consumerOptions{dryRun: true, seed: "1", diffBase: "HEAD^"}, &out, &errs)
			want, status := "`package.json: unreadable at head`", 0
			if name == "over 1 MiB" {
				want, status = "METADATA_UNREADABLE: manifest=code/packages/typescript/lib/package.json", 2
			}
			if code != status || !strings.Contains(out.String(), want) {
				t.Errorf("exit %d\n%s%s", code, out.String(), errs.String())
			}
		})
	}
}

// A Starlark provider runs what its rule generates, never its source lines;
// one that cannot be evaluated stops a run that would execute it.
func TestStarlarkPrerequisites(t *testing.T) {
	repo, _ := consumerFixture(t)
	rule, err := os.ReadFile(filepath.Join("..", "..", "..", "packages", "starlark", "library-rules", "go_library.star"))
	if err != nil {
		t.Fatal(err)
	}
	const load = `load("code/packages/starlark/library-rules/go_library.star", "go_library")` + "\n"
	write := func(name, content string) {
		t.Helper()
		path := filepath.Join(repo, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	write("code/packages/starlark/library-rules/go_library.star", string(rule))
	write("code/packages/go/native/BUILD", load+`_targets = [go_library(name = "native")]`+"\n")
	write("code/packages/typescript/stale/BUILD", "# build-tool: deps=go/native\ntrue\n")

	weights, err := plan.LoadShardWeights(filepath.Join(repo, defaultConsumerWeights), boundedFiles(repo))
	if err != nil {
		t.Fatal(err)
	}
	w, _, err := loadConsumerWorkspace(repo, weights, nil)
	if err != nil {
		t.Fatal(err)
	}
	if got := w.workspace.Prerequisites("typescript/stale"); len(got) != 1 || got[0] != "go/native" {
		t.Fatalf("prerequisites: %v", got)
	}
	commands := strings.Join(w.builds["go/native"].BuildCommands, "; ")
	if !strings.Contains(commands, "go build ./...") || strings.Contains(commands, "load(") {
		t.Errorf("commands of the Starlark provider: %s", commands)
	}

	// Broken: an error only for a run that would execute it.
	write("code/packages/go/native/BUILD", load+"def (\n")
	commitAll(t, repo)
	var out, errs bytes.Buffer
	code := runCleanConsumers(repo, newHostGit(repo), consumerOptions{all: true, seed: "1", diffBase: "HEAD^"}, &out, &errs)
	if code != 2 || !strings.Contains(errs.String(), "evaluating the BUILD of go/native") {
		t.Errorf("exit %d\n%s%s", code, out.String(), errs.String())
	}
	w, _, err = loadConsumerWorkspace(repo, weights, nil)
	if err != nil || w.runnable([]string{"typescript/good"}) != nil {
		t.Errorf("an unused broken BUILD must not stop other consumers: %v", err)
	}

	// A TypeScript BUILD also declares edges, and a runtime error stops a
	// normal build too: both refuse the whole workspace.
	for name, content := range map[string]string{
		"code/packages/typescript/far/BUILD": load + "def (\n",
		"code/packages/go/native/BUILD":      `load("code/absent.star", "go_library")` + "\n",
	} {
		write(name, content)
		if _, _, err := loadConsumerWorkspace(repo, weights, nil); err == nil {
			t.Errorf("%s was accepted", name)
		}
		write(name, "true\n")
	}
}
