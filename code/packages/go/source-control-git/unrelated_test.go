package gitadapter_test

// # Revisions that share no history
//
// The port asks for the changes on To since the point it shares with From
// (KILN19 §3). Two revisions with no common ancestor share no point, git
// refuses FROM...TO, and the adapter then compares To with From directly,
// as the port does for a store without ancestry. These tests pin four
// things:
//
//  1. the exact commands of the three extra steps, hardened exactly like
//     the diff;
//  2. that only git's exact, quiet "no merge base" answer, followed by a
//     clean walk of both histories, leads to the direct comparison; every
//     other answer keeps the original failure, so the port still falls back
//     to "everything changed";
//  3. on a real repository, that an orphan base is answered (the negative
//     control: git's own FROM...TO fails there) and that an unknown base is
//     still refused;
//  4. on a real repository with a commit that cannot be read, where git
//     before 2.45 says "no merge base", that the adapter still refuses.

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
	if len(cmds) != 5 {
		t.Fatalf("commands = %d, want shallow check, diff, shared-point check, history check, direct diff", len(cmds))
	}
	steps := []gitadapter.Step{
		gitadapter.StepShallowCheck, gitadapter.StepDiff, gitadapter.StepSharedPoint,
		gitadapter.StepReadableHistory, gitadapter.StepDirectDiff,
	}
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
	walk := append(append([]string(nil), global...), "rev-list", "--count", "--end-of-options", "origin/main", "HEAD", "--")
	if !reflect.DeepEqual(cmds[3].Args, walk) || cmds[3].MaxStdoutBytes != 21 {
		t.Errorf("history check = %q (room %d)", cmds[3].Args, cmds[3].MaxStdoutBytes)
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
	if !reflect.DeepEqual(cmds[4].Args, wantDirect) || len(wantDirect) != len(cmds[1].Args)+1 {
		t.Errorf("direct diff =\n%q\nwant\n%q", cmds[4].Args, wantDirect)
	}
	if cmds[4].MaxStdoutBytes != cmds[1].MaxStdoutBytes {
		t.Errorf("direct diff room %d, diff room %d", cmds[4].MaxStdoutBytes, cmds[1].MaxStdoutBytes)
	}
	// The exported builders give the same commands Changes ran.
	if c, err := g.SharedPointCheck(q(t, "origin/main", "HEAD")); err != nil || !reflect.DeepEqual(c, cmds[2]) {
		t.Errorf("SharedPointCheck = %+v, %v", c, err)
	}
	if c, err := g.HistoryCheck(q(t, "origin/main", "HEAD")); err != nil || !reflect.DeepEqual(c, cmds[3]) {
		t.Errorf("HistoryCheck = %+v, %v", c, err)
	}
	if c, err := g.DirectCommand(q(t, "origin/main", "HEAD")); err != nil || !reflect.DeepEqual(c, cmds[4]) {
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
		{"no merge base, but git complained", &gittest.Runner{
			SharedPointExitCode: gittest.NoSharedPoint,
			Noisy:               map[gitadapter.Step]bool{gitadapter.StepSharedPoint: true},
		}},
		{"a commit cannot be read (walk exits 128)", &gittest.Runner{
			SharedPointExitCode: gittest.NoSharedPoint, HistoryExitCode: 128,
		}},
		{"walk exits 128 with a count", &gittest.Runner{
			SharedPointExitCode: gittest.NoSharedPoint, History: []byte("3\n"), HistoryExitCode: 128,
		}},
		{"walk succeeds, but git complained", &gittest.Runner{
			SharedPointExitCode: gittest.NoSharedPoint,
			Noisy:               map[gitadapter.Step]bool{gitadapter.StepReadableHistory: true},
		}},
		{"walk prints nothing", &gittest.Runner{SharedPointExitCode: gittest.NoSharedPoint, History: []byte{}}},
		{"walk prints a bare newline", &gittest.Runner{SharedPointExitCode: gittest.NoSharedPoint, History: []byte("\n")}},
		{"walk prints no newline", &gittest.Runner{SharedPointExitCode: gittest.NoSharedPoint, History: []byte("3")}},
		{"walk prints two lines", &gittest.Runner{SharedPointExitCode: gittest.NoSharedPoint, History: []byte("3\n4\n")}},
		{"walk prints a non-count", &gittest.Runner{SharedPointExitCode: gittest.NoSharedPoint, History: []byte("-3\n")}},
		{"walk fills the room", &gittest.Runner{
			SharedPointExitCode: gittest.NoSharedPoint, History: []byte("12345678901234567890\n"), IgnoreLimit: true,
		}},
		{"walk over the limit", &gittest.Runner{
			SharedPointExitCode: gittest.NoSharedPoint, History: []byte("123456789012345678901\n"),
		}},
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

	// A shared point ends the questions: the histories are never walked.
	shared := &gittest.Runner{ExitCode: 128}
	_, _ = adapter(shared).Changes(context.Background(), q(t, "a", "b"))
	for _, cmd := range shared.Commands() {
		if cmd.Step == gitadapter.StepReadableHistory {
			t.Error("a shared point still walked the histories")
		}
	}
	// The longest count the check allows is still an answer.
	longest := &gittest.Runner{
		ExitCode: 128, SharedPointExitCode: gittest.NoSharedPoint,
		History: []byte("1234567890123456789\n"), Direct: []byte("M\x00a\x00"),
	}
	if set, err := adapter(longest).Changes(context.Background(), q(t, "a", "b")); err != nil || set.Len() != 1 {
		t.Errorf("a 19-digit count: %v, %v", set.Paths(), err)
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
	if _, err := (gitadapter.Git{}).HistoryCheck(q(t, "a", "b")); problem(err) != gitadapter.ProblemInvalidConfig {
		t.Errorf("history check, no runner: %v", err)
	}
	if _, err := g.HistoryCheck(q(t, "a", "--all")); problem(err) != gitadapter.ProblemInvalidRevision {
		t.Errorf("history check, option-like revision: %v", err)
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

// TestRealGitUnreadableCommitIsNotUnrelated reproduces the case the
// readable-history check exists for. Main is c1-c2-m1-m2-m3 and the branch
// is c2-b1; b1 and m3 both add the same file x. With m1's object deleted,
// git before 2.45 cannot walk from m3 to c2, so merge-base says "no merge
// base" (exit 1, "error: Could not read"). Comparing b1 with m3 directly
// would then report only a, silently dropping the branch's x. The adapter
// must refuse instead, so the port falls back to "everything changed".
func TestRealGitUnreadableCommitIsNotUnrelated(t *testing.T) {
	git := gitOrSkip(t)
	repo := filepath.Join(t.TempDir(), "repo")
	if err := os.MkdirAll(repo, 0o755); err != nil {
		t.Fatal(err)
	}
	env := []string{"GIT_CONFIG_NOSYSTEM=1", "GIT_CONFIG_GLOBAL=/dev/null", "LC_ALL=C", "PATH=" + os.Getenv("PATH")}
	g := func(args ...string) string {
		return run(t, repo, env, git, append([]string{
			"-c", "user.name=t", "-c", "user.email=t@example.invalid",
			"-c", "commit.gpgsign=false", "-c", "gc.auto=0",
		}, args...)...)
	}
	commit := func(file, body, msg string) string {
		writeFile(t, filepath.Join(repo, file), body)
		g("add", "-A")
		g("commit", "-q", "-m", msg)
		return g("rev-parse", "HEAD")
	}
	g("init", "-q", "-b", "main")
	commit("a", "one\n", "c1")
	commit("a", "two\n", "c2")
	g("checkout", "-q", "-b", "branch")
	b1 := commit("x", "same\n", "b1")
	g("checkout", "-q", "main")
	m1 := commit("a", "three\n", "m1")
	commit("a", "four\n", "m2")
	m3 := commit("x", "same\n", "m3")

	a := gitadapter.Git{Program: git, RepoRoot: repo, Runner: execRunner{}, Limits: sc.DefaultLimits()}
	// Before the damage, the answer is the branch's own change.
	set, err := a.Changes(context.Background(), q(t, m3, b1))
	if err != nil || !reflect.DeepEqual(set.Changes(), []sc.Change{{Path: "x", Kind: sc.Added}}) {
		t.Fatalf("intact repository: %v, %v", set.Changes(), err)
	}
	// Git writes loose objects read-only, which Windows will not delete.
	object := filepath.Join(repo, ".git", "objects", m1[:2], m1[2:])
	if err := os.Chmod(object, 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.Remove(object); err != nil {
		t.Fatal(err)
	}

	// Controls: what git itself says about the damaged repository.
	probe, err := a.SharedPointCheck(q(t, m3, b1))
	if err != nil {
		t.Fatal(err)
	}
	res, err := (execRunner{}).Run(context.Background(), probe)
	if err != nil {
		t.Fatal(err)
	}
	if res.ExitCode == 1 && len(res.Stdout) == 0 {
		t.Log("this git answers \"no merge base\" for an unreadable commit (before 2.45)")
	} else {
		t.Logf("this git answers merge-base with exit %d", res.ExitCode)
	}
	walk, err := a.HistoryCheck(q(t, m3, b1))
	if err != nil {
		t.Fatal(err)
	}
	if res, err := (execRunner{}).Run(context.Background(), walk); err != nil || res.ExitCode == 0 {
		t.Fatalf("control: rev-list walked past an unreadable commit: exit %d, %v", res.ExitCode, err)
	}
	direct, err := a.DirectCommand(q(t, m3, b1))
	if err != nil {
		t.Fatal(err)
	}
	if res, err := (execRunner{}).Run(context.Background(), direct); err != nil || res.ExitCode != 0 ||
		string(res.Stdout) != "M\x00a\x00" {
		t.Fatalf("control: the direct diff = %q (exit %d), %v; want it to drop x", res.Stdout, res.ExitCode, err)
	}

	// The adapter refuses: the diff's own failure stands. It must do so
	// twice: with a Runner that sees git's "error: Could not read", and
	// with one that claims git was quiet, so the walk alone is shown to be
	// enough.
	for _, runner := range []gitadapter.Runner{execRunner{}, claimsQuiet{}} {
		a.Runner = runner
		set, err = a.Changes(context.Background(), q(t, m3, b1))
		var e *gitadapter.Error
		if !errors.As(err, &e) || e.Problem != gitadapter.ProblemNonZeroExit {
			t.Fatalf("%T, unreadable commit: %v, %v; want the diff's own failure", runner, set.Changes(), err)
		}
		got, outcome := sc.ChangesOrEverything(context.Background(), a, q(t, m3, b1), sc.DefaultLimits(), nil)
		if !got.IsEverything() || outcome == sc.Answered {
			t.Fatalf("%T, through the port: %v %v, want everything", runner, outcome, got.Paths())
		}
	}
}

// claimsQuiet runs git like execRunner but always reports a quiet standard
// error, to test the readable-history check on its own.
type claimsQuiet struct{}

func (claimsQuiet) Run(ctx context.Context, c gitadapter.Command) (gitadapter.Result, error) {
	res, err := execRunner{}.Run(ctx, c)
	res.Quiet = err == nil
	return res, err
}
