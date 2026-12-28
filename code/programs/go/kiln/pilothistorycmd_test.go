package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"sort"
	"strings"
	"testing"
	"time"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilotgate"
)

type memTree map[string]string

func (m memTree) Files(string, []string) ([]string, error) {
	var out []string
	for f := range m {
		out = append(out, f)
	}
	sort.Strings(out)
	return out, nil
}

func (m memTree) Open(name string) (io.ReadCloser, error) {
	data, ok := m[name]
	if !ok {
		return nil, errors.New("no such file")
	}
	return io.NopCloser(strings.NewReader(data)), nil
}

// daily is a clean history: n daily scheduled runs carrying all three hosts.
type daily struct {
	n   int
	now time.Time
}

const testedCommit = "2222222222222222222222222222222222222222"

func (d daily) Runs(_ context.Context, event string, page int) ([]pilotgate.HistoryRun, error) {
	var out []pilotgate.HistoryRun
	if event == "schedule" && page == 1 {
		for i := range d.n {
			out = append(out, pilotgate.HistoryRun{ID: int64(100 - i), HeadSHA: strings.Repeat("a", 40),
				Created: d.now.Unix() - 60 - int64(i)*86400})
		}
	}
	return out, nil
}

func (d daily) Ancestor(context.Context, string, string) (bool, error) { return true, nil }

func (d daily) Legs(context.Context, pilotgate.HistoryRun) ([]pilotgate.Leg, error) {
	var out []pilotgate.Leg
	for _, h := range []string{"ubuntu-latest", "windows-2025", "macos-latest"} {
		out = append(out, pilotgate.Leg{Host: h, Conclusion: "success", GateRan: true, Steps: true})
	}
	return out, nil
}

func (d daily) Reports(_ context.Context, run pilotgate.HistoryRun, host string) ([][]byte, error) {
	goos := map[string]string{"ubuntu-latest": "linux", "windows-2025": "windows", "macos-latest": "darwin"}[host]
	data, err := json.Marshal(pilotgate.Report{Schema: pilotgate.ReportSchema, Base: strings.Repeat("b", 40),
		Head: run.HeadSHA, OS: goos, Passed: true, Failures: []kp.Failure{},
		Packages: []pilotgate.PackageReport{{
			PackagePlan: pilotgate.PackagePlan{Name: "typescript/lz77", State: pilotgate.Native},
			Kiln:        &pilot.Report{Package: "typescript/lz77", Passed: true},
			Comparison:  pilotgate.Comparison{Ran: true, Findings: []string{}},
		}}})
	return [][]byte{data}, err
}

func markerIn(state string) memTree {
	return memTree{"code/kiln/owners/typescript/lz77.json": `{"schema":"kiln-owner/1","package":"typescript/lz77","state":"` +
		state + `","required_actions":["unit"],"removed_actions":[]}`}
}

func TestPilotHistoryCommand(t *testing.T) {
	now := time.Date(2027, 3, 1, 0, 0, 0, 0, time.UTC)
	base := "1111111111111111111111111111111111111111"
	type want struct {
		code  int
		asked bool
		text  string
	}
	for name, c := range map[string]struct {
		head      string
		token     string
		history   pilotgate.History
		err       error
		changed   []string
		builtFrom string
		bootstrap bool
		want      want
	}{
		"nothing moves":    {head: pilotgate.Native, want: want{0, false, "nothing to prove"}},
		"proven":           {head: pilotgate.Retired, token: "t", history: daily{25, now}, want: want{0, true, "may move to retired"}},
		"19 runs":          {head: pilotgate.Retired, token: "t", history: daily{19, now}, want: want{1, true, "retire-unproven"}},
		"no token":         {head: pilotgate.Retired, history: daily{25, now}, want: want{1, false, "there is no KILN_HISTORY_TOKEN"}},
		"no history":       {head: pilotgate.Retired, token: "t", err: errors.New("bad repository"), want: want{1, true, "bad repository"}},
		"workflow edited":  {head: pilotgate.Retired, token: "t", history: daily{25, now}, changed: []string{".github/workflows/ci.yml"}, want: want{1, false, "retire-with-workflow-change"}},
		"unreadable":       {head: "}", want: want{1, false, "history-error"}},
		"not from base":    {head: pilotgate.Retired, token: "t", history: daily{25, now}, builtFrom: testedCommit, want: want{1, false, "judge-not-from-base"}},
		"bootstrap is not": {head: pilotgate.Retired, token: "t", history: daily{25, now}, bootstrap: true, builtFrom: testedCommit, want: want{1, false, "judge-not-from-base"}},
	} {
		t.Run(name, func(t *testing.T) {
			asked := false
			summary := filepath.Join(t.TempDir(), "summary.md")
			built := base
			if c.builtFrom != "" {
				built = c.builtFrom
			}
			host := gateHost{
				open: func(dir string) pilotgate.Tree {
					if strings.HasSuffix(dir, "head") {
						return markerIn(c.head)
					}
					return markerIn(pilotgate.Native)
				},
				identify: func(a gateArgs) (pilotgate.Judge, []string, error) {
					return pilotgate.Judge{Base: base, BaseCheckout: base, Head: testedCommit, HeadParent: base,
						BuiltFrom: built, Bootstrap: c.bootstrap}, c.changed, nil
				},
				older: func(string) pilotgate.Older { return nil },
				history: func(repository, token string) (pilotgate.History, error) {
					asked = true
					if repository != "o/r" || token != c.token {
						t.Error(repository, token)
					}
					return c.history, c.err
				},
				getenv: func(string) string { return c.token },
				now:    func() time.Time { return now },
			}
			var out, errOut bytes.Buffer
			code := runGate([]string{"history", "--head", "head", "--base", "base", "--base-commit", base,
				"--repository", "o/r", "--summary", summary}, &out, &errOut, host)
			text := out.String() + errOut.String()
			written, err := os.ReadFile(summary)
			if err != nil || !strings.Contains(string(written), c.want.text) {
				t.Error("summary:", string(written), err)
			}
			if code != c.want.code || asked != c.want.asked || !strings.Contains(text, c.want.text) {
				t.Fatalf("code %d, asked %v\n%s", code, asked, text)
			}
		})
	}
}

func TestTheRealHistoryRefusesABadRepository(t *testing.T) {
	if _, err := githubHistory("not a repository", "t"); err == nil {
		t.Fatal("accepted")
	}
	if _, err := githubHistory("o/r", ""); err == nil {
		t.Fatal("accepted no token")
	}
	if h, err := githubHistory("o/r", "t"); err != nil || h == nil {
		t.Fatal(err)
	}
}

// Linking `net` (or anything else that brings in cgo) would make the kiln
// binary depend on the C library.  It is also the sandbox's helper, and its
// trace tests expect the static program.
func TestKilnLinksNoCLibrary(t *testing.T) {
	cmd := exec.Command("go", "list", "-deps", ".")
	cmd.Env = append(os.Environ(), "GOWORK=off", "CGO_ENABLED=1")
	out, err := cmd.Output()
	if err != nil {
		t.Fatal(err)
	}
	for _, dep := range strings.Fields(string(out)) {
		if dep == "net" || dep == "runtime/cgo" || dep == "os/user" {
			t.Error("kiln links " + dep)
		}
	}
}

// `kiln pilot history` reaches the command from the program's entry point, not
// the usage text of `pilot run`.
func TestPilotHistoryIsRouted(t *testing.T) {
	var out, errOut bytes.Buffer
	if code := run([]string{"pilot", "history"}, &out, &errOut); code != 2 ||
		!strings.Contains(errOut.String(), "--repository OWNER/NAME") {
		t.Fatal(code, errOut.String())
	}
}
