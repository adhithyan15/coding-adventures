package cleanconsumers

import (
	"context"
	"errors"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/executor"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitexec"
)

func write(t *testing.T, root, name, content string) {
	t.Helper()
	path := filepath.Join(root, filepath.FromSlash(name))
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
		t.Fatal(err)
	}
}

// repository makes a committed temporary checkout holding files.
func repository(t *testing.T, files map[string]string) (GitTree, func(args ...string)) {
	t.Helper()
	program, err := exec.LookPath("git")
	if err != nil {
		t.Skip("this test needs a git program on PATH")
	}
	if program, err = filepath.Abs(program); err != nil {
		t.Fatal(err)
	}
	root := t.TempDir()
	env := []string{
		"HOME=" + t.TempDir(), "PATH=" + filepath.Dir(program), "SYSTEMROOT=" + os.Getenv("SYSTEMROOT"),
		"GIT_CONFIG_NOSYSTEM=1", "GIT_CONFIG_GLOBAL=" + os.DevNull,
		"GIT_AUTHOR_NAME=t", "GIT_AUTHOR_EMAIL=t@example.invalid",
		"GIT_COMMITTER_NAME=t", "GIT_COMMITTER_EMAIL=t@example.invalid",
	}
	git := func(args ...string) {
		t.Helper()
		cmd := exec.Command(program, args...)
		cmd.Dir, cmd.Env = root, env
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git %v: %v\n%s", args, err, out)
		}
	}
	for name, content := range files {
		write(t, root, name, content)
	}
	git("init", "-q", "-b", "main")
	git("add", "-A")
	git("commit", "-q", "-m", "one")
	return GitTree{Git: gitexec.Git{Program: program, Env: env}, Root: root}, git
}

func read(t *testing.T, root, name string) string {
	t.Helper()
	data, err := os.ReadFile(filepath.Join(root, filepath.FromSlash(name)))
	if err != nil {
		t.Fatal(err)
	}
	return string(data)
}

func exists(root, name string) bool {
	_, err := os.Stat(filepath.Join(root, filepath.FromSlash(name)))
	return err == nil
}

func TestCleanRemovesOutputAndRestoresTrackedFiles(t *testing.T) {
	tree, _ := repository(t, map[string]string{
		".gitignore": "dist/\n", "pkgs/a/lock": "one", "keep/x": "x",
	})
	ctx := context.Background()
	write(t, tree.Root, "pkgs/a/dist/index.js", "built")
	write(t, tree.Root, "keep/dist/index.js", "built")
	if err := tree.Check(ctx, []string{"pkgs"}); err != nil {
		t.Fatalf("ignored output must not count as dirt: %v", err)
	}
	write(t, tree.Root, "pkgs/a/lock", "rewritten by npm")
	write(t, tree.Root, "pkgs/a/untracked", "new")
	// "empty" has no tracked file, which restore alone would reject.
	if err := tree.Clean(ctx, []string{"pkgs", "empty"}); err != nil {
		t.Fatal(err)
	}
	lock, err := os.ReadFile(filepath.Join(tree.Root, "pkgs", "a", "lock"))
	if err != nil || string(lock) != "one" {
		t.Errorf("tracked file not restored: %q %v", lock, err)
	}
	if exists(tree.Root, "pkgs/a/dist") || exists(tree.Root, "pkgs/a/untracked") {
		t.Error("output survived")
	}
	if !exists(tree.Root, "keep/dist/index.js") {
		t.Error("cleaned outside the given paths")
	}
	if err := tree.Clean(ctx, []string{"empty"}); err != nil {
		t.Errorf("nothing tracked: %v", err)
	}
}

func TestCheckRefusesWork(t *testing.T) {
	for _, name := range []string{"pkgs/a/file", "pkgs/a/untracked"} {
		tree, _ := repository(t, map[string]string{"pkgs/a/file": "one"})
		write(t, tree.Root, name, "my work")
		err := tree.Check(context.Background(), []string{"pkgs"})
		if err == nil || !strings.Contains(err.Error(), "modified or untracked") {
			t.Errorf("%s: %v", name, err)
		}
	}
}

func TestAssumeUnchangedEditsSurvive(t *testing.T) {
	tree, git := repository(t, map[string]string{"pkgs/a/config": "one"})
	git("update-index", "--assume-unchanged", "pkgs/a/config")
	write(t, tree.Root, "pkgs/a/config", "my local edit")
	w := NewWorkspace([]Package{ts("a")}, nil)
	var journal []string
	runner := &fake{journal: &journal}
	_, err := Run(context.Background(),
		Checkout{Workspace: w, TypeScriptRoots: []string{"pkgs"}, Cleaner: tree, Runner: runner}, nil, []string{"a"}, nil)
	if err == nil || !strings.Contains(err.Error(), "assume-unchanged") || !strings.Contains(err.Error(), "pkgs/a/config") {
		t.Errorf("not refused by name: %v", err)
	}
	if len(journal) != 0 {
		t.Errorf("ran anyway: %v", journal)
	}
	if got := read(t, tree.Root, "pkgs/a/config"); got != "my local edit" {
		t.Errorf("the edit was lost: %q", got)
	}
}

func TestSkipWorktreeFilesAreLeftAlone(t *testing.T) {
	tree, git := repository(t, map[string]string{
		"pkgs/a/local": "one", "pkgs/a/lock": "one", "pkgs/a/gone": "one", "pkgs/a/staged": "one",
	})
	ctx := context.Background()
	git("update-index", "--skip-worktree", "pkgs/a/local")
	write(t, tree.Root, "pkgs/a/local", "mine")
	if err := tree.Check(ctx, []string{"pkgs"}); err != nil {
		t.Fatalf("skip-worktree must be allowed: %v", err)
	}
	// Everything a BUILD might do to tracked files.
	write(t, tree.Root, "pkgs/a/lock", "rewritten")
	if err := os.Remove(filepath.Join(tree.Root, "pkgs", "a", "gone")); err != nil {
		t.Fatal(err)
	}
	write(t, tree.Root, "pkgs/a/staged", "staged")
	write(t, tree.Root, "pkgs/a/added", "added")
	git("add", "pkgs/a/staged", "pkgs/a/added")
	if err := tree.Clean(ctx, []string{"pkgs"}); err != nil {
		t.Fatal(err)
	}
	if got := read(t, tree.Root, "pkgs/a/local"); got != "mine" {
		t.Errorf("skip-worktree file overwritten: %q", got)
	}
	for _, name := range []string{"pkgs/a/lock", "pkgs/a/gone", "pkgs/a/staged"} {
		if got := read(t, tree.Root, name); got != "one" {
			t.Errorf("%s not restored: %q", name, got)
		}
	}
	if exists(tree.Root, "pkgs/a/added") {
		t.Error("a file a BUILD added to the index survived")
	}
}

func TestCleanNeverTakesTheWholeCheckout(t *testing.T) {
	tree, _ := repository(t, map[string]string{"a": "1"})
	write(t, tree.Root, "precious", "untracked")
	ctx := context.Background()
	for _, paths := range [][]string{nil, {"."}, {""}, {".."}, {"a/.."}, {tree.Root}} {
		if err := tree.Clean(ctx, paths); err == nil {
			t.Errorf("Clean(%q) was accepted", paths)
		}
		if err := tree.Check(ctx, paths); err == nil {
			t.Errorf("Check(%q) was accepted", paths)
		}
	}
	if !exists(tree.Root, "precious") {
		t.Error("an untracked file outside the paths was removed")
	}
}

func TestGitFailuresAreErrors(t *testing.T) {
	bare := GitTree{Root: t.TempDir()} // the zero Git runs nothing
	ctx := context.Background()
	paths := []string{"a"}
	if bare.Check(ctx, paths) == nil || bare.Clean(ctx, paths) == nil {
		t.Error("a git that cannot run must fail")
	}
	if _, err := bare.MergeBase(ctx, "HEAD"); err == nil {
		t.Error("MergeBase")
	}
	if _, err := bare.ReadAt(ctx, "HEAD", "a", 10); err == nil || errors.Is(err, fs.ErrNotExist) {
		t.Errorf("ReadAt must not call a failure absence: %v", err)
	}
}

func TestRevisionsAndReadAt(t *testing.T) {
	tree, git := repository(t, map[string]string{"d/f": "first"})
	ctx := context.Background()
	first, err := tree.Commit(ctx, "HEAD")
	if err != nil {
		t.Fatal(err)
	}
	write(t, tree.Root, "d/f", "second, and longer")
	git("commit", "-q", "-a", "-m", "two")
	if base, err := tree.MergeBase(ctx, first); err != nil || base != first {
		t.Errorf("merge base %q %v", base, err)
	}
	if data, err := tree.ReadAt(ctx, first, "d/f", 100); err != nil || string(data) != "first" {
		t.Errorf("%q %v", data, err)
	}
	if _, err := tree.ReadAt(ctx, first, "d/absent", 100); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("absent: %v", err)
	}
	if _, err := tree.ReadAt(ctx, "HEAD", "d/f", 3); err == nil {
		t.Error("too large was read")
	}
	if _, err := tree.ReadAt(ctx, "HEAD", "d", 100); err == nil {
		t.Error("a directory was read")
	}
	// No shared history: the base's own commit.
	git("checkout", "-q", "--orphan", "other")
	git("commit", "-q", "-m", "orphan")
	if base, err := tree.MergeBase(ctx, first); err != nil || base != first {
		t.Errorf("orphan merge base %q %v", base, err)
	}
}

type shellRunner map[string]discovery.Package

func (r shellRunner) Run(_ context.Context, name string) (bool, string) {
	result := executor.RunPackage(r[name])
	return result.Status == "built", result.Stderr
}

type noClean struct{}

func (noClean) Check(context.Context, []string) error { return nil }
func (noClean) Clean(context.Context, []string) error { return nil }

// The negative control. consumer-stale never builds lib; it only needs lib's
// output to be there. In a shared tree it passes, which is the bug. With the
// real cleaner it fails, and the consumer that builds lib itself still passes.
func TestOnlyACleanTreeCatchesAStaleConsumer(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("the fixture BUILD lines are POSIX sh; the Linux and macOS runs cover the cleaner")
	}
	const root = "code/packages/typescript"
	tree, _ := repository(t, map[string]string{
		".gitignore":                   "dist/\n",
		root + "/lib/src":              "s",
		root + "/consumer-good/BUILD":  "",
		root + "/consumer-stale/BUILD": "",
	})
	build := "mkdir -p dist && echo ok > dist/index.js"
	runner := shellRunner{}
	var nodes []Package
	for name, commands := range map[string][]string{
		"lib":            {build},
		"consumer-good":  {"cd ../lib && " + build, "test -f ../lib/dist/index.js"},
		"consumer-stale": {"test -f ../lib/dist/index.js"},
	} {
		dir := filepath.Join(tree.Root, filepath.FromSlash(root), name)
		runner[name] = discovery.Package{Name: name, Path: dir, BuildCommands: commands, Language: TypeScript}
		nodes = append(nodes, ts(name))
	}
	w := NewWorkspace(nodes, [][2]string{{"lib", "consumer-good"}, {"lib", "consumer-stale"}})
	names := []string{"lib", "consumer-good", "consumer-stale"}
	outcomes := func(cleaner Cleaner) []Outcome {
		results, err := Run(context.Background(),
			Checkout{Workspace: w, TypeScriptRoots: []string{root}, Cleaner: cleaner, Runner: runner}, nil, names, nil)
		if err != nil {
			t.Fatal(err)
		}
		var out []Outcome
		for _, r := range results {
			out = append(out, r.Outcome)
		}
		return out
	}

	shared := outcomes(noClean{})
	if shared[0] != Passed || shared[1] != Passed || shared[2] != Passed {
		t.Fatalf("without cleaning all must pass, or the control proves nothing: %v", shared)
	}
	clean := outcomes(tree)
	if clean[0] != Passed || clean[1] != Passed || clean[2] != NewFailure {
		t.Errorf("with cleaning only the stale consumer must fail: %v", clean)
	}
}
