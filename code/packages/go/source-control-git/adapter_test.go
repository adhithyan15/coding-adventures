package gitadapter_test

import (
	"bytes"
	"context"
	"errors"
	"go/ast"
	"go/parser"
	"go/token"
	"os"
	"path/filepath"
	"reflect"
	"regexp"
	"runtime"
	"strconv"
	"strings"
	"testing"
	"time"

	sc "github.com/adhithyan15/coding-adventures/code/packages/go/source-control"
	gitadapter "github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git"
	"github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git/gittest"
)

func rev(t testing.TB, s string) sc.Revision {
	t.Helper()
	r, err := sc.NewRevision(s)
	if err != nil {
		t.Fatal(err)
	}
	return r
}

func q(t testing.TB, from, to string) sc.Query { return sc.Query{From: rev(t, from), To: rev(t, to)} }

func adapter(r gitadapter.Runner) gitadapter.Git {
	return gitadapter.Git{Program: "/usr/bin/git", RepoRoot: "/repo", Runner: r, Limits: sc.DefaultLimits()}
}

func problem(err error) gitadapter.Problem {
	var e *gitadapter.Error
	if errors.As(err, &e) {
		return e.Problem
	}
	return gitadapter.ProblemNone
}

// --- The exact command --------------------------------------------------------

func TestCommandIsExactlyHardened(t *testing.T) {
	r := &gittest.Runner{}
	g := adapter(r)
	if _, err := g.Changes(context.Background(), q(t, "origin/main", "HEAD")); err != nil {
		t.Fatal(err)
	}
	cmds := r.Commands()
	if len(cmds) != 2 {
		t.Fatalf("commands = %d", len(cmds))
	}
	global := []string{
		"--no-pager", "-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null",
		"-c", "core.commitGraph=false", "-c", "advice.graftFileDeprecated=false",
	}
	check := cmds[0]
	if check.Step != gitadapter.StepShallowCheck || check.MaxStdoutBytes != len("false\n")+1 ||
		!reflect.DeepEqual(check.Args, append(append([]string(nil), global...), "rev-parse", "--is-shallow-repository")) {
		t.Errorf("shallow check = %+v", check)
	}
	c := cmds[1]
	if c.Step != gitadapter.StepDiff {
		t.Errorf("second command is step %d", c.Step)
	}
	if !reflect.DeepEqual(check.Env, c.Env) || check.Program != c.Program || check.Dir != c.Dir {
		t.Error("the shallow check and the diff run differently")
	}
	want := []string{
		"--no-pager", "-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null",
		"-c", "core.commitGraph=false", "-c", "advice.graftFileDeprecated=false", "diff",
		"--no-ext-diff", "--no-textconv", "--no-color", "--no-renames", "--no-relative",
		"--ignore-submodules=none", "-O/dev/null", "--name-status", "-z", "--end-of-options",
		"origin/main...HEAD", "--",
	}
	if !reflect.DeepEqual(c.Args, want) {
		t.Errorf("args =\n%q\nwant\n%q", c.Args, want)
	}
	wantEnv := []string{
		"GIT_CONFIG_NOSYSTEM=1", "GIT_CONFIG_GLOBAL=/dev/null", "GIT_OPTIONAL_LOCKS=0",
		"GIT_TERMINAL_PROMPT=0", "GIT_PAGER=cat", "LC_ALL=C",
		"GIT_NO_LAZY_FETCH=1", "GIT_ALLOW_PROTOCOL=", "GIT_NO_REPLACE_OBJECTS=1",
		"GIT_GRAFT_FILE=/dev/null", "GIT_CEILING_DIRECTORIES=/",
	}
	if !reflect.DeepEqual(c.Env, wantEnv) {
		t.Errorf("env = %q", c.Env)
	}
	if c.Program != "/usr/bin/git" || c.Dir != "/repo" || c.MaxStdoutBytes != sc.DefaultLimits().MaxInput+1 {
		t.Errorf("command = %+v", c)
	}
	// The environment is a copy: changing it cannot change the next command.
	c.Env[0] = "X=1"
	if again, _ := g.Command(q(t, "a", "b")); again.Env[0] != "GIT_CONFIG_NOSYSTEM=1" {
		t.Error("environment shared between commands")
	}
}

// TestShallowCheckGatesTheDiff: only git's exact answer for a full
// repository lets the diff run. Every other answer refuses, and the diff is
// never started.
func TestShallowCheckGatesTheDiff(t *testing.T) {
	ctx := context.Background()
	cases := []struct {
		name   string
		runner *gittest.Runner
		want   gitadapter.Problem
	}{
		{"shallow", &gittest.Runner{Shallow: []byte("true\n")}, gitadapter.ProblemShallowRepository},
		{"no newline", &gittest.Runner{Shallow: []byte("false")}, gitadapter.ProblemMalformedOutput},
		{"echoed option (old git)", &gittest.Runner{Shallow: []byte("--is\n"), IgnoreLimit: true}, gitadapter.ProblemMalformedOutput},
		{"empty", &gittest.Runner{Shallow: []byte{}}, gitadapter.ProblemMalformedOutput},
		{"upper case", &gittest.Runner{Shallow: []byte("FALSE\n")}, gitadapter.ProblemMalformedOutput},
		{"git failed", &gittest.Runner{ShallowExitCode: 128}, gitadapter.ProblemNonZeroExit},
		{"too long", &gittest.Runner{Shallow: []byte("false\nfalse\n")}, gitadapter.ProblemRunFailed},
		{"fills the room", &gittest.Runner{Shallow: []byte("false\n\n"), IgnoreLimit: true}, gitadapter.ProblemOutputTooLarge},
		{"truncating runner", &gittest.Runner{Shallow: []byte("false\nfalse\n"), IgnoreLimit: true}, gitadapter.ProblemOutputTooLarge},
	}
	for _, c := range cases {
		c.runner.Stdout = []byte("M\x00a\x00")
		_, err := adapter(c.runner).Changes(ctx, q(t, "a", "b"))
		if problem(err) != c.want {
			t.Errorf("%s: %v, want %v", c.name, err, c.want)
		}
		if cmds := c.runner.Commands(); len(cmds) != 1 || cmds[0].Step != gitadapter.StepShallowCheck {
			t.Errorf("%s: ran %d commands; the diff must not run", c.name, len(cmds))
		}
	}
	r := &gittest.Runner{Stdout: []byte("M\x00a\x00")}
	if set, err := adapter(r).Changes(ctx, q(t, "a", "b")); err != nil || set.Len() != 1 {
		t.Errorf("full repository: %v", err)
	}
	if _, err := (gitadapter.Git{Program: "git", RepoRoot: "/r", Runner: r, Limits: sc.DefaultLimits()}).ShallowCheck(); problem(err) != gitadapter.ProblemInvalidConfig {
		t.Errorf("shallow check with a relative program: %v", err)
	}
}

func TestConfigRefusals(t *testing.T) {
	r := &gittest.Runner{}
	bad := []gitadapter.Git{
		{Program: "/git", RepoRoot: "/r", Limits: sc.DefaultLimits()},
		{Program: "git", RepoRoot: "/r", Runner: r, Limits: sc.DefaultLimits()},
		{Program: "./git", RepoRoot: "/r", Runner: r, Limits: sc.DefaultLimits()},
		{Program: "C:git", RepoRoot: "/r", Runner: r, Limits: sc.DefaultLimits()},
		{Program: "/git", RepoRoot: "repo", Runner: r, Limits: sc.DefaultLimits()},
		{Program: "/git", RepoRoot: "", Runner: r, Limits: sc.DefaultLimits()},
		{Program: "/git", RepoRoot: "/r", Runner: r},
		{Program: "/git", RepoRoot: "/", Runner: r, Limits: sc.DefaultLimits()},
		{Program: "/git", RepoRoot: `C:\`, Runner: r, Limits: sc.DefaultLimits()},
		{Program: "/git", RepoRoot: "/r", Runner: r, Limits: sc.Limits{MaxChanges: 1, MaxPathBytes: 1, MaxInput: int(^uint(0) >> 1)}},
	}
	for i, g := range bad {
		if _, err := g.Changes(context.Background(), q(t, "a", "b")); problem(err) != gitadapter.ProblemInvalidConfig {
			t.Errorf("case %d: %v", i, err)
		}
	}
	for _, ok := range []string{`C:\Git\bin\git.exe`, "c:/git", "/usr/bin/git"} {
		g := gitadapter.Git{Program: ok, RepoRoot: `D:\repo`, Runner: r, Limits: sc.DefaultLimits()}
		if _, err := g.Command(q(t, "a", "b")); err != nil {
			t.Errorf("%s refused: %v", ok, err)
		}
	}
	if _, err := adapter(r).Changes(context.Background(), sc.Query{}); problem(err) != gitadapter.ProblemIncompleteQuery {
		t.Errorf("incomplete query: %v", err)
	}
	if len(r.Commands()) != 0 {
		t.Error("a refused configuration still ran git")
	}
}

func TestCeilingIsTheParentOfRepoRoot(t *testing.T) {
	cases := map[string]string{
		"/work/repo":   "/work",
		"/repo":        "/",
		`C:\work\repo`: `C:\work`,
		`C:\repo`:      `C:\`,
		"c:/a/b":       "c:/a",
		"/a/.b/c..d":   "/a/.b",
	}
	for root, want := range cases {
		g := adapter(&gittest.Runner{})
		g.RepoRoot = root
		c, err := g.Command(q(t, "a", "b"))
		if err != nil {
			t.Fatalf("%s: %v", root, err)
		}
		if got := c.Env[len(c.Env)-1]; got != "GIT_CEILING_DIRECTORIES="+want {
			t.Errorf("%s: %s", root, got)
		}
	}
}

func TestUncleanRepoRootRefused(t *testing.T) {
	for _, root := range []string{
		"/work/repo/", "/work/repo//", "/work//repo", "/work/repo/.", "/work/repo/..",
		"/work/./repo", "/work/../repo", `C:\w\r\`, `C:\w\..\r`, `C:\w\\r`,
		"/a:b/repo", "/a;b/repo", "/repo:x", "/", `C:\`, "C:/",
	} {
		g := adapter(&gittest.Runner{})
		g.RepoRoot = root
		if _, err := g.Command(q(t, "a", "b")); problem(err) != gitadapter.ProblemInvalidConfig {
			t.Errorf("%q accepted: %v", root, err)
		}
	}
}

// TestEnvironmentIsTheCommandsEnvironment: the exported environment is
// exactly the one every command carries, a fresh copy each time, and it
// refuses the same repository roots the adapter refuses.
func TestEnvironmentIsTheCommandsEnvironment(t *testing.T) {
	g := adapter(&gittest.Runner{})
	c, err := g.Command(q(t, "a", "b"))
	if err != nil {
		t.Fatal(err)
	}
	env, err := gitadapter.Environment(g.RepoRoot)
	if err != nil || !reflect.DeepEqual(env, c.Env) {
		t.Fatalf("Environment = %q, %v; the command carries %q", env, err, c.Env)
	}
	env[0] = "X=1"
	if again, _ := gitadapter.Environment(g.RepoRoot); again[0] != "GIT_CONFIG_NOSYSTEM=1" {
		t.Error("environment shared between calls")
	}
	if got, _ := gitadapter.Environment("/work/repo"); got[len(got)-1] != "GIT_CEILING_DIRECTORIES=/work" {
		t.Errorf("ceiling = %q", got[len(got)-1])
	}
	for _, root := range []string{"", "repo", "/work/repo/", "/work/../repo", "/"} {
		if env, err := gitadapter.Environment(root); env != nil || problem(err) != gitadapter.ProblemInvalidConfig {
			t.Errorf("Environment(%q) = %q, %v; want ProblemInvalidConfig", root, env, err)
		}
	}
}

func TestRevisionRefusals(t *testing.T) {
	r := &gittest.Runner{}
	g := adapter(r)
	for _, ok := range []string{"main", "origin/main", "HEAD~1", "HEAD^2", "v1.2.3", "release-2026_12", "0123abcd"} {
		if _, err := g.Command(q(t, ok, "HEAD")); err != nil {
			t.Errorf("%q refused: %v", ok, err)
		}
	}
	for _, bad := range []string{"-p", "--output=/tmp/x", ".hidden", "/abs", "a..b", "a...b", "x..", "@{u}", "HEAD@{1}", "a:b", "a*", "a?", "a[b", "é", strings.Repeat("a", 256)} {
		if _, err := g.Command(q(t, bad, "HEAD")); problem(err) != gitadapter.ProblemInvalidRevision {
			t.Errorf("%q: %v", bad, err)
		}
		if _, err := g.Command(q(t, "HEAD", bad)); problem(err) != gitadapter.ProblemInvalidRevision {
			t.Errorf("to %q: %v", bad, err)
		}
	}
	if _, err := g.Command(q(t, "main.x", "HEAD")); err != nil {
		t.Errorf("single dot refused: %v", err)
	}
}

// --- Running ------------------------------------------------------------------------

func TestChangesTranslatesToNeutralKinds(t *testing.T) {
	out := "M\x00b.go\x00A\x00a.go\x00D\x00gone\x00T\x00link\x00R100\x00old/x\x00new/x\x00C075\x00src\x00copy\x00"
	r := &gittest.Runner{Stdout: []byte(out)}
	set, err := adapter(r).Changes(context.Background(), q(t, "a", "b"))
	if err != nil {
		t.Fatal(err)
	}
	want := []sc.Change{
		{Path: "a.go", Kind: sc.Added},
		{Path: "b.go", Kind: sc.Modified},
		{Path: "copy", Kind: sc.Added},
		{Path: "gone", Kind: sc.Deleted},
		{Path: "link", Kind: sc.Modified},
		{Path: "new/x", Kind: sc.Added},
		{Path: "old/x", Kind: sc.Deleted},
	}
	if !reflect.DeepEqual(set.Changes(), want) {
		t.Fatalf("changes = %v", set.Changes())
	}
	empty, err := adapter(&gittest.Runner{}).Changes(context.Background(), q(t, "a", "b"))
	if err != nil || empty.Len() != 0 || empty.IsEverything() {
		t.Fatalf("no output: %v", err)
	}
}

func TestRunFailures(t *testing.T) {
	ctx := context.Background()
	boom := errors.New("exec failed")
	_, err := adapter(&gittest.Runner{Err: boom}).Changes(ctx, q(t, "a", "b"))
	if problem(err) != gitadapter.ProblemRunFailed || !errors.Is(err, boom) || !errors.Is(err, gitadapter.ProblemRunFailed) {
		t.Errorf("run failed: %v", err)
	}
	_, err = adapter(&gittest.Runner{ExitCode: 128}).Changes(ctx, q(t, "a", "b"))
	var e *gitadapter.Error
	if !errors.As(err, &e) || e.Problem != gitadapter.ProblemNonZeroExit || e.Index != 128 {
		t.Errorf("exit: %v", err)
	}
	g := adapter(&gittest.Runner{Stdout: []byte("M\x00abcdef\x00")})
	g.Limits.MaxInput = 4
	if _, err := g.Changes(ctx, q(t, "a", "b")); !errors.Is(err, gittest.ErrTooMuchOutput) {
		t.Errorf("runner limit: %v", err)
	}
	g.Runner = &gittest.Runner{Stdout: []byte("M\x00abcdef\x00"), IgnoreLimit: true}
	if _, err := g.Changes(ctx, q(t, "a", "b")); problem(err) != gitadapter.ProblemOutputTooLarge {
		t.Errorf("misbehaving runner trusted: %v", err)
	}
	// A Runner that truncates at the room it was given, instead of failing,
	// must not yield a precise answer. Output of exactly MaxInput is fine.
	g = adapter(&gittest.Runner{Stdout: []byte("M\x00ab\x00A\x00c\x00")})
	g.Limits.MaxInput = 8 // the output is 9 bytes: exactly the room given
	if _, err := g.Changes(ctx, q(t, "a", "b")); problem(err) != gitadapter.ProblemOutputTooLarge {
		t.Errorf("truncating runner trusted: %v", err)
	}
	g.Limits.MaxInput = 9
	if set, err := g.Changes(ctx, q(t, "a", "b")); err != nil || set.Len() != 2 {
		t.Errorf("exact limit: %v", err)
	}
	_, err = adapter(&gittest.Runner{Stdout: []byte("M\x00/etc/passwd\x00")}).Changes(ctx, q(t, "a", "b"))
	if problem(err) != gitadapter.ProblemPathRefused || !errors.Is(err, sc.ProblemAbsolutePath) {
		t.Errorf("path: %v", err)
	}
	tctx, cancel := context.WithTimeout(ctx, 10*time.Millisecond)
	defer cancel()
	_, err = adapter(&gittest.Runner{Hang: true}).Changes(tctx, q(t, "a", "b"))
	if !errors.Is(err, context.DeadlineExceeded) {
		t.Errorf("hang: %v", err)
	}
}

func TestFallsBackThroughThePort(t *testing.T) {
	// The consumer sees only the port: a failing git means everything changed.
	set, outcome := sc.ChangesOrEverything(context.Background(), adapter(&gittest.Runner{ExitCode: 1}), q(t, "a", "b"), sc.DefaultLimits(), nil)
	if outcome != sc.ProviderFailed || !set.IsEverything() {
		t.Fatalf("outcome = %v", outcome)
	}
}

// --- Parsing --------------------------------------------------------------------------

func TestParseNameStatusRefusals(t *testing.T) {
	cases := []struct {
		in    string
		p     gitadapter.Problem
		index int
	}{
		{"M\x00a", gitadapter.ProblemMalformedOutput, -1},
		{"M\x00", gitadapter.ProblemMalformedOutput, 0},
		{"M\x00\x00", gitadapter.ProblemMalformedOutput, 1},
		{"\x00a\x00", gitadapter.ProblemMalformedOutput, 0},
		{"MM\x00a\x00", gitadapter.ProblemMalformedOutput, 0},
		{"R\x00a\x00b\x00", gitadapter.ProblemMalformedOutput, 0},
		{"R1000\x00a\x00b\x00", gitadapter.ProblemMalformedOutput, 0},
		{"R101\x00a\x00b\x00", gitadapter.ProblemMalformedOutput, 0},
		{"R1x\x00a\x00b\x00", gitadapter.ProblemMalformedOutput, 0},
		{"R100\x00a\x00", gitadapter.ProblemMalformedOutput, 0},
		{"R100\x00a\x00\x00", gitadapter.ProblemMalformedOutput, 1},
		{"C050\x00\x00b\x00", gitadapter.ProblemMalformedOutput, 1},
		{"U\x00a\x00", gitadapter.ProblemUnsupportedStatus, 0},
		{"X\x00a\x00", gitadapter.ProblemUnsupportedStatus, 0},
		{"M\x00a\x00B\x00b\x00", gitadapter.ProblemUnsupportedStatus, 2},
		{"m\x00a\x00", gitadapter.ProblemUnsupportedStatus, 0},
		{"1\x00a\x00", gitadapter.ProblemMalformedOutput, 0},
	}
	for _, c := range cases {
		_, err := gitadapter.ParseNameStatus([]byte(c.in), 100)
		var e *gitadapter.Error
		if !errors.As(err, &e) || e.Problem != c.p || e.Index != c.index {
			t.Errorf("Parse(%q) = %v (%+v), want %v at %d", c.in, err, e, c.p, c.index)
		}
	}
	if _, err := gitadapter.ParseNameStatus([]byte("R100\x00a\x00b\x00"), 1); problem(err) != gitadapter.ProblemOutputTooLarge {
		t.Errorf("rename over the change limit: %v", err)
	}
	if _, err := gitadapter.ParseNameStatus([]byte("A\x00a\x00A\x00b\x00"), 1); problem(err) != gitadapter.ProblemOutputTooLarge {
		t.Errorf("over the change limit: %v", err)
	}
	if got, err := gitadapter.ParseNameStatus([]byte("R0\x00a\x00b\x00C100\x00c\x00d\x00"), 10); err != nil || len(got) != 3 {
		t.Errorf("score bounds: %v %v", got, err)
	}
}

func TestParseMemoryIsBounded(t *testing.T) {
	measure := func(f func()) uint64 {
		var before, after runtime.MemStats
		runtime.GC()
		runtime.ReadMemStats(&before)
		f()
		runtime.ReadMemStats(&after)
		return after.TotalAlloc - before.TotalAlloc
	}
	nuls := make([]byte, 16<<20)
	if got := measure(func() { _, _ = gitadapter.ParseNameStatus(nuls, 1<<20) }); got > 1<<20 {
		t.Errorf("NUL flood allocated %d bytes", got)
	}
	many := bytes.Repeat([]byte("M\x00a\x00"), 4<<20)
	var err error
	if got := measure(func() { _, err = gitadapter.ParseNameStatus(many, 1000) }); got > 1<<20 {
		t.Errorf("many records allocated %d bytes", got)
	}
	if problem(err) != gitadapter.ProblemOutputTooLarge {
		t.Errorf("many records: %v", err)
	}
}

func TestProblemsAndMessages(t *testing.T) {
	for p := gitadapter.Problem(0); p < 40; p++ {
		name := p.String()
		if (p <= gitadapter.ProblemShallowRepository) == (name == "unknown") {
			t.Errorf("problem %d = %q", p, name)
		}
	}
	m := gitadapter.English()
	if !gitadapter.MessagesComplete(m) {
		t.Fatal("English catalog incomplete")
	}
	if m.Problem(gitadapter.Problem(99)) != m.Prefix+"unknown" {
		t.Error("out of range")
	}
	m.Problems[gitadapter.ProblemRunFailed] = ""
	if gitadapter.MessagesComplete(m) {
		t.Error("missing sentence not detected")
	}
	e := &gitadapter.Error{Problem: gitadapter.ProblemNonZeroExit, Index: 1}
	if e.Error() != gitadapter.English().Problem(gitadapter.ProblemNonZeroExit) || !errors.Is(e, gitadapter.ProblemNonZeroExit) {
		t.Errorf("Error() = %q", e.Error())
	}
}

// --- Guards on the package itself ------------------------------------------------------

func TestImportAllowlist(t *testing.T) {
	allowed := map[string]bool{
		"context": true, "sync": true,
		"github.com/adhithyan15/coding-adventures/code/packages/go/source-control":     true,
		"github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git": true,
	}
	files, _ := filepath.Glob("*.go")
	more, _ := filepath.Glob("gittest/*.go")
	checked := 0
	for _, f := range append(files, more...) {
		if strings.HasSuffix(f, "_test.go") {
			continue
		}
		src, err := os.ReadFile(f)
		if err != nil {
			t.Fatal(err)
		}
		parsed, err := parser.ParseFile(token.NewFileSet(), f, src, parser.ImportsOnly)
		if err != nil {
			t.Fatal(err)
		}
		for _, imp := range parsed.Imports {
			path, _ := strconv.Unquote(imp.Path.Value)
			if !allowed[path] {
				t.Errorf("%s imports %s, which is not on the allowlist", f, path)
			}
		}
		checked++
	}
	if checked < 6 {
		t.Fatalf("checked only %d files", checked)
	}
}

func TestNoInlineMessages(t *testing.T) {
	files, _ := filepath.Glob("*.go")
	more, _ := filepath.Glob("gittest/*.go")
	for _, f := range append(files, more...) {
		if strings.HasSuffix(f, "_test.go") || f == "messages.go" || f == "tokens.go" {
			continue
		}
		for _, lit := range sentenceLiterals(t, f) {
			t.Errorf("%s has an inline sentence %q; move it to messages.go", f, lit)
		}
	}
}

// sentenceLiterals returns the string literals in file f that look like a
// sentence: two words separated by a space. Those belong in messages.go.
func sentenceLiterals(t *testing.T, f string) []string {
	t.Helper()
	parsed, err := parser.ParseFile(token.NewFileSet(), f, nil, 0)
	if err != nil {
		t.Fatal(err)
	}
	var out []string
	ast.Inspect(parsed, func(n ast.Node) bool {
		if lit, ok := n.(*ast.BasicLit); ok && lit.Kind == token.STRING {
			s, _ := strconv.Unquote(lit.Value)
			if wordSpaceWord.MatchString(s) {
				out = append(out, s)
			}
		}
		return true
	})
	return out
}

var wordSpaceWord = regexp.MustCompile(`[A-Za-z] +[A-Za-z]`)

// --- Fuzzing ---------------------------------------------------------------------------------

func FuzzParseNameStatus(f *testing.F) {
	f.Add([]byte("M\x00a\x00R100\x00b\x00c\x00"))
	f.Add([]byte("U\x00a\x00"))
	f.Add([]byte("C7\x00\x00\x00"))
	f.Fuzz(func(t *testing.T, out []byte) {
		changes, err := gitadapter.ParseNameStatus(out, 32)
		if err != nil {
			if problem(err) == gitadapter.ProblemNone {
				t.Fatalf("error without a problem: %v", err)
			}
			return
		}
		if len(changes) > 32 {
			t.Fatalf("limit exceeded: %d", len(changes))
		}
		for _, c := range changes {
			if c.Path == "" || c.Kind < sc.Added || c.Kind > sc.Deleted {
				t.Fatalf("bad change %+v", c)
			}
		}
	})
}
