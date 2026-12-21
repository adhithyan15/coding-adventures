package gitadapter_test

// # Revisions that share no history
//
// The port asks for the changes on To since the point it shares with From
// (KILN19 §3). Two revisions with no common ancestor share no point, git
// refuses FROM...TO, and the adapter then compares To with From directly,
// as the port does for a store without ancestry. These tests pin three
// things:
//
//  1. the exact commands of the two extra steps, hardened exactly like the
//     diff;
//  2. that only git's exact "no merge base" answer leads to the direct
//     comparison; every other answer keeps the original failure, so the port
//     still falls back to "everything changed";
//  3. on a real repository, that an orphan base is answered (the negative
//     control: git's own FROM...TO fails there) and that an unknown base is
//     still refused.

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"testing"

	sc "github.com/adhithyan15/coding-adventures/code/packages/go/source-control"
	gitadapter "github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git"
	"github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git/gittest"
)

func TestUnrelatedHistoriesRunTheDirectDiff(t *testing.T) {
	r := &gittest.Runner{
		ExitCode:            128,
		SharedPointExitCode: gittest.NoSharedPoint,
		Direct:              []byte("A\x00new\x00D\x00old\x00"),
	}
	g := adapter(r)
	set, err := g.Changes(context.Background(), q(t, "origin/main", "HEAD"))
	if err != nil {
		t.Fatal(err)
	}
	want := []sc.Change{{Path: "new", Kind: sc.Added}, {Path: "old", Kind: sc.Deleted}}
	if !reflect.DeepEqual(set.Changes(), want) {
		t.Fatalf("changes = %v", set.Changes())
	}
	cmds := r.Commands()
	if len(cmds) != 4 {
		t.Fatalf("commands = %d, want shallow check, diff, shared-point check, direct diff", len(cmds))
	}
	steps := []gitadapter.Step{gitadapter.StepShallowCheck, gitadapter.StepDiff, gitadapter.StepSharedPoint, gitadapter.StepDirectDiff}
	for i, c := range cmds {
		if c.Step != steps[i] {
			t.Errorf("command %d is step %d, want %d", i, c.Step, steps[i])
		}
		if !reflect.DeepEqual(c.Env, cmds[0].Env) || c.Program != cmds[0].Program || c.Dir != cmds[0].Dir {
			t.Errorf("command %d runs differently from the shallow check", i)
		}
	}
	global := []string{
		"--no-pager", "-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null",
		"-c", "core.commitGraph=false", "-c", "advice.graftFileDeprecated=false",
	}
	probe := append(append([]string(nil), global...), "merge-base", "--end-of-options", "origin/main", "HEAD")
	if !reflect.DeepEqual(cmds[2].Args, probe) || cmds[2].MaxStdoutBytes != 66 {
		t.Errorf("shared-point check = %q (room %d)", cmds[2].Args, cmds[2].MaxStdoutBytes)
	}
	// The direct diff is the diff with the range split in two: nothing
	// else may differ, so it is exactly as hardened.
	var wantDirect []string
	for _, arg := range cmds[1].Args {
		if arg == "origin/main...HEAD" {
			wantDirect = append(wantDirect, "origin/main", "HEAD")
			continue
		}
		wantDirect = append(wantDirect, arg)
	}
	if !reflect.DeepEqual(cmds[3].Args, wantDirect) || len(wantDirect) != len(cmds[1].Args)+1 {
		t.Errorf("direct diff =\n%q\nwant\n%q", cmds[3].Args, wantDirect)
	}
	if cmds[3].MaxStdoutBytes != cmds[1].MaxStdoutBytes {
		t.Errorf("direct diff room %d, diff room %d", cmds[3].MaxStdoutBytes, cmds[1].MaxStdoutBytes)
	}
	// The exported builders give the same commands Changes ran.
	if c, err := g.SharedPointCheck(q(t, "origin/main", "HEAD")); err != nil || !reflect.DeepEqual(c, cmds[2]) {
		t.Errorf("SharedPointCheck = %+v, %v", c, err)
	}
	if c, err := g.DirectCommand(q(t, "origin/main", "HEAD")); err != nil || !reflect.DeepEqual(c, cmds[3]) {
		t.Errorf("DirectCommand = %+v, %v", c, err)
	}
}

// TestOnlyNoMergeBaseLeadsToTheDirectDiff: every answer but git's exact
// "no merge base" keeps the diff's own failure, and the direct diff never
// runs.
func TestOnlyNoMergeBaseLeadsToTheDirectDiff(t *testing.T) {
	boom := errors.New("exec failed")
	cases := []struct {
		name   string
		runner *gittest.Runner
	}{
		{"a shared point exists", &gittest.Runner{}},
		{"git cannot tell (unknown revision)", &gittest.Runner{SharedPointExitCode: 128}},
		{"exit 1 with output", &gittest.Runner{SharedPoint: []byte("x\n"), SharedPointExitCode: gittest.NoSharedPoint}},
		{"answer fills the room", &gittest.Runner{SharedPoint: make([]byte, 66), SharedPointExitCode: gittest.NoSharedPoint, IgnoreLimit: true}},
		{"answer over the limit", &gittest.Runner{SharedPoint: make([]byte, 67), SharedPointExitCode: gittest.NoSharedPoint}},
		{"other exit status", &gittest.Runner{SharedPointExitCode: 2}},
	}
	for _, c := range cases {
		c.runner.ExitCode = 128
		c.runner.Direct = []byte("M\x00wrong\x00")
		_, err := adapter(c.runner).Changes(context.Background(), q(t, "a", "b"))
		var e *gitadapter.Error
		if !errors.As(err, &e) || e.Problem != gitadapter.ProblemNonZeroExit || e.Index != 128 {
			t.Errorf("%s: %v, want the diff's own failure (exit 128)", c.name, err)
		}
		for _, cmd := range c.runner.Commands() {
			if cmd.Step == gitadapter.StepDirectDiff {
				t.Errorf("%s: the direct diff ran", c.name)
			}
		}
	}

	// A diff that succeeds never asks about a shared point.
	ok := &gittest.Runner{Stdout: []byte("M\x00a\x00")}
	if _, err := adapter(ok).Changes(context.Background(), q(t, "a", "b")); err != nil || len(ok.Commands()) != 2 {
		t.Errorf("a successful diff ran %d commands: %v", len(ok.Commands()), err)
	}
	// Nor does a diff that fails for any reason but a non-zero exit.
	runFailed := &gittest.Runner{Err: boom}
	if _, err := adapter(runFailed).Changes(context.Background(), q(t, "a", "b")); !errors.Is(err, boom) || len(runFailed.Commands()) != 1 {
		t.Errorf("a run failure: %v after %d commands", err, len(runFailed.Commands()))
	}
	tooLarge := &gittest.Runner{Stdout: []byte("M\x00abcdef\x00"), IgnoreLimit: true}
	g := adapter(tooLarge)
	g.Limits.MaxInput = 4
	if _, err := g.Changes(context.Background(), q(t, "a", "b")); problem(err) != gitadapter.ProblemOutputTooLarge || len(tooLarge.Commands()) != 2 {
		t.Errorf("an oversized diff: %v after %d commands", err, len(tooLarge.Commands()))
	}
	// The direct diff's own failures and refusals stand.
	failing := &gittest.Runner{ExitCode: 128, SharedPointExitCode: gittest.NoSharedPoint, DirectExitCode: 129}
	var e *gitadapter.Error
	if _, err := adapter(failing).Changes(context.Background(), q(t, "a", "b")); !errors.As(err, &e) || e.Index != 129 {
		t.Errorf("a failing direct diff: %v", err)
	}
	refused := &gittest.Runner{ExitCode: 128, SharedPointExitCode: gittest.NoSharedPoint, Direct: []byte("U\x00a\x00")}
	if _, err := adapter(refused).Changes(context.Background(), q(t, "a", "b")); problem(err) != gitadapter.ProblemUnsupportedStatus {
		t.Errorf("an unmerged path in the direct diff: %v", err)
	}
	// Through the port, an unrelated history is a precise answer.
	unrelated := &gittest.Runner{ExitCode: 128, SharedPointExitCode: gittest.NoSharedPoint, Direct: []byte("M\x00a\x00")}
	set, outcome := sc.ChangesOrEverything(context.Background(), adapter(unrelated), q(t, "a", "b"), sc.DefaultLimits(), nil)
	if outcome != sc.Answered || set.IsEverything() || set.Len() != 1 {
		t.Errorf("through the port: %v %v", outcome, set.Paths())
	}
}

func TestSharedPointCheckRefusals(t *testing.T) {
	if _, err := (gitadapter.Git{}).SharedPointCheck(q(t, "a", "b")); problem(err) != gitadapter.ProblemInvalidConfig {
		t.Errorf("no runner: %v", err)
	}
	g := adapter(&gittest.Runner{})
	if _, err := g.SharedPointCheck(sc.Query{}); problem(err) != gitadapter.ProblemIncompleteQuery {
		t.Errorf("incomplete: %v", err)
	}
	if _, err := g.DirectCommand(q(t, "-x", "b")); problem(err) != gitadapter.ProblemInvalidRevision {
		t.Errorf("option-like revision: %v", err)
	}
	if _, err := g.SharedPointCheck(q(t, "a..b", "c")); problem(err) != gitadapter.ProblemInvalidRevision {
		t.Errorf("range smuggled: %v", err)
	}
}

// TestRealGitUnrelatedHistory: an orphan base shares nothing with HEAD.
// The negative control shows git's own FROM...TO refusing; the adapter then
// answers with the direct comparison, through the same hardened options.
// An unknown base still fails: the merge-base check exits 128, not 1.
func TestRealGitUnrelatedHistory(t *testing.T) {
	git := gitOrSkip(t)
	repo, _, head, g := newRepo(t, git)
	orphan := g("commit-tree", "-m", "orphan", g("rev-parse", "HEAD~1^{tree}"))

	a := gitadapter.Git{Program: git, RepoRoot: repo, Runner: execRunner{}, Limits: sc.DefaultLimits()}
	diff, err := a.Command(q(t, orphan, head))
	if err != nil {
		t.Fatal(err)
	}
	if res, err := (execRunner{}).Run(context.Background(), diff); err != nil || res.ExitCode == 0 {
		t.Fatalf("negative control: git answered FROM...TO for unrelated histories: %q, %v", res.Stdout, err)
	}
	set, err := a.Changes(context.Background(), q(t, orphan, head))
	if err != nil || !reflect.DeepEqual(set.Changes(), []sc.Change{{Path: "d/f", Kind: sc.Modified}}) {
		t.Fatalf("unrelated history: %v, %v", set.Changes(), err)
	}
	var e *gitadapter.Error
	if _, err := a.Changes(context.Background(), q(t, "no-such-ref", head)); !errors.As(err, &e) || e.Problem != gitadapter.ProblemNonZeroExit {
		t.Fatalf("unknown base: %v", err)
	}
	// A shallow repository is refused before git is asked about a merge
	// base, even when the histories are unrelated.
	writeFile(t, filepath.Join(repo, ".git", "shallow"), head+"\n")
	defer os.Remove(filepath.Join(repo, ".git", "shallow"))
	if _, err := a.Changes(context.Background(), q(t, orphan, head)); problem(err) != gitadapter.ProblemShallowRepository {
		t.Fatalf("shallow and unrelated: %v", err)
	}
}
