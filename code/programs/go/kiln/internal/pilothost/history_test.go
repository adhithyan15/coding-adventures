package pilothost

import (
	"archive/zip"
	"bytes"
	"context"
	"errors"
	"io"
	"os"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilotgate"
)

// answers is a Fetcher that maps a path to a body.
type answers struct {
	t   *testing.T
	by  map[string]string
	err error
}

func (a answers) Get(_ context.Context, path string, _ int64) ([]byte, error) {
	rest, ok := strings.CutPrefix(path, "repos/o/r")
	if !ok {
		a.t.Fatal("unexpected path", path)
	}
	if a.err != nil {
		return nil, a.err
	}
	rest, _, _ = strings.Cut(rest, "?")
	body, ok := a.by[rest]
	if !ok {
		return nil, errors.New("not found")
	}
	return []byte(body), nil
}

func github(t *testing.T, a answers) *GitHubHistory {
	t.Helper()
	a.t = t
	g, err := NewGitHubHistory(a, "o/r")
	if err != nil {
		t.Fatal(err)
	}
	return g
}

const runsPath = "/actions/workflows/ci.yml/runs"

func runJSON(event, branch, path, headRepository string) string {
	return `{"total_count":1,"workflow_runs":[{"id":7,"event":"` + event + `","head_branch":"` + branch + `","head_sha":"abc","path":"` + path +
		`","created_at":"2027-01-01T00:00:00Z","repository":{"id":1},"head_repository":{"id":` + headRepository + `}}]}`
}

func TestRuns(t *testing.T) {
	ctx := context.Background()
	g := github(t, answers{by: map[string]string{runsPath: runJSON("push", "main", ciRunsPath, "1")}})
	got, err := g.Runs(ctx, "push", 1)
	if err != nil || len(got) != 1 || got[0].ID != 7 || got[0].HeadSHA != "abc" || got[0].Created == 0 {
		t.Fatal(got, err)
	}
	// A run that is not a push or schedule run of this workflow on this
	// repository's main is an error, not a row to skip.
	for _, body := range []string{runJSON("pull_request", "main", ciRunsPath, "1"), runJSON("push", "topic", ciRunsPath, "1"),
		runJSON("push", "main", ".github/workflows/other.yml", "1"), runJSON("push", "main", ciRunsPath, "2"), "{}", "[", ""} {
		if _, err := github(t, answers{by: map[string]string{runsPath: body}}).Runs(ctx, "push", 1); err == nil {
			t.Error("accepted", body)
		}
	}
	for _, a := range []answers{{err: errors.New("down")}, {}} {
		if _, err := github(t, a).Runs(ctx, "push", 1); err == nil {
			t.Error("a failed request passed")
		}
	}
	if _, err := g.Runs(ctx, "pull_request", 1); err == nil {
		t.Error("pull_request runs are not evidence")
	}
	huge := strings.Repeat(" ", maxAnswer+1)
	if _, err := github(t, answers{by: map[string]string{runsPath: huge}}).Runs(ctx, "push", 1); err == nil {
		t.Error("an oversized answer passed")
	}
}

func TestLegs(t *testing.T) {
	job := func(name, status, step string) string {
		return `{"name":"` + name + `","status":"` + status + `","conclusion":"success","started_at":"2027-01-01T00:00:00Z",` +
			`"completed_at":"2027-01-01T00:01:00Z","steps":[{"name":"Run the pilot gate","conclusion":"` + step + `"}]}`
	}
	const linux = "Kiln pilot (ubuntu-latest) / gate (ubuntu-latest)"
	body := `{"total_count":5,"jobs":[` + strings.Join([]string{job(linux, "completed", "success"),
		job("Kiln pilot (windows-2025) / gate (windows-2025)", "completed", "skipped"),
		job(linux, "in_progress", "success"), job("build", "completed", "success"),
		job("Kiln pilot (ubuntu-latest) / gate (windows-2025)", "completed", "success")}, ",") + `]}`
	run := pilotgate.HistoryRun{ID: 7, HeadSHA: "abc"}
	path := "/actions/runs/7/jobs"
	got, err := github(t, answers{by: map[string]string{path: body}}).Legs(context.Background(), run)
	if err != nil || len(got) != 2 || !got[0].GateRan || !got[0].Steps || got[0].Host != "ubuntu-latest" || got[1].GateRan {
		t.Fatal(got, err)
	}
	// No step data is passed on as such.
	bare := `{"total_count":1,"jobs":[{"name":"` + linux + `","status":"completed","conclusion":"failure"}]}`
	got, err = github(t, answers{by: map[string]string{path: bare}}).Legs(context.Background(), run)
	if err != nil || len(got) != 1 || got[0].Steps || got[0].GateRan {
		t.Fatal(got, err)
	}
	for _, bad := range []string{`{"jobs":[]}`, `{"total_count":3,"jobs":[]}`, "x"} {
		if _, err := github(t, answers{by: map[string]string{path: bad}}).Legs(context.Background(), run); err == nil {
			t.Error("accepted", bad)
		}
	}
}

func zipped(t *testing.T, files map[string]string) string {
	t.Helper()
	var b bytes.Buffer
	w := zip.NewWriter(&b)
	for name, data := range files {
		f, err := w.Create(name)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := io.WriteString(f, data); err != nil {
			t.Fatal(err)
		}
	}
	if err := w.Close(); err != nil {
		t.Fatal(err)
	}
	return b.String()
}

func TestReports(t *testing.T) {
	list := func(total, name, expired, runID, sha string) string {
		return `{"total_count":` + total + `,"artifacts":[{"id":9,"name":"` + name + `","expired":` + expired +
			`,"workflow_run":{"id":` + runID + `,"head_sha":"` + sha + `"}}]}`
	}
	const name = "kiln-pilot-report-ubuntu-latest"
	run := pilotgate.HistoryRun{ID: 7, HeadSHA: "abc"}
	get := func(listing, archive string) ([][]byte, error) {
		return github(t, answers{by: map[string]string{"/actions/runs/7/artifacts": listing,
			"/actions/artifacts/9/zip": archive}}).Reports(context.Background(), run, "ubuntu-latest")
	}
	good := zipped(t, map[string]string{reportFile: "{}"})
	got, err := get(list("1", name, "false", "7", "abc"), good)
	if err != nil || len(got) != 1 || string(got[0]) != "{}" {
		t.Fatal(got, err)
	}
	for what, c := range map[string][2]string{
		"expired":         {list("1", name, "true", "7", "abc"), good},
		"another name":    {list("1", "other", "false", "7", "abc"), good},
		"another run":     {list("1", name, "false", "8", "abc"), good},
		"another commit":  {list("1", name, "false", "7", "def"), good},
		"not all listed":  {list("2", name, "false", "7", "abc"), good},
		"not a zip":       {list("1", name, "false", "7", "abc"), "nope"},
		"another file":    {list("1", name, "false", "7", "abc"), zipped(t, map[string]string{"../x": "{}"})},
		"two files":       {list("1", name, "false", "7", "abc"), zipped(t, map[string]string{reportFile: "{}", "b": ""})},
		"a bomb":          {list("1", name, "false", "7", "abc"), zipped(t, map[string]string{reportFile: strings.Repeat("a", maxReport+1)})},
		"a huge download": {list("1", name, "false", "7", "abc"), strings.Repeat("a", maxZip+1)},
	} {
		if _, err := get(c[0], c[1]); err == nil {
			t.Error(what, "was accepted")
		}
	}
}

func TestTheRepositoryName(t *testing.T) {
	for _, bad := range []string{"", "o", "o/r/x", "../r", "o/..", "o/.", "o/r?x=1", "o/r#"} {
		if _, err := NewGitHubHistory(nil, bad); err == nil {
			t.Error("accepted", bad)
		}
	}
}

// Gh with the process replaced: what it is started with, and what of its
// output is believed.
func TestGh(t *testing.T) {
	env := func(name string) string {
		return map[string]string{"PATH": "/bin", "HOME": "/h", "GITHUB_SECRET": "x", "GH_HOST": "evil"}[name]
	}
	say := func(out, problem string, fail error) *Gh {
		g := NewGh("gh", "tok", env)
		g.start = func(_ context.Context, program string, args, got []string, stdout, stderr io.Writer) error {
			if program != "gh" || strings.Join(args, " ") != "api --method GET repos/o/r/x" {
				t.Fatal(program, args)
			}
			all := strings.Join(got, "\n")
			if !strings.Contains(all, "GH_TOKEN=tok") || !strings.Contains(all, "PATH=/bin") ||
				strings.Contains(all, "GITHUB_SECRET") || strings.Contains(all, "GH_HOST") {
				t.Fatal(got)
			}
			_, _ = io.WriteString(stdout, out)
			_, _ = io.WriteString(stderr, problem)
			return fail
		}
		return g
	}
	ctx := context.Background()
	if got, err := say("{}", "", nil).Get(ctx, "repos/o/r/x", 2); err != nil || string(got) != "{}" {
		t.Fatal(string(got), err)
	}
	if _, err := say("abc", "", nil).Get(ctx, "repos/o/r/x", 2); err == nil {
		t.Fatal("too large")
	}
	_, err := say("", "gh: API rate limit exceeded (HTTP 403)\nsecret", errors.New("exit 1")).Get(ctx, "repos/o/r/x", 2)
	if err == nil || !strings.Contains(err.Error(), "rate limit") || strings.Contains(err.Error(), "secret") {
		t.Fatal(err)
	}
	_, err = say("", `Get "https://blob/x?sig=abc": refused`, errors.New("exit 1")).Get(ctx, "repos/o/r/x", 2)
	if err == nil || strings.Contains(err.Error(), "sig=") {
		t.Fatal(err)
	}
}

// The real process start, against a program that is not there and one that is.
func TestGhStartsAProgram(t *testing.T) {
	ctx := context.Background()
	if _, err := NewGh("no-such-program-kiln", "t", os.Getenv).Get(ctx, "x", 10); err == nil {
		t.Fatal("started nothing and passed")
	}
	// `go api --method ...` is refused by go: a nonzero exit.
	if _, err := NewGh("go", "t", os.Getenv).Get(ctx, "x", 10); err == nil {
		t.Fatal("a failed program passed")
	}
}

// A page that holds fewer runs than the count allows is not the end.
func TestAShortPageFails(t *testing.T) {
	ctx := context.Background()
	one := `{"id":7,"event":"push","head_branch":"main","head_sha":"abc","path":"` + ciRunsPath +
		`","created_at":"2027-01-01T00:00:00Z","repository":{"id":1},"head_repository":{"id":1}}`
	page := func(total string, rows int) string {
		return `{` + total + `"workflow_runs":[` + strings.TrimSuffix(strings.Repeat(one+",", rows), ",") + `]}`
	}
	for _, c := range []struct {
		total      string
		rows, page int
		ok         bool
	}{
		{`"total_count":0,`, 0, 1, true},
		{`"total_count":1,`, 1, 1, true},
		{`"total_count":2,`, 1, 1, false},
		{`"total_count":150,`, 0, 1, false},
		{`"total_count":150,`, 99, 1, false},
		{`"total_count":150,`, 100, 1, true},
		{`"total_count":150,`, 50, 2, true},
		{`"total_count":150,`, 0, 2, false},
		{`"total_count":150,`, 0, 3, true},
		// The service lists at most 1,000, whatever it counts.
		{`"total_count":2500,`, 99, 10, false},
		{`"total_count":2500,`, 100, 10, true},
		{`"total_count":0,`, 0, 11, true},
		{`"total_count":2500,`, 0, 11, true},
		{``, 1, 1, false},
	} {
		g := github(t, answers{by: map[string]string{runsPath: page(c.total, c.rows)}})
		if _, err := g.Runs(ctx, "push", c.page); (err == nil) != c.ok {
			t.Error(c.total, c.rows, "rows, page", c.page, err)
		}
	}
}

func TestATagCalledMainIsNotTheBranch(t *testing.T) {
	body := func(path, ref string) string {
		return strings.Replace(runJSON("push", "main", ciRunsPath, "1"), `"id":7,`,
			`"id":7,"referenced_workflows":[{"path":"`+path+`","ref":"`+ref+`"}],`, 1)
	}
	const local = "o/r/.github/workflows/kiln-pilot.yml@abc"
	for _, c := range []struct {
		path, ref string
		ok        bool
	}{
		{local, "refs/heads/main", true},
		{local, "refs/tags/main", false},
		{local, "", false},
		{"other/repo/.github/workflows/x.yml@v1", "refs/tags/v1", true},
	} {
		g := github(t, answers{by: map[string]string{runsPath: body(c.path, c.ref)}})
		if _, err := g.Runs(context.Background(), "push", 1); (err == nil) != c.ok {
			t.Error(c.path, c.ref, err)
		}
	}
}

func TestAncestor(t *testing.T) {
	sha, of := strings.Repeat("a", 40), strings.Repeat("b", 40)
	// of first: the status then describes sha as seen from it.
	path := "/compare/" + of + "..." + sha
	ask := func(body string) (bool, error) {
		return github(t, answers{by: map[string]string{path: body}}).Ancestor(context.Background(), sha, of)
	}
	answer := func(status, mergeBase string) string {
		return `{"status":"` + status + `","merge_base_commit":{"sha":"` + mergeBase + `"}}`
	}
	for _, c := range []struct {
		status, mergeBase string
		on, ok            bool
	}{
		{"behind", sha, true, true},
		{"identical", sha, true, true},
		{"ahead", of, false, true},
		{"diverged", "c", false, true},
		{"behind", of, false, false},
		{"", sha, false, false},
		{"odd", sha, false, false},
	} {
		on, err := ask(answer(c.status, c.mergeBase))
		if on != c.on || (err == nil) != c.ok {
			t.Error(c.status, c.mergeBase, on, err)
		}
	}
	if on, err := ask("x"); on || err == nil {
		t.Error("not JSON")
	}
	g := github(t, answers{err: errors.New("down")})
	if on, err := g.Ancestor(context.Background(), sha, of); on || err == nil {
		t.Error("a failed request passed")
	}
	if _, err := g.Ancestor(context.Background(), "main", of); err == nil {
		t.Error("not a commit id")
	}
}
