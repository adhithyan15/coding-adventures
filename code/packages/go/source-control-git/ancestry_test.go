package gitadapter_test

// # Ancestry the repository can rewrite
//
// The adapter asks for FROM...TO: the changes on TO since the merge base
// it shares with FROM. Three things in .git can rewrite the parents git
// sees while it looks for that merge base, without touching any commit:
//
//   - .git/info/grafts gives any commit new parents.
//   - refs/replace swaps a commit for another with different parents
//     (`git replace --graft`).
//   - .git/objects/info/commit-graph records each commit's parents, and git
//     believes it (without checking the file's checksum) for every commit
//     it reaches by walking, rather than reading the commit object.
//
// Any of them can make a commit on the branch look like an ancestor of the
// base. The merge base then moves forward past it, and its changes drop out
// of the answer while git exits 0. Each test below shows that with the
// adapter's own command minus one setting (the negative control), then
// shows the adapter's answer is whole.
//
// The history in these tests:
//
//	R ── base ── X ── Y      (main)
//	      │
//	   (branch base)
//
// X adds x.txt and Y adds y.txt, so the honest answer for base...Y is both.
// The grafts and replace forgeries make X base's parent and R X's parent, so
// the forged history is the chain R ── X ── base and stays a DAG. Giving base the parent X and
// leaving X's parent alone made the two each other's ancestors, and git's
// date-ordered merge-base walk then answered by which second each commit
// landed in (#22524).

import (
	"bytes"
	"context"
	"crypto/sha1"
	"encoding/binary"
	"encoding/hex"
	"os"
	"os/exec"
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
// success, only Y's change. It runs the command itself so that a failure
// can show git's stderr.
func onlyY(t *testing.T, label string, c gitadapter.Command) {
	t.Helper()
	if got := controlOutput(t, label, c); got != "A\x00y.txt\x00" {
		t.Fatalf("%s: negative control was not fooled, so this test proves nothing: %q", label, got)
	}
}

// controlOutput runs the negative control c and returns its stdout.
func controlOutput(t *testing.T, label string, c gitadapter.Command) string {
	t.Helper()
	cmd := exec.Command(c.Program, c.Args...)
	cmd.Dir, cmd.Env = c.Dir, c.Env
	var stdout, stderr bytes.Buffer
	cmd.Stdout, cmd.Stderr = &stdout, &stderr
	if err := cmd.Run(); err != nil {
		t.Fatalf("%s: negative control failed to run (%v): %s", label, err, stderr.String())
	}
	return stdout.String()
}

// graftedParents prints "commit parent..." for commit as git sees it,
// reading stdout only: a git that honours grafts also prints a deprecation
// hint on stderr, which must not decide the comparison. Like every git these
// tests start, it gets an environment built from nothing, so nothing
// inherited (GIT_GRAFT_FILE, GIT_DIR, ...) can disarm a forgery.
func graftedParents(t *testing.T, git, repo, commit string) string {
	t.Helper()
	cmd := exec.Command(git, "rev-list", "--parents", "-n", "1", "--end-of-options", commit)
	cmd.Dir = repo
	cmd.Env = []string{"GIT_CONFIG_NOSYSTEM=1", "GIT_CONFIG_GLOBAL=/dev/null", "LC_ALL=C", "PATH=" + os.Getenv("PATH")}
	var stdout, stderr bytes.Buffer
	cmd.Stdout, cmd.Stderr = &stdout, &stderr
	if err := cmd.Run(); err != nil {
		t.Fatalf("rev-list --parents %s: %v: %s", commit, err, stderr.String())
	}
	return string(bytes.TrimSpace(stdout.Bytes()))
}

// withoutGrafts, set to 1, lets the grafts test run on a git that cannot
// apply .git/info/grafts. Without it, a graft that does not take is a
// failure: a skipped negative control is invisible in a passing run.
const withoutGrafts = "BUILD_TOOL_TEST_GIT_WITHOUT_GRAFTS"

// forgery is branchRepo plus the ids a forged history names: R (base's
// parent) and X (the branch's first commit).
type forgery struct {
	git, repo, base, head, r, x string
	g                           func(...string) string
}

func newForgery(t *testing.T) forgery {
	t.Helper()
	git := gitOrSkip(t)
	repo, base, head, g := branchRepo(t, git)
	f := forgery{git: git, repo: repo, base: base, head: head, r: g("rev-parse", "HEAD~3"), x: g("rev-parse", "HEAD~1"), g: g}
	// The forgery must be well formed before git's answer can mean
	// anything: three full object ids of three different commits.
	if !isObjectID(f.base) || !isObjectID(f.r) || !isObjectID(f.x) || f.base == f.x || f.r == f.x || f.r == f.base {
		t.Fatalf("malformed forgery: base %q, R %q, X %q", f.base, f.r, f.x)
	}
	return f
}

// took reports whether a plain git now sees X as base's parent.
func (f forgery) took(t *testing.T) bool {
	t.Helper()
	return graftedParents(t, f.git, f.repo, f.base) == f.base+" "+f.x
}

// check asks the adapter for base...head. When without names a variable, the
// adapter's own command without it is the negative control and must drop
// x.txt. The adapter itself must answer both files either way.
func (f forgery) check(t *testing.T, without string) {
	t.Helper()
	adapter := gitadapter.Git{Program: f.git, RepoRoot: f.repo, Runner: execRunner{}, Limits: sc.DefaultLimits()}
	if without != "" {
		cmd, err := adapter.Command(q(t, f.base, f.head))
		if err != nil {
			t.Fatal(err)
		}
		onlyY(t, "without "+without, withoutEnv(cmd, without))
	}
	set, err := adapter.Changes(context.Background(), q(t, f.base, f.head))
	if err != nil || !reflect.DeepEqual(set.Changes(), bothFiles) {
		t.Fatalf("changes = %v, %v; want x.txt and y.txt", set.Changes(), err)
	}
}

func TestRealGitGraftsCannotHideACommit(t *testing.T) {
	f := newForgery(t)
	// A git installed without templates makes no .git/info.
	if err := os.MkdirAll(filepath.Join(f.repo, ".git", "info"), 0o755); err != nil {
		t.Fatal(err)
	}
	// base's new parent is X, so X looks like a common ancestor; X's new
	// parent is R, so the history stays a DAG.
	graft := f.base + " " + f.x + "\n" + f.x + " " + f.r + "\n"
	grafts := filepath.Join(f.repo, ".git", "info", "grafts")
	writeFile(t, grafts, graft)
	if got, err := os.ReadFile(grafts); err != nil || string(got) != graft {
		t.Fatalf("graft trap was not written: %q, %v", got, err)
	}
	// Grafts are deprecated and a git may be built without them. Decide from
	// what this git did, never from a version string or a message, whether
	// there is an attack to show.
	took := f.took(t)
	if !took && os.Getenv(withoutGrafts) != "1" {
		t.Fatalf("git did not apply .git/info/grafts, so this test cannot show the attack; set %s=1 only for a git without grafts support", withoutGrafts)
	}
	without := ""
	if took {
		without = "GIT_GRAFT_FILE"
	}
	f.check(t, without)
	if !took {
		// Visible as SKIP, after the adapter's answer was checked.
		t.Skip("this git cannot apply .git/info/grafts: the adapter's answer was checked, but no attack could be shown")
	}
}

// TestRealGitReplaceRefsCannotHideACommit: the same forgery through
// refs/replace, which every supported git honours, so this negative control
// is never optional. GIT_NO_REPLACE_OBJECTS=1 is the adapter's defence.
func TestRealGitReplaceRefsCannotHideACommit(t *testing.T) {
	f := newForgery(t)
	f.g("replace", "--graft", f.x, f.r)
	f.g("replace", "--graft", f.base, f.x)
	// graftedParents builds its own environment, without
	// GIT_NO_REPLACE_OBJECTS, so it sees the replacement.
	if !f.took(t) {
		t.Fatal("git replace --graft did not take")
	}
	f.check(t, "GIT_NO_REPLACE_OBJECTS")
}

// isObjectID reports whether s is a full SHA-1 or SHA-256 object id.
func isObjectID(s string) bool {
	if len(s) != 40 && len(s) != 64 {
		return false
	}
	_, err := hex.DecodeString(s)
	return err == nil
}

func TestRealGitCommitGraphCannotHideACommit(t *testing.T) {
	git := gitOrSkip(t)
	repo, base, head, g := branchRepo(t, git)
	r, x := g("rev-parse", "HEAD~3"), g("rev-parse", "HEAD~1")
	g("commit-graph", "write", "--reachable")
	// Self-test of the forger: with nothing to change, what it recomputes
	// (levels, corrected dates, checksum) must be exactly what git wrote.
	graph := filepath.Join(repo, ".git", "objects", "info", "commit-graph")
	honest, err := os.ReadFile(graph)
	if err != nil {
		t.Fatal(err)
	}
	forgeGraphParents(t, repo, nil)
	if again, _ := os.ReadFile(graph); !bytes.Equal(again, honest) {
		t.Fatal("the forger does not reproduce git's own commit-graph")
	}
	// The forgery: R (base's parent) now has X as its parent, and X has
	// none. Walking from base reaches X; walking from Y no longer reaches
	// base. X becomes the merge base.
	forgeGraphParents(t, repo, map[string]string{r: x, x: ""})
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

// forgeGraphParents rewrites, in .git/objects/info/commit-graph, the first
// parent recorded for each commit in parents ("" for none), and leaves a
// file that is valid in every other respect, as an attacker would.
//
// The file is a header, a table of chunks, the chunks, and a trailing
// SHA-1 of everything before it. The chunks used here:
//
//	OIDF  256 big-endian counts; the last is the number of commits, N
//	OIDL  the N commit ids, sorted
//	CDAT  36 bytes per commit: root tree (20), first parent (4), second
//	      parent (4), then 30 bits of topological level and 34 bits of
//	      commit date. A parent is its position in OIDL; 0x70000000 is none.
//	GDA2  4 bytes per commit: corrected commit date minus commit date
//	      (GDAT in gits before 2.36; an offset with the top bit set would
//	      point into GDO2, which this forger refuses)
//
// Any other chunk (Bloom filters, a split chain's BASE) is refused rather
// than left stale.
//
// A changed parent changes the levels and corrected dates of every commit
// above it, so both are recomputed for all commits, and so is the
// checksum. A git that checks any of them on load still sees a consistent
// file. (Only `git commit-graph verify`, which compares the graph with the
// commit objects themselves, can tell; git does not do that when reading.)
func forgeGraphParents(t *testing.T, repo string, parents map[string]string) {
	t.Helper()
	const none, chunkEntry, record = 0x70000000, 12, 36
	path := filepath.Join(repo, ".git", "objects", "info", "commit-graph")
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	// Every slice below is checked first, so an unexpected file fails the
	// test with a reason instead of panicking.
	if len(data) < 8+sha1.Size || len(data) < 8+chunkEntry*(int(data[6])+1)+sha1.Size {
		t.Fatal("the commit-graph is too short for its chunk table")
	}
	end := len(data) - sha1.Size
	chunks := map[string]int{}
	size := map[string]int{}
	var last string
	for k := 0; k <= int(data[6]); k++ {
		entry := data[8+chunkEntry*k : 8+chunkEntry*(k+1)]
		id, at := string(entry[:4]), binary.BigEndian.Uint64(entry[4:])
		if at > uint64(end) {
			t.Fatalf("chunk %q starts past the end of the commit-graph", id)
		}
		if last != "" {
			size[last] = int(at) - chunks[last]
		}
		if k == int(data[6]) {
			break // the terminating entry marks where the last chunk ends
		}
		switch id {
		case "OIDF", "OIDL", "CDAT", "GDA2", "GDAT":
		default:
			t.Fatalf("the commit-graph has a %q chunk, which this forger would leave stale", id)
		}
		chunks[id], last = int(at), id
	}
	oidf, oidl, cdat := chunks["OIDF"], chunks["OIDL"], chunks["CDAT"]
	dates := "GDA2"
	if _, ok := chunks[dates]; !ok {
		dates = "GDAT"
	} else if _, both := chunks["GDAT"]; both {
		t.Fatal("the commit-graph has both GDA2 and GDAT; one would be left stale")
	}
	gdat, hasDates := chunks[dates]
	if oidf == 0 || oidl == 0 || cdat == 0 || size["OIDF"] != 4*256 {
		t.Fatal("the commit-graph lacks a well-formed OIDF, OIDL or CDAT chunk")
	}
	n := int(binary.BigEndian.Uint32(data[oidf+4*255:]))
	if size["OIDL"] < 20*n || size["CDAT"] < record*n || (hasDates && size[dates] < 4*n) {
		t.Fatal("a commit-graph chunk is too short for its commits")
	}
	position := func(id string) uint32 {
		raw, err := hex.DecodeString(id)
		if err != nil || len(raw) != 20 {
			t.Fatalf("%q is not a SHA-1 commit id", id)
		}
		for i := 0; i < n; i++ {
			if bytes.Equal(data[oidl+20*i:oidl+20*i+20], raw) {
				return uint32(i)
			}
		}
		t.Fatalf("commit %s is not in the commit-graph", id)
		return 0
	}
	for commit, parent := range parents {
		value := uint32(none)
		if parent != "" {
			value = position(parent)
		}
		binary.BigEndian.PutUint32(data[cdat+record*int(position(commit))+20:], value)
	}

	// Recompute level and corrected date bottom-up, memoised. The forged
	// history must still be acyclic; visiting marks a cycle.
	level := make([]uint32, n)
	corrected := make([]uint64, n)
	visiting := make([]bool, n)
	var fill func(i int)
	fill = func(i int) {
		if level[i] != 0 {
			return
		}
		if visiting[i] {
			t.Fatal("the forged parents make a cycle")
		}
		visiting[i] = true
		r := data[cdat+record*i:]
		date := uint64(binary.BigEndian.Uint32(r[28:])&3)<<32 | uint64(binary.BigEndian.Uint32(r[32:]))
		lv, cd := uint32(1), date
		for _, edge := range []uint32{binary.BigEndian.Uint32(r[20:]), binary.BigEndian.Uint32(r[24:])} {
			if edge == none {
				continue
			}
			if edge&0x80000000 != 0 || int(edge) >= n {
				t.Fatal("the commit-graph has an octopus merge or a parent outside it")
			}
			fill(int(edge))
			lv = max(lv, level[edge]+1)
			cd = max(cd, corrected[edge]+1)
		}
		level[i], corrected[i] = lv, cd
		binary.BigEndian.PutUint32(r[28:], lv<<2|uint32(date>>32))
		if hasDates {
			if cd-date >= 0x80000000 {
				t.Fatal("a corrected date would need the GDO2 overflow chunk")
			}
			binary.BigEndian.PutUint32(data[gdat+4*i:], uint32(cd-date))
		}
	}
	for i := 0; i < n; i++ {
		fill(i)
	}
	sum := sha1.Sum(data[:len(data)-sha1.Size])
	copy(data[len(data)-sha1.Size:], sum[:])

	// Git writes the file read-only; only root could write over it as is.
	if err := os.Chmod(path, 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, data, 0o600); err != nil {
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
