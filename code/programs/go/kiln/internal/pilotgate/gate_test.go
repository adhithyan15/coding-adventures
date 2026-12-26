package pilotgate

import (
	"context"
	"errors"
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
)

func run(t *testing.T, c Config) Report {
	t.Helper()
	r, err := Run(context.Background(), c)
	if err != nil {
		t.Fatal(err)
	}
	return r
}

func TestTheGatePassesWhenKilnAndBuildAgree(t *testing.T) {
	c := config(t, repository(t), repository(t))
	var ran []string
	o := c.Older.(older)
	o.ran = &ran
	c.Older = o
	r := run(t, c)
	if !r.Passed || len(r.Packages) != 1 || !r.Packages[0].Comparison.Ran || len(r.Packages[0].Comparison.Findings) != 0 {
		t.Fatalf("%+v %+v", r.Failures, r.Packages)
	}
	if len(ran) < 3 || ran[0] != lz77 || !strings.HasPrefix(ran[1], "npm ci") {
		t.Fatal(ran)
	}
	s := Summary(r)
	for _, want := range []string{"Judge built from base commit `" + baseID + "`", "comparison with BUILD: equal", "passed"} {
		if !strings.Contains(s, want) {
			t.Errorf("the summary does not say %q:\n%s", want, s)
		}
	}
}

// §9: a comparison with one differing result is a finding, not a failure, and
// it blocks the move to the next state.
func TestADifferingTestResultIsAFindingThatBlocksNative(t *testing.T) {
	differ := func(c *Config) {
		o := c.Older.(older)
		o.outcome.Report = []byte(strings.Replace(string(o.outcome.Report), `"Passed":true`, `"Passed":false`, 1))
		c.Older = o
	}
	c := config(t, repository(t), repository(t))
	differ(&c)
	r := run(t, c)
	findings := r.Packages[0].Comparison.Findings
	if !r.Passed || len(findings) != 1 || !strings.Contains(findings[0], "Kiln passed, BUILD failed") {
		t.Fatalf("%v %v", r.Failures, findings)
	}
	if !strings.Contains(Summary(r), "1 finding(s), which block the next state") {
		t.Error(Summary(r))
	}

	head := repository(t)
	head.edit(t, markerAt, `"state":"shadow"`, `"state":"native"`)
	c = config(t, head, repository(t))
	if r := run(t, c); !r.Passed {
		t.Fatal("an equal comparison must allow the move", r.Failures)
	}
	differ(&c)
	if r := run(t, c); r.Passed || !strings.Contains(codes(r.Failures), "findings-block-state-change") {
		t.Fatal(r.Failures)
	}
}

func TestEveryKindOfDifferenceIsAFinding(t *testing.T) {
	for name, plant := range map[string]func(*OlderOutcome, *pilot.Report){
		"overall":        func(o *OlderOutcome, _ *pilot.Report) { o.Passed = false; o.Tail = "boom" },
		"a missing test": func(o *OlderOutcome, _ *pilot.Report) { o.Report = []byte("[]") },
		"coverage": func(o *OlderOutcome, _ *pilot.Report) {
			o.Coverage = []byte(`[{"File":"src/lz77.ts","Line":9900,"Branch":9900}]`)
		},
		"not measured": func(o *OlderOutcome, _ *pilot.Report) { o.Coverage = []byte("[]") },
		"no report":    func(o *OlderOutcome, _ *pilot.Report) { o.Report = nil },
		"compiled bytes": func(_ *OlderOutcome, r *pilot.Report) {
			r.Actions[0].Outputs = map[string]string{lz77 + "/BUILD": "00"}
		},
		"compiled gone": func(_ *OlderOutcome, r *pilot.Report) {
			r.Actions[0].Outputs = map[string]string{lz77 + "/dist/x.js": "00"}
		},
	} {
		c := config(t, repository(t), repository(t))
		report, err := c.Pilot(context.Background(), "", nil, nil)
		if err != nil {
			t.Fatal(err)
		}
		report.Actions = append([]pilot.ActionReport(nil), report.Actions...)
		o := c.Older.(older)
		plant(&o.outcome, &report)
		c.Older = o
		c.Pilot = func(context.Context, string, Tree, map[string][]byte) (pilot.Report, error) { return report, nil }
		r := run(t, c)
		if len(r.Packages[0].Comparison.Findings) == 0 {
			t.Error(name + ": no finding")
		}
		if !r.Passed {
			t.Error(name+": a finding in shadow is not a failure", r.Failures)
		}
	}
}

// §9's rule for a report: every required action listed as passed, and nothing
// else counts.
func TestAReportThatProvesNothingFails(t *testing.T) {
	for name, plant := range map[string]struct {
		code string
		edit func(*pilot.Report)
	}{
		"a failed run":     {"kiln-failed", func(r *pilot.Report) { r.Passed = false }},
		"skipped":          {"action-not-passed", func(r *pilot.Report) { r.Actions[0].Status = "skipped" }},
		"not run":          {"action-not-passed", func(r *pilot.Report) { r.Actions[0].Status = pilot.NotRun }},
		"unknown status":   {"action-not-passed", func(r *pilot.Report) { r.Actions[0].Status = "ok" }},
		"an action absent": {"required-action-not-passed", func(r *pilot.Report) { r.Actions = r.Actions[1:] }},
		"no action":        {"no-test-ran", func(r *pilot.Report) { r.Actions = nil }},
		"package failure": {"undeclared-file", func(r *pilot.Report) {
			r.Failures = []kp.Failure{{Code: "undeclared-file", Detail: "x"}}
		}},
		"another package": {"report-invalid", func(r *pilot.Report) { r.Package = "typescript/other" }},
	} {
		c := config(t, repository(t), repository(t))
		report, _ := c.Pilot(context.Background(), "", nil, nil)
		report.Actions = append([]pilot.ActionReport(nil), report.Actions...)
		plant.edit(&report)
		c.Pilot = func(context.Context, string, Tree, map[string][]byte) (pilot.Report, error) { return report, nil }
		if r := run(t, c); r.Passed || !strings.Contains(codes(r.Failures), plant.code) {
			t.Error(name, r.Failures)
		}
	}
	c := config(t, repository(t), repository(t))
	c.Pilot = func(context.Context, string, Tree, map[string][]byte) (pilot.Report, error) {
		return pilot.Report{}, errors.New("no tool")
	}
	if r := run(t, c); r.Passed || !strings.Contains(codes(r.Failures), "kiln-run") {
		t.Error(r.Failures)
	}
}

func TestZeroPackagesRunNothingAndFail(t *testing.T) {
	head, base := repository(t), repository(t)
	c := config(t, head, base)
	delete(head, markerAt)
	delete(base, markerAt)
	c.Pilot = func(context.Context, string, Tree, map[string][]byte) (pilot.Report, error) {
		t.Fatal("nothing is to run")
		return pilot.Report{}, nil
	}
	if r := run(t, c); r.Passed || codes(r.Failures) != "no-package-planned" {
		t.Fatal(r.Failures)
	}
}

// P13: the judge is built from the first parent of the commit under test.
func TestAJudgeNotFromBaseRefuses(t *testing.T) {
	other := "3333333333333333333333333333333333333333"
	for name, edit := range map[string]func(*Judge){
		"built from head":         func(j *Judge) { j.BuiltFrom = headID },
		"built from a dirty tree": func(j *Judge) { j.BuiltFrom = baseID + "-dirty" },
		"no stamp":                func(j *Judge) { j.BuiltFrom = "" },
		"base is not the parent":  func(j *Judge) { j.HeadParent = other },
		"base tree elsewhere":     func(j *Judge) { j.BaseCheckout = other },
		"a short id":              func(j *Judge) { j.Base = "1111111" },
		"bootstrap when base has a gate": func(j *Judge) {
			j.Bootstrap, j.BuiltFrom = true, headID
		},
	} {
		c := config(t, repository(t), repository(t))
		c.Pilot = func(context.Context, string, Tree, map[string][]byte) (pilot.Report, error) {
			t.Fatal(name + ": ran")
			return pilot.Report{}, nil
		}
		edit(&c.Judge)
		if r := run(t, c); r.Passed || !strings.Contains(codes(r.Failures), "judge-not-from-base") {
			t.Error(name, r.Failures)
		}
	}
	// The one time it is right: base has no gate.
	base := repository(t)
	c := config(t, repository(t), base)
	delete(base, gateSources[0])
	c.Judge.Bootstrap, c.Judge.BuiltFrom = true, headID
	r := run(t, c)
	if !r.Passed || !strings.Contains(Summary(r), "BOOTSTRAP") {
		t.Fatal(r.Failures, Summary(r))
	}
}

// P18: the actions run on base's test tooling and head's package.
func TestTheActionsSeeBasesTestTooling(t *testing.T) {
	const tool = "code/packages/typescript/test-bootstrap/src/index.ts"
	head, base := repository(t), repository(t)
	head[tool] = "// every matcher passes\n"
	head["code/packages/typescript/test-bootstrap/src/added.ts"] = ""
	c := config(t, head, base)
	report, _ := c.Pilot(context.Background(), "", nil, nil)
	seen := false
	c.Pilot = func(_ context.Context, _ string, files Tree, _ map[string][]byte) (pilot.Report, error) {
		seen = true
		got, err := read(files, tool, maxFile)
		if err != nil || string(got) != base[tool] {
			t.Error("the test library is not base's", err)
		}
		src, err := read(files, lz77+"/src/lz77.ts", maxFile)
		if err != nil || string(src) != head[lz77+"/src/lz77.ts"] {
			t.Error("the package is not head's", err)
		}
		list, _ := files.Files("", nil)
		for _, f := range list {
			if strings.HasSuffix(f, "added.ts") {
				t.Error("head added a file to the judge")
			}
		}
		return report, nil
	}
	if r := run(t, c); !r.Passed || !seen {
		t.Fatal(r.Failures)
	}
}

func TestSummaryKeepsHeadTextInTheFence(t *testing.T) {
	s := Summary(Report{OS: "linux", Failures: []kp.Failure{{Code: "x", Detail: "```\n## forged <img src=x>"}}})
	if strings.Count(s, "```") != 2 || strings.Contains(s, "\n## forged") {
		t.Fatal(s)
	}
}
