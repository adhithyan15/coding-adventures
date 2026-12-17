package gitadapter_test

// # Ancestry the repository can rewrite
//
// The adapter asks for FROM...TO: the changes on TO since the merge base
// it shares with FROM. Two files in .git can rewrite the parents git sees
// while it looks for that merge base, without touching any commit:
//
//   - .git/info/grafts gives any commit new parents.
//   - .git/objects/info/commit-graph records each commit's parents, and git
//     believes it (without checking the file's checksum) for every commit
//     it reaches by walking, rather than reading the commit object.
//
// Either one can make a commit on the branch look like an ancestor of the
// base. The merge base then moves forward past it, and its changes drop out
// of the answer while git exits 0. Each test below shows that with the
// adapter's own command minus one setting (the negative control), then
// shows the adapter's answer is whole.
//
// The history in both tests:
//
//	R ── base ── X ── Y      (main)
//	      │
//	   (branch base)
//
// X adds x.txt and Y adds y.txt, so the honest answer for base...Y is both.

import (
	"context"
	"encoding/binary"
	"encoding/hex"
	"os"
	"path/filepath"
	"reflect"
	"testing"

	sc "github.com/adhithyan15/coding-adventures/code/packages/go/source-control"
	gitadapter "github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git"
)

// branchRepo builds the history above and returns the repository path, the
// base and head commit ids, and a git helper.
func branchRepo(t *testing.T, git string) (string, string, string, func(...string) string) {
	t.Helper()
	repo := filepath.Join(t.TempDir(), "repo")
	if err := os.MkdirAll(repo, 0o755); err != nil {
		t.Fatal(err)
	}
	env := []string{"GIT_CONFIG_NOSYSTEM=1", "GIT_CONFIG_GLOBAL=/dev/null", "LC_ALL=C", "PATH=" + os.Getenv("PATH")}
	g := func(args ...string) string {
		return run(t, repo, env, git, append([]string{"-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"}, args...)...)
	}
	g("init", "-q", "-b", "main")
	for _, name := range []string{"r", "a", "x", "y"} {
		writeFile(t, filepath.Join(repo, name+".txt"), name+"\n")
		g("add", "-A")
		g("commit", "-q", "-m", name)
	}
	return repo, g("rev-parse", "HEAD~2"), g("rev-parse", "HEAD"), g
}

// bothFiles is the honest answer for base...head.
var bothFiles = []sc.Change{{Path: "x.txt", Kind: sc.Added}, {Path: "y.txt", Kind: sc.Added}}

// withoutArgs returns c with one "-c setting" pair removed.
func withoutArgs(t *testing.T, c gitadapter.Command, setting string) gitadapter.Command {
	t.Helper()
	var args []string
	for i := 0; i < len(c.Args); i++ {
		if c.Args[i] == "-c" && i+1 < len(c.Args) && c.Args[i+1] == setting {
			i++
			continue
		}
		args = append(args, c.Args[i])
	}
	if len(args) != len(c.Args)-2 {
		t.Fatalf("-c %s is not in the adapter's command", setting)
	}
	c.Args = args
	return c
}

// onlyY checks that a negative control was fooled: git answered, with
// success, only Y's change.
func onlyY(t *testing.T, label string, cmd gitadapter.Command) {
	t.Helper()
	res, err := (execRunner{}).Run(context.Background(), cmd)
	if err != nil || res.ExitCode != 0 {
		t.Fatalf("%s: negative control failed to run (%v, exit %d)", label, err, res.ExitCode)
	}
	if string(res.Stdout) != "A\x00y.txt\x00" {
		t.Fatalf("%s: negative control was not fooled, so this test proves nothing: %q", label, res.Stdout)
	}
}

func TestRealGitGraftsCannotHideACommit(t *testing.T) {
	git := gitOrSkip(t)
	repo, base, head, g := branchRepo(t, git)
	// base's new parent is X, so X looks like a common ancestor.
	writeFile(t, filepath.Join(repo, ".git", "info", "grafts"), base+" "+g("rev-parse", "HEAD~1")+"\n")
	adapter := gitadapter.Git{Program: git, RepoRoot: repo, Runner: execRunner{}, Limits: sc.DefaultLimits()}
	cmd, err := adapter.Command(q(t, base, head))
	if err != nil {
		t.Fatal(err)
	}
	onlyY(t, "without GIT_GRAFT_FILE", withoutEnv(cmd, "GIT_GRAFT_FILE"))
	set, err := adapter.Changes(context.Background(), q(t, base, head))
	if err != nil || !reflect.DeepEqual(set.Changes(), bothFiles) {
		t.Fatalf("changes = %v, %v; want x.txt and y.txt", set.Changes(), err)
	}
}

func TestRealGitCommitGraphCannotHideACommit(t *testing.T) {
	git := gitOrSkip(t)
	repo, base, head, g := branchRepo(t, git)
	r, x := g("rev-parse", "HEAD~3"), g("rev-parse", "HEAD~1")
	g("commit-graph", "write", "--reachable")
	// The two endpoints are read from their objects, so the forgery is on
	// commits git reaches by walking: R (base's parent) now has X as its
	// parent, and X has none. Walking from base reaches X; walking from Y
	// no longer reaches base. X becomes the merge base.
	forgeGraphParent(t, repo, r, x)
	forgeGraphParent(t, repo, x, "")
	adapter := gitadapter.Git{Program: git, RepoRoot: repo, Runner: execRunner{}, Limits: sc.DefaultLimits()}
	cmd, err := adapter.Command(q(t, base, head))
	if err != nil {
		t.Fatal(err)
	}
	onlyY(t, "without core.commitGraph=false", withoutArgs(t, cmd, "core.commitGraph=false"))
	set, err := adapter.Changes(context.Background(), q(t, base, head))
	if err != nil || !reflect.DeepEqual(set.Changes(), bothFiles) {
		t.Fatalf("changes = %v, %v; want x.txt and y.txt", set.Changes(), err)
	}
}

// forgeGraphParent rewrites, in .git/objects/info/commit-graph, the first
// parent recorded for commit to parent ("" for none). The file is a header,
// a table of chunks, and the chunks: OIDL lists the commit ids in order,
// and CDAT holds one 36-byte record per commit (root tree, first parent,
// second parent, generation and date). A parent is stored as its position
// in OIDL; 0x70000000 means none. Git does not check the file's trailing
// checksum when it loads it, so nothing else needs to change.
func forgeGraphParent(t *testing.T, repo, commit, parent string) {
	t.Helper()
	path := filepath.Join(repo, ".git", "objects", "info", "commit-graph")
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	chunks := map[string]int{}
	count := int(data[6])
	for k := 0; k <= count; k++ {
		entry := data[8+12*k : 20+12*k]
		chunks[string(entry[:4])] = int(binary.BigEndian.Uint64(entry[4:]))
	}
	oidl, cdat := chunks["OIDL"], chunks["CDAT"]
	if oidl == 0 || cdat == 0 {
		t.Fatal("the commit-graph has no OIDL or CDAT chunk")
	}
	position := func(id string) uint32 {
		raw, err := hex.DecodeString(id)
		if err != nil || len(raw) != 20 {
			t.Fatalf("%q is not a SHA-1 commit id", id)
		}
		for i := 0; oidl+20*i < cdat; i++ {
			if string(data[oidl+20*i:oidl+20*i+20]) == string(raw) {
				return uint32(i)
			}
		}
		t.Fatalf("commit %s is not in the commit-graph", id)
		return 0
	}
	value := uint32(0x70000000)
	if parent != "" {
		value = position(parent)
	}
	record := cdat + 36*int(position(commit))
	binary.BigEndian.PutUint32(data[record+20:record+24], value)
	// Git writes the file read-only; only root could write over it as is.
	if err := os.Chmod(path, 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, data, 0o644); err != nil {
		t.Fatal(err)
	}
}

// TestRealGitShallowRepositoryIsRefused covers the one ancestry file no
// setting switches off: .git/shallow, which makes every commit it lists
// parentless. The history needs a merge for the cut to matter:
//
//	R ── B ── S ─┐      B is FROM; S is an empty commit on top of it
//	 └── F ──────┴─ T   F adds g; T merges F and S and sets f back to 1
//
// The honest answer for B...T is f modified and g added. Listing S in
// .git/shallow cuts S from B, so the merge base falls back to R, where f
// was already 1, and f drops out while git exits 0. The adapter must
// refuse; so must it for an honest shallow clone.
func TestRealGitShallowRepositoryIsRefused(t *testing.T) {
	git := gitOrSkip(t)
	repo := filepath.Join(t.TempDir(), "repo")
	if err := os.MkdirAll(repo, 0o755); err != nil {
		t.Fatal(err)
	}
	env := []string{"GIT_CONFIG_NOSYSTEM=1", "GIT_CONFIG_GLOBAL=/dev/null", "LC_ALL=C", "PATH=" + os.Getenv("PATH")}
	g := func(args ...string) string {
		return run(t, repo, env, git, append([]string{"-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"}, args...)...)
	}
	commit := func(msg string) string {
		g("add", "-A")
		g("commit", "-q", "--allow-empty", "-m", msg)
		return g("rev-parse", "HEAD")
	}
	g("init", "-q", "-b", "main")
	writeFile(t, filepath.Join(repo, "f"), "1\n")
	r := commit("R")
	writeFile(t, filepath.Join(repo, "f"), "2\n")
	b := commit("B")
	s := commit("S")
	g("checkout", "-q", "-b", "side", r)
	writeFile(t, filepath.Join(repo, "g"), "g\n")
	commit("F")
	g("checkout", "-q", "main")
	g("merge", "-q", "--no-ff", "--no-commit", "side")
	writeFile(t, filepath.Join(repo, "f"), "1\n")
	head := commit("T")

	adapter := gitadapter.Git{Program: git, RepoRoot: repo, Runner: execRunner{}, Limits: sc.DefaultLimits()}
	honest := []sc.Change{{Path: "f", Kind: sc.Modified}, {Path: "g", Kind: sc.Added}}
	set, err := adapter.Changes(context.Background(), q(t, b, head))
	if err != nil || !reflect.DeepEqual(set.Changes(), honest) {
		t.Fatalf("full repository: %v, %v", set.Changes(), err)
	}

	writeFile(t, filepath.Join(repo, ".git", "shallow"), s+"\n")
	diff, err := adapter.Command(q(t, b, head))
	if err != nil {
		t.Fatal(err)
	}
	res, err := (execRunner{}).Run(context.Background(), diff)
	if err != nil || res.ExitCode != 0 || string(res.Stdout) != "A\x00g\x00" {
		t.Fatalf("negative control was not fooled, so this test proves nothing: %q, %v", res.Stdout, err)
	}
	if _, err := adapter.Changes(context.Background(), q(t, b, head)); problem(err) != gitadapter.ProblemShallowRepository {
		t.Fatalf("a forged shallow file was not refused: %v", err)
	}

	// An honest shallow clone, as a CI checkout with a fetch depth makes.
	clone := filepath.Join(t.TempDir(), "clone")
	run(t, repo, env, git, "clone", "-q", "--depth", "1", "file://"+repo, clone)
	adapter.RepoRoot = clone
	if _, err := adapter.Changes(context.Background(), q(t, "HEAD", "HEAD")); problem(err) != gitadapter.ProblemShallowRepository {
		t.Fatalf("a shallow clone was not refused: %v", err)
	}
}
