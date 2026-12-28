package pilothost

import (
	"archive/zip"
	"bytes"
	"context"
	"errors"
	"io"
	"net/http"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilotgate"
)

// answers is a Doer that maps a path to a status and body.
type answers struct {
	t    *testing.T
	by   map[string]string
	code int
	err  error
}

func (a answers) Do(r *http.Request) (*http.Response, error) {
	if r.URL.Host != "api.github.com" || r.URL.Scheme != "https" || r.Method != http.MethodGet ||
		r.Header.Get("Authorization") != "Bearer tok" {
		a.t.Fatal("unexpected request", r.Method, r.URL)
	}
	if a.err != nil {
		return nil, a.err
	}
	path := strings.TrimPrefix(r.URL.Path, "/repos/o/r")
	body, ok := a.by[path]
	code := http.StatusOK
	if !ok {
		code = http.StatusNotFound
	}
	if a.code != 0 {
		code = a.code
	}
	return &http.Response{StatusCode: code, Body: io.NopCloser(strings.NewReader(body))}, nil
}

func github(t *testing.T, a answers) *GitHubHistory {
	t.Helper()
	a.t = t
	g, err := NewGitHubHistory(a, "o/r", "tok")
	if err != nil {
		t.Fatal(err)
	}
	return g
}

const runsPath = "/actions/workflows/ci.yml/runs"

func runJSON(event, branch, path, headRepository string) string {
	return `{"workflow_runs":[{"id":7,"event":"` + event + `","head_branch":"` + branch + `","head_sha":"abc","path":"` + path +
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
	for _, a := range []answers{{code: 403}, {err: errors.New("down")}, {}} {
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
	if err != nil || len(got) != 2 || !got[0].GateRan || got[0].Host != "ubuntu-latest" || got[1].GateRan {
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
		if _, err := NewGitHubHistory(nil, bad, "t"); err == nil {
			t.Error("accepted", bad)
		}
	}
	if _, err := NewGitHubHistory(nil, "o/r", ""); err == nil {
		t.Error("no token")
	}
}
