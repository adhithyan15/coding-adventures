package cleanconsumers

import (
	"context"
	"errors"
	"reflect"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/entrychange"
)

// fake is a cleaner and a runner that write into one shared journal, so the
// order of cleans and runs can be asserted.
type fake struct {
	journal  *[]string
	side     string
	failures map[string]int // remaining failures per package
	checkErr error
	cleanErr error
	cancel   context.CancelFunc // called by the first Run
}

func (f *fake) note(line string) { *f.journal = append(*f.journal, f.side+line) }

func (f *fake) Check(_ context.Context, paths []string) error {
	f.note("check " + strings.Join(paths, ","))
	return f.checkErr
}

func (f *fake) Clean(context.Context, []string) error {
	f.note("clean")
	return f.cleanErr
}

func (f *fake) Run(_ context.Context, name string) (bool, string) {
	f.note("run " + name)
	if f.cancel != nil {
		f.cancel()
	}
	if f.failures[name] > 0 {
		f.failures[name]--
		return false, "boom " + name
	}
	return true, ""
}

func pair(journal *[]string, side string, failures map[string]int) (Checkout, *fake) {
	f := &fake{journal: journal, side: side, failures: failures}
	w := NewWorkspace([]Package{ts("lib"), ts("app"), rust("native")},
		[][2]string{{"lib", "app"}, {"native", "lib"}})
	return Checkout{Workspace: w, TypeScriptRoots: []string{"t"}, Cleaner: f, Runner: f}, f
}

func TestCleansBeforeEveryConsumerAndRunsNoTypeScriptPrerequisite(t *testing.T) {
	var journal []string
	head, _ := pair(&journal, "", nil)
	var heard []string
	results, err := Run(context.Background(), head, nil, []string{"lib", "app"}, func(r Result) { heard = append(heard, r.Name) })
	if err != nil {
		t.Fatal(err)
	}
	want := []string{
		"check code/packages/rust/native,t",
		"clean", "run native", "run lib",
		"clean", "run native", "run app",
	}
	if !reflect.DeepEqual(journal, want) {
		t.Errorf("journal: %v", journal)
	}
	if len(results) != 2 || results[0].Outcome != Passed || results[1].Outcome != Passed || len(heard) != 2 {
		t.Errorf("results: %+v", results)
	}
}

func TestRetryAndBaseline(t *testing.T) {
	cases := []struct {
		name       string
		head, base map[string]int
		noBase     bool
		want       Outcome
		baseRuns   bool
	}{
		{"passes on retry", map[string]int{"app": 1}, nil, false, PassedOnRetry, false},
		{"new", map[string]int{"app": 2}, nil, false, NewFailure, true},
		{"new despite a flaky base", map[string]int{"app": 2}, map[string]int{"app": 1}, false, NewFailure, true},
		{"pre-existing", map[string]int{"app": 2}, map[string]int{"app": 2}, false, PreExisting, true},
		{"prerequisite fails on both", map[string]int{"native": 2}, map[string]int{"native": 2}, false, PreExisting, true},
		{"no baseline", map[string]int{"app": 2}, nil, true, NewFailure, false},
	}
	for _, c := range cases {
		var journal []string
		head, _ := pair(&journal, "", c.head)
		base, _ := pair(&journal, "base ", c.base)
		basePointer := &base
		if c.noBase {
			basePointer = nil
		}
		results, err := Run(context.Background(), head, basePointer, []string{"app"}, nil)
		if err != nil || len(results) != 1 || results[0].Outcome != c.want {
			t.Errorf("%s: %+v, %v", c.name, results, err)
			continue
		}
		ran := strings.Contains(strings.Join(journal, "\n"), "base run")
		if ran != c.baseRuns {
			t.Errorf("%s: base ran = %v: %v", c.name, ran, journal)
		}
		if ran {
			text := strings.Join(journal, "\n")
			if strings.Index(text, "base check") > strings.Index(text, "clean") {
				t.Errorf("%s: a tree was cleaned before both were checked: %v", c.name, journal)
			}
		}
	}
}

func TestAConsumerTheBaseLacksIsNew(t *testing.T) {
	var journal []string
	head, _ := pair(&journal, "", map[string]int{"app": 2})
	base, _ := pair(&journal, "base ", nil)
	base.Workspace = NewWorkspace(nil, nil)
	results, err := Run(context.Background(), head, &base, []string{"app"}, nil)
	if err != nil || results[0].Outcome != NewFailure || results[0].Failed != "app" || results[0].Output != "boom app" {
		t.Errorf("%+v, %v", results, err)
	}
	if strings.Contains(strings.Join(journal, "\n"), "base ") {
		t.Errorf("the base was touched: %v", journal)
	}
}

func TestRefusalsAndAborts(t *testing.T) {
	broken := errors.New("broken")
	for _, c := range []struct {
		name  string
		spoil func(head, base *fake)
		want  string
		runs  int
	}{
		{"dirty head", func(h, _ *fake) { h.checkErr = broken }, "refusing to clean the checkout", 0},
		{"dirty base", func(_, b *fake) { b.checkErr = broken }, "refusing to clean the baseline", 0},
		{"head cleaner", func(h, _ *fake) { h.cleanErr = broken }, "cleaning before app", 0},
		{"base cleaner", func(h, b *fake) { h.failures = map[string]int{"app": 2}; b.cleanErr = broken }, "baseline: cleaning", 4},
	} {
		var journal []string
		head, h := pair(&journal, "", nil)
		base, b := pair(&journal, "base ", nil)
		c.spoil(h, b)
		_, err := Run(context.Background(), head, &base, []string{"app"}, nil)
		if err == nil || !strings.Contains(err.Error(), c.want) {
			t.Errorf("%s: %v", c.name, err)
		}
		if got := strings.Count(strings.Join(journal, "\n"), "run "); got != c.runs {
			t.Errorf("%s: %d runs: %v", c.name, got, journal)
		}
	}
}

func TestCancellationIsNotAVerdict(t *testing.T) {
	var journal []string
	head, f := pair(&journal, "", nil)
	ctx, cancel := context.WithCancel(context.Background())
	f.cancel = cancel
	results, err := Run(ctx, head, nil, []string{"app"}, nil)
	if !errors.Is(err, context.Canceled) || len(results) != 0 {
		t.Errorf("%+v, %v", results, err)
	}
}

func TestNothingToRunTouchesNothing(t *testing.T) {
	var journal []string
	head, _ := pair(&journal, "", nil)
	if results, err := Run(context.Background(), head, nil, nil, nil); err != nil || results != nil || journal != nil {
		t.Errorf("%v %v %v", results, err, journal)
	}
}

func TestReport(t *testing.T) {
	report := Report{
		Mode:     "Mode.",
		Triggers: []entrychange.Trigger{{Package: "a`\n## x", Reasons: []string{"r"}}},
		Selection: Selection{Candidates: []string{"a", "b", "c", "d", "e"}, Selected: []string{"a", "b", "c", "d"},
			Unsampled: []string{"e"}},
		Results: []Result{
			{Name: "a"}, {Name: "b", Outcome: PassedOnRetry},
			{Name: "c", Outcome: NewFailure, Failed: "native"}, {Name: "d", Outcome: PreExisting, Failed: "d"},
		},
		Baseline: true, Executed: true,
	}
	text := report.Markdown()
	for _, want := range []string{
		"`a??## x`: `r`", "Ran 4 of 5 consumers.", "### New failures (1)", "`c (prerequisite native failed)`",
		"### Pre-existing failures (also fail at base) (1)", "- `d`", "### Passed only on retry (1)", "### Not sampled (1)",
	} {
		if !strings.Contains(text, want) {
			t.Errorf("missing %q in\n%s", want, text)
		}
	}
	if report.ExitCode() != 1 {
		t.Error("a new failure must exit 1")
	}
	report.Baseline = false
	if !strings.Contains(report.Markdown(), "no baseline given") {
		t.Error("an unclassified failure must say so")
	}
	report.Results = report.Results[3:]
	if report.ExitCode() != 0 {
		t.Error("pre-existing failures must exit 0")
	}
	report.Incomplete = "cleaner broke"
	if report.ExitCode() != 2 || !strings.Contains(report.Markdown(), "do not read as a pass") {
		t.Error("undecided must exit 2 and say so")
	}
	dry := Report{Selection: Selection{Candidates: []string{"a"}, Selected: []string{"a"}}}
	if text := dry.Markdown(); !strings.Contains(text, "Selected (not run) 1 of 1") || !strings.Contains(text, "### Selected (1)") {
		t.Errorf("dry run:\n%s", text)
	}
}
