package gitdiff

// gitdiff's own logic, tested through the source-control port's simulated
// provider and the git adapter's scripted Runner (no process starts):
//
//   - the question it asks (From = the base, To = HEAD);
//   - how the port's three kinds become statuses;
//   - that every way of getting no usable answer is an error, never a
//     list, and never "nothing changed";
//   - that git output the old in-package parser refused is still refused,
//     now by the adapter;
//   - the package's own rules: no adapter, no Runner, no fmt, no process
//     library, and every sentence in messages.go.

import (
	"context"
	"errors"
	"go/ast"
	"go/parser"
	"go/token"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"testing"
	"time"

	sc "github.com/adhithyan15/coding-adventures/code/packages/go/source-control"
	gitadapter "github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git"
	"github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git/gittest"
	"github.com/adhithyan15/coding-adventures/code/packages/go/source-control/simulated"
)

func changeSet(t *testing.T, changes ...sc.Change) sc.ChangeSet {
	t.Helper()
	set, err := sc.NewChangeSet(changes, sc.DefaultLimits())
	if err != nil {
		t.Fatal(err)
	}
	return set
}

func TestAsksForTheBaseAgainstHEAD(t *testing.T) {
	provider := &simulated.Provider{Answer: changeSet(t, sc.Change{Path: "a/x.go", Kind: sc.Modified})}
	rec := &simulated.Recorder{}
	// No BUILD front changed, so the marker pass never runs and repoRoot
	// is never read.
	files, statuses, err := GetChangedFilesWithStatus(context.Background(), Source{Provider: provider, Recorder: rec}, "/nonexistent", "origin/main")
	if err != nil || !slices.Equal(files, []string{"a/x.go"}) || statuses["a/x.go"] != 'M' {
		t.Fatalf("answer = %v %v %v", files, statuses, err)
	}
	queries := provider.Queries()
	if len(queries) != 1 || queries[0].From.Text() != "origin/main" || queries[0].To.Text() != "HEAD" {
		t.Fatalf("queries = %v", queries)
	}
	if events := rec.Events(); len(events) != 1 || events[0].Outcome != sc.Answered || events[0].Changes != 1 {
		t.Fatalf("the composer's recorder got %v", events)
	}
}

// The port's kinds become A, M and D; only A and M are additive. The port
// already merged duplicates and sorted, so the files come out in path order.
func TestKindsBecomeStatuses(t *testing.T) {
	set := changeSet(t,
		sc.Change{Path: "e/new", Kind: sc.Added},
		sc.Change{Path: "e/old", Kind: sc.Deleted},
		sc.Change{Path: "a/x.go", Kind: sc.Modified},
		sc.Change{Path: "b/CHANGELOG.md", Kind: sc.Deleted},
		sc.Change{Path: "c/y.md", Kind: sc.Added},
	)
	files, statuses := fromChangeSet(set)
	if want := []string{"a/x.go", "b/CHANGELOG.md", "c/y.md", "e/new", "e/old"}; !slices.Equal(files, want) {
		t.Fatalf("files = %v, want %v", files, want)
	}
	for path, want := range map[string]bool{"a/x.go": true, "b/CHANGELOG.md": false, "c/y.md": true, "e/new": true, "e/old": false, "missing": false} {
		if got := statuses.Additive(path); got != want {
			t.Errorf("Additive(%q) = %t, want %t", path, got, want)
		}
	}
	if kindStatus(sc.Kind(0)) != StatusOrdinary || kindStatus(sc.Kind(9)) != StatusOrdinary {
		t.Error("a kind outside the port's three is not ordinary")
	}
}

// An empty answer is an empty diff: a successful answer, so a non-nil empty
// slice, a non-nil empty map and no error. Callers that ask "was there an
// answer?" (nil check) and "did anything change?" (length check) must both
// get the right answer from it.
func TestEmptyAnswerIsAnEmptyDiff(t *testing.T) {
	files, statuses, err := GetChangedFilesWithStatus(context.Background(), Source{Provider: &simulated.Provider{}}, "/nonexistent", "base")
	if err != nil || files == nil || len(files) != 0 || statuses == nil || len(statuses) != 0 {
		t.Fatalf("empty answer = %#v %#v %v, want [] {} nil", files, statuses, err)
	}
}

// Every way of getting no usable answer is a *DiffError with nil files and
// statuses, so the caller falls back to building more. The outcome says
// which way it was.
func TestNoUsableAnswerIsAnError(t *testing.T) {
	boom := errors.New("store unavailable")
	expired, cancel := context.WithCancel(context.Background())
	cases := []struct {
		name     string
		ctx      context.Context
		src      Source
		base     string
		outcome  sc.Outcome
		provider error
	}{
		{"no provider", context.Background(), Source{}, "base", sc.NoProvider, nil},
		{"provider failed", context.Background(), Source{Provider: &simulated.Provider{Err: boom}}, "base", sc.ProviderFailed, boom},
		{"everything changed", context.Background(), Source{Provider: &simulated.Provider{Answer: sc.EverythingChanged()}}, "base", sc.Answered, nil},
		{"answer after the deadline", expired, Source{Provider: &simulated.Provider{Cancel: cancel}}, "base", sc.TooLate, nil},
		{"base with a space", context.Background(), Source{Provider: &simulated.Provider{}}, "origin main", sc.InvalidQuery, sc.ProblemInvalidRevision},
		{"empty base", context.Background(), Source{Provider: &simulated.Provider{}}, "", sc.InvalidQuery, sc.ProblemInvalidRevision},
	}
	for _, c := range cases {
		files, statuses, err := GetChangedFilesWithStatus(c.ctx, c.src, "/nonexistent", c.base)
		var diffErr *DiffError
		if files != nil || statuses != nil || !errors.As(err, &diffErr) {
			t.Errorf("%s: %v %v %v, want nil, nil, a *DiffError", c.name, files, statuses, err)
			continue
		}
		if diffErr.Outcome != c.outcome || diffErr.Base != c.base {
			t.Errorf("%s: outcome %v base %q, want %v %q", c.name, diffErr.Outcome, diffErr.Base, c.outcome, c.base)
		}
		if c.provider != nil && !errors.Is(err, c.provider) {
			t.Errorf("%s: %v does not wrap %v", c.name, err, c.provider)
		}
		if !strings.Contains(err.Error(), strconv.Quote(c.base)) {
			t.Errorf("%s: %q does not name the base", c.name, err)
		}
	}
	// A hung store is cut off by the caller's deadline.
	short, stop := context.WithTimeout(context.Background(), 20*time.Millisecond)
	defer stop()
	if _, _, err := GetChangedFilesWithStatus(short, Source{Provider: &simulated.Provider{Hang: true}}, "/nonexistent", "base"); !errors.Is(err, context.DeadlineExceeded) {
		t.Errorf("hung provider: %v", err)
	}
}

// The port's own refusal (here, a limit the caller's Limits catch) is
// carried as the DiffError's Problem.
func TestPortRefusalIsCarried(t *testing.T) {
	long := strings.Repeat("a", sc.DefaultLimits().MaxPathBytes+1)
	bigLimits := sc.DefaultLimits()
	bigLimits.MaxPathBytes *= 2
	set, err := sc.NewChangeSet([]sc.Change{{Path: long, Kind: sc.Added}}, bigLimits)
	if err != nil {
		t.Fatal(err)
	}
	_, _, err = GetChangedFilesWithStatus(context.Background(), Source{Provider: &simulated.Provider{Answer: set}}, "/nonexistent", "base")
	var diffErr *DiffError
	if !errors.As(err, &diffErr) || diffErr.Outcome != sc.OverLimit || diffErr.Problem != sc.ProblemPathTooLong {
		t.Fatalf("over-long path: %v", err)
	}
	if !strings.Contains(err.Error(), sc.ProblemPathTooLong.Error()) {
		t.Errorf("%q does not say why", err)
	}
}

// The git output the old in-package parser refused is refused by the
// adapter now, and the refusal is no answer here: never a partial list,
// never "nothing changed".
func TestUndecodableGitOutputIsNoAnswer(t *testing.T) {
	for name, out := range map[string]string{
		"only NULs":     "\x00\x00",
		"leading NUL":   "\x00M\x00a/x.go\x00",
		"doubled NUL":   "M\x00a/x.go\x00\x00M\x00b/y.go\x00",
		"truncated":     "M\x00a/x.go\x00D",
		"empty path":    "M\x00a/x.go\x00M\x00\x00",
		"short rename":  "M\x00a/x.go\x00R100\x00e/old",
		"no final NUL":  "M\x00a/x.go",
		"unmerged path": "U\x00a/x.go\x00",
	} {
		provider := gitadapter.Git{Program: "/usr/bin/git", RepoRoot: "/repo", Runner: &gittest.Runner{Stdout: []byte(out)}, Limits: sc.DefaultLimits()}
		files, statuses, err := GetChangedFilesWithStatus(context.Background(), Source{Provider: provider}, "/nonexistent", "base")
		var diffErr *DiffError
		if files != nil || statuses != nil || !errors.As(err, &diffErr) || diffErr.Outcome != sc.ProviderFailed {
			t.Errorf("%s: %v %v %v, want no answer", name, files, statuses, err)
		}
	}
	// A shallow repository is refused too: its history can hide changes.
	provider := gitadapter.Git{Program: "/usr/bin/git", RepoRoot: "/repo", Runner: &gittest.Runner{Shallow: []byte("true\n")}, Limits: sc.DefaultLimits()}
	if _, _, err := GetChangedFilesWithStatus(context.Background(), Source{Provider: provider}, "/nonexistent", "base"); !errors.Is(err, gitadapter.ProblemShallowRepository) {
		t.Errorf("shallow repository: %v", err)
	}
}

func TestMessagesAreComplete(t *testing.T) {
	if !MessagesComplete(English()) {
		t.Fatal("the English catalog has a gap")
	}
	if MessagesComplete(Messages{}) {
		t.Fatal("an empty catalog passed")
	}
}

// --- Rules on the package itself ----------------------------------------------

// gitdiff consumes the port and nothing behind it: no adapter, no Runner,
// no process library of its own, and no fmt (issue #21842). The remaining
// git passes go through internal/gitexec.
func TestImportsStayOnThePort(t *testing.T) {
	banned := map[string]string{
		"fmt":     "#21842: no fmt; sentences go in messages.go",
		"os/exec": "processes start in gitexec or the composer's Runner",
		"github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git":            "adapters are imported only by the composer (KILN19 §2)",
		"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitrunner": "the Runner belongs to the composer",
	}
	for _, f := range shippedFiles(t) {
		parsed, err := parser.ParseFile(token.NewFileSet(), f, nil, parser.ImportsOnly)
		if err != nil {
			t.Fatal(err)
		}
		for _, imp := range parsed.Imports {
			path, _ := strconv.Unquote(imp.Path.Value)
			if why, bad := banned[path]; bad {
				t.Errorf("%s imports %s: %s", f, path, why)
			}
		}
	}
}

// The files this change rewrote keep every sentence in messages.go. (The
// CI-workflow classifier predates the rule; see issue #21842's ratchet.)
func TestNoInlineSentences(t *testing.T) {
	for _, f := range []string{"gitdiff.go"} {
		parsed, err := parser.ParseFile(token.NewFileSet(), f, nil, 0)
		if err != nil {
			t.Fatal(err)
		}
		ast.Inspect(parsed, func(n ast.Node) bool {
			if lit, ok := n.(*ast.BasicLit); ok && lit.Kind == token.STRING {
				if s, _ := strconv.Unquote(lit.Value); sentence.MatchString(s) {
					t.Errorf("%s has an inline sentence %q; move it to messages.go", f, s)
				}
			}
			return true
		})
	}
}

var sentence = regexp.MustCompile(`[A-Za-z] +[A-Za-z]`)

func shippedFiles(t *testing.T) []string {
	t.Helper()
	all, err := filepath.Glob("*.go")
	if err != nil {
		t.Fatal(err)
	}
	var out []string
	for _, f := range all {
		if !strings.HasSuffix(f, "_test.go") {
			out = append(out, f)
		}
	}
	if len(out) < 3 {
		t.Fatalf("found only %v", out)
	}
	if _, err := os.Stat("messages.go"); err != nil {
		t.Fatal(err)
	}
	return out
}
