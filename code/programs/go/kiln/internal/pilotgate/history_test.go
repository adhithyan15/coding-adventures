package pilotgate

// The history check on a made-up record of runs.  Every control starts from a
// history that proves the package and plants one fault.

import (
	"context"
	"encoding/json"
	"errors"
	"strconv"
	"strings"
	"testing"
	"time"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
)

const historyPackage = "typescript/lz77"

var historyNow = time.Date(2027, 3, 1, 12, 0, 0, 0, time.UTC).Unix()

type fakeRun struct {
	run     HistoryRun
	event   string
	legs    []Leg
	reports map[string][][]byte
}

type fakeHistory struct {
	runs []*fakeRun // newest first
	fail string     // the method that errors
	// off are the commits that are not on main; asked counts the questions.
	off   map[string]bool
	asked map[string]int
	page  int
}

func (f *fakeHistory) Runs(_ context.Context, event string, page int) ([]HistoryRun, error) {
	if f.fail == "runs" {
		return nil, errors.New("boom")
	}
	var all []HistoryRun
	for _, r := range f.runs {
		if r.event == event {
			all = append(all, r.run)
		}
	}
	from := min((page-1)*f.page, len(all))
	return all[from:min(from+f.page, len(all))], nil
}

func (f *fakeHistory) Ancestor(_ context.Context, sha, of string) (bool, error) {
	if f.fail == "ancestor" {
		return false, errors.New("boom")
	}
	if of != baseID {
		return false, errors.New("asked about another commit than base: " + of)
	}
	if f.asked != nil {
		f.asked[sha]++
	}
	return !f.off[sha], nil
}

func (f *fakeHistory) find(id int64) *fakeRun {
	for _, r := range f.runs {
		if r.run.ID == id {
			return r
		}
	}
	return nil
}

func (f *fakeHistory) Legs(_ context.Context, run HistoryRun) ([]Leg, error) {
	if f.fail == "legs" {
		return nil, errors.New("boom")
	}
	return f.find(run.ID).legs, nil
}

func (f *fakeHistory) Reports(_ context.Context, run HistoryRun, host string) ([][]byte, error) {
	if f.fail == "reports" {
		return nil, errors.New("boom")
	}
	return f.find(run.ID).reports[host], nil
}

func goodReport(t testing.TB, head, goos string) Report {
	t.Helper()
	return Report{Schema: ReportSchema, Base: baseID, Head: head, OS: goos, Passed: true,
		Failures: nil, Packages: []PackageReport{{
			PackagePlan: PackagePlan{Name: historyPackage, State: Native, PreviousState: Native},
			Kiln:        &pilot.Report{Package: historyPackage, Passed: true},
			Comparison:  Comparison{Ran: true, Findings: []string{}},
		}}}
}

func encode(t testing.TB, r Report) []byte {
	t.Helper()
	data, err := json.Marshal(r)
	if err != nil {
		t.Fatal(err)
	}
	// The gate writes an empty list, never null.
	return []byte(strings.Replace(string(data), `"failures":null`, `"failures":[]`, 1))
}

// record is n runs, one every step, the newest an hour old, alternately push
// and schedule; schedule runs carry macOS as well.
func record(t testing.TB, n int, step time.Duration) *fakeHistory {
	t.Helper()
	f := &fakeHistory{page: 7}
	for i := range n {
		at := historyNow - 3600 - int64(i)*int64(step/time.Second)
		sha := strings.Repeat("a", 32) + strconv.Itoa(10000000+i)
		r := &fakeRun{run: HistoryRun{ID: int64(1000 - i), HeadSHA: sha, Created: at}, event: "push",
			reports: map[string][][]byte{}}
		hosts := [][2]string{{"ubuntu-latest", "linux"}, {"windows-2025", "windows"}}
		if i%2 == 1 {
			r.event = "schedule"
			hosts = append(hosts, [2]string{"macos-latest", "darwin"})
		}
		for _, h := range hosts {
			r.legs = append(r.legs, Leg{Host: h[0], Conclusion: "success", GateRan: true, Steps: true, Started: at, Finished: at})
			r.reports[h[0]] = [][]byte{encode(t, goodReport(t, sha, h[1]))}
		}
		f.runs = append(f.runs, r)
	}
	return f
}

func prove(f History) ([]Evidence, error) {
	return Prove(context.Background(), f, historyPackage, headID, baseID, historyNow)
}

func mustRefuse(t *testing.T, f History, want string) {
	t.Helper()
	_, err := prove(f)
	if err == nil || !strings.Contains(err.Error(), want) {
		t.Fatalf("want %q, got %v", want, err)
	}
}

// Forty runs ten hours apart: each host has 20 comparisons over more than
// seven days (macOS rides every other run).
func TestAProvenHistory(t *testing.T) {
	got, err := prove(record(t, 40, 10*time.Hour))
	if err != nil {
		t.Fatal(err)
	}
	for _, e := range got {
		if !e.enough() || e.Clean < NeededRuns {
			t.Fatal(e)
		}
	}
}

func TestNineteenCleanRunsFail(t *testing.T) {
	// 38 runs give macOS 19; a day apart, so the span is ample.
	mustRefuse(t, record(t, 38, 24*time.Hour), "macos-latest: 19 clean comparisons")
	// And on every host at once.
	f := record(t, 19, 24*time.Hour)
	mustRefuse(t, f, "end before there is enough evidence")
}

func TestTwentyRunsInsideSevenDaysFail(t *testing.T) {
	// 40 runs in under seven days: plenty of runs, too short a time.
	mustRefuse(t, record(t, 40, 4*time.Hour), "end before there is enough evidence")
	// The boundary: exactly seven days between the oldest and newest counted
	// runs of the host with the fewest (macOS: runs 1 to 39) passes, a
	// second less does not.
	exact := func(span int64) *fakeHistory {
		f := record(t, 40, time.Hour)
		for i, r := range f.runs {
			if i >= 38 {
				r.run.Created = f.runs[1].run.Created - span
			}
		}
		return f
	}
	if _, err := prove(exact(NeededSpan)); err != nil {
		t.Fatal(err)
	}
	mustRefuse(t, exact(NeededSpan-1), "end before")
}

func TestAnUnresolvedFindingFails(t *testing.T) {
	f := record(t, 60, 10*time.Hour)
	run := f.runs[4] // a push run
	r := goodReport(t, run.run.HeadSHA, "linux")
	r.Packages[0].Comparison.Findings = []string{"typescript/lz77: coverage differs"}
	run.reports["ubuntu-latest"] = [][]byte{encode(t, r)}
	mustRefuse(t, f, "1 unresolved finding(s)")

	// The same finding older than the 20 clean comparisons over seven days is
	// resolved.
	f = record(t, 90, 10*time.Hour)
	run = f.runs[70]
	r.Head = run.run.HeadSHA
	run.reports["ubuntu-latest"] = [][]byte{encode(t, r)}
	if _, err := prove(f); err != nil {
		t.Fatal(err)
	}
}

// Each fault, on one run inside the counted window.
func TestAForgedEditedOrMissingRecordFails(t *testing.T) {
	edit := func(change func(*Report)) func(*fakeRun) {
		return func(run *fakeRun) {
			r := goodReport(t, run.run.HeadSHA, "linux")
			change(&r)
			run.reports["ubuntu-latest"] = [][]byte{encode(t, r)}
		}
	}
	raw := func(data string) func(*fakeRun) {
		return func(run *fakeRun) { run.reports["ubuntu-latest"] = [][]byte{[]byte(data)} }
	}
	leg := func(change func(*Leg)) func(*fakeRun) {
		return func(run *fakeRun) { change(&run.legs[0]) }
	}
	for name, c := range map[string]struct {
		plant func(*fakeRun)
		want  string
	}{
		"no report":         {func(run *fakeRun) { delete(run.reports, "ubuntu-latest") }, "kept no report"},
		"not JSON":          {raw("{"), "does not parse"},
		"empty object":      {raw("{}"), "not a kiln-pilot-gate-report/1"},
		"two documents":     {func(r *fakeRun) { r.reports["ubuntu-latest"][0] = append(r.reports["ubuntu-latest"][0], '{', '}') }, "data follows"},
		"another commit":    {edit(func(r *Report) { r.Head = headID }), "this run's commit"},
		"no base":           {edit(func(r *Report) { r.Base = "" }), "this run's commit"},
		"another OS":        {edit(func(r *Report) { r.OS = "windows" }), "operating system"},
		"bootstrap":         {edit(func(r *Report) { r.Bootstrap = true }), "not built from base"},
		"did not pass":      {edit(func(r *Report) { r.Passed = false }), "did not pass"},
		"shadow":            {edit(func(r *Report) { r.Packages[0].State = Shadow }), "not native"},
		"retired":           {edit(func(r *Report) { r.Packages[0].State = Retired }), "not native"},
		"Kiln failed":       {edit(func(r *Report) { r.Packages[0].Kiln.Passed = false }), "Kiln did not pass"},
		"no Kiln":           {edit(func(r *Report) { r.Packages[0].Kiln = nil }), "Kiln did not pass"},
		"no comparison":     {edit(func(r *Report) { r.Packages[0].Comparison.Ran = false }), "no comparison"},
		"findings null":     {edit(func(r *Report) { r.Packages[0].Comparison.Findings = nil }), "no comparison"},
		"package absent":    {edit(func(r *Report) { r.Packages = nil }), "exactly once"},
		"package twice":     {edit(func(r *Report) { r.Packages = append(r.Packages, r.Packages[0]) }), "exactly once"},
		"job failed":        {leg(func(l *Leg) { l.Conclusion = "failure" }), "conclusion is failure"},
		"job cancelled":     {leg(func(l *Leg) { l.Conclusion = "cancelled" }), "conclusion is cancelled"},
		"success, no gate":  {leg(func(l *Leg) { l.GateRan = false }), "without running the gate"},
		"a second attempt":  {func(r *fakeRun) { l := r.legs[0]; l.Started += 60; r.legs = append(r.legs, l) }, "more than one attempt"},
		"second bad report": {func(r *fakeRun) { r.reports["ubuntu-latest"] = append(r.reports["ubuntu-latest"], []byte("x")) }, "does not parse"},
	} {
		t.Run(name, func(t *testing.T) {
			f := record(t, 60, 10*time.Hour)
			c.plant(f.runs[2])
			mustRefuse(t, f, c.want)
		})
	}
}

// What compared nothing neither counts nor breaks the count; a job listed
// twice unchanged is one attempt; the commit under judgement is left out.
func TestRunsThatAreNotComparisons(t *testing.T) {
	f := record(t, 60, 10*time.Hour)
	f.runs[0].legs = nil
	f.runs[2].legs[0] = Leg{Host: "ubuntu-latest", Conclusion: "cancelled"}
	f.runs[4].legs[0] = Leg{Host: "ubuntu-latest", Conclusion: "skipped"}
	f.runs[10].legs[0] = Leg{Host: "ubuntu-latest", Conclusion: "failure", Steps: true}
	f.runs[6].legs = append(f.runs[6].legs, f.runs[6].legs[0])
	f.runs[8].run.HeadSHA = headID
	f.runs[8].reports = nil
	if _, err := prove(f); err != nil {
		t.Fatal(err)
	}
}

func TestAStaleHistoryFails(t *testing.T) {
	f := record(t, 60, 10*time.Hour)
	for _, r := range f.runs {
		r.run.Created -= MaxAge
	}
	mustRefuse(t, f, "older than")
}

func TestOneHostMissingFails(t *testing.T) {
	f := record(t, 60, 10*time.Hour)
	for _, r := range f.runs {
		if len(r.legs) == 3 {
			r.legs = r.legs[:2]
		}
	}
	mustRefuse(t, f, "macos-latest: 0 clean")
}

func TestAnUnreadableHistoryFails(t *testing.T) {
	for _, method := range []string{"runs", "legs", "reports", "ancestor"} {
		f := record(t, 60, 10*time.Hour)
		f.fail = method
		mustRefuse(t, f, "boom")
	}
	mustRefuse(t, nil, "no history")
	mustRefuse(t, &fakeHistory{page: 7}, "end before")
	f := record(t, 60, 10*time.Hour)
	f.runs[10].run.Created = historyNow
	mustRefuse(t, f, "out of order")
	// A service that repeats one page is not read for ever.
	mustRefuse(t, &repeating{record(t, 3, time.Hour)}, "does not end")
	if _, err := Prove(context.Background(), record(t, 40, 10*time.Hour), historyPackage, headID, baseID, 0); err == nil {
		t.Fatal("no clock")
	}
}

type repeating struct{ *fakeHistory }

func (r *repeating) Runs(ctx context.Context, event string, _ int) ([]HistoryRun, error) {
	return r.fakeHistory.Runs(ctx, event, 1)
}

// The validator: with a Retirement the answer is its answer; without one, or
// with a change to .github, no.
func TestTheRetirementMoveNeedsTheHistory(t *testing.T) {
	head := asCommitted(t)
	head.edit(t, markerAt, `"state":"native"`, `"state":"retired"`)
	delete(head, lz77+"/BUILD")
	shard(t, head, map[string]any{"key": "@file:BUILD", "previous": state(t, head).Heads["@file:BUILD"], "value": nil})
	run := func(retirement func(string) error, changed ...string) string {
		in := input(head, asCommitted(t), changed...)
		in.Retirement = retirement
		v, err := Validate(in)
		if err != nil {
			t.Fatal(err)
		}
		return codes(v.Failures)
	}
	yes := func(string) error { return nil }
	if got := run(yes); got != "" {
		t.Fatal(got)
	}
	if got := run(DeferToHistoryJob(head)); got != "" {
		t.Fatal(got)
	}
	if got := run(nil); got != "retire-unproven" {
		t.Fatal(got)
	}
	if got := run(func(string) error { return errors.New("19 runs") }); got != "retire-unproven" {
		t.Fatal(got)
	}
	for _, f := range []string{ciWorkflow, ".GitHub/workflows/x.yml"} {
		if got := run(yes, f); got != "retire-with-workflow-change" {
			t.Fatal(got)
		}
	}
}

func TestRetirements(t *testing.T) {
	retiring := asCommitted(t)
	retiring.edit(t, markerAt, `"state":"native"`, `"state":"retired"`)
	asked := 0
	check := func(head, base tree, answer error) ([]string, string) {
		in := input(head, base)
		in.Retirement = func(string) error { asked++; return answer }
		moving, v, err := Retirements(in)
		if err != nil {
			t.Fatal(err)
		}
		return moving, codes(v.Failures)
	}
	if moving, got := check(asCommitted(t), asCommitted(t), errors.New("no")); len(moving) != 0 || got != "" || asked != 0 {
		t.Fatal(moving, got, asked)
	}
	if moving, got := check(retiring, asCommitted(t), nil); len(moving) != 1 || got != "" || asked != 1 {
		t.Fatal(moving, got, asked)
	}
	if _, got := check(retiring, asCommitted(t), errors.New("no")); got != "retire-unproven" {
		t.Fatal(got)
	}
	// shadow to retired never reaches the history.
	asked = 0
	if _, got := check(retiring, repository(t), nil); got != "state-jump" || asked != 0 {
		t.Fatal(got, asked)
	}
	if moving, _ := check(retiring, retiring, errors.New("no")); len(moving) != 0 {
		t.Fatal(moving)
	}
	broken := asCommitted(t)
	broken[markerAt] = "{"
	if _, _, err := Retirements(input(broken, asCommitted(t))); err == nil {
		t.Fatal("an unreadable marker passed")
	}
}

// Rule 6 for the history job.
func TestHistoryJobWiring(t *testing.T) {
	good := repository(t)[ciWorkflow]
	if wrong := checkHistoryWiring(jobBlocks(good)); len(wrong) != 0 {
		t.Fatal(wrong)
	}
	for name, edit := range map[string][2]string{
		"the job removed":     {"\n  kiln-history:\n", "\n  kiln-history-old:\n"},
		"an if":               {"    name: kiln-pilot-history\n", "    name: kiln-pilot-history\n    if: false\n"},
		"continue on error":   {"    name: kiln-pilot-history\n", "    name: kiln-pilot-history\n    continue-on-error: true\n"},
		"its own env":         {"    name: kiln-pilot-history\n", "    name: kiln-pilot-history\n    env:\n      BASH_ENV: x\n"},
		"another workflow":    {"uses: ./.github/workflows/kiln-history.yml", "uses: ./.github/workflows/other.yml"},
		"more permission":     {"      actions: read\n    uses:", "      actions: write\n    uses:"},
		"removed from needs":  {"kiln-pilot, kiln-history, ", "kiln-pilot, "},
		"skipped accepted":    {"            success) ;;\n            *) echo \"::error::kiln-pilot-history", "            success|skipped) ;;\n            *) echo \"::error::kiln-pilot-history"},
		"result not read":     {"needs['kiln-history'].result", "needs['kiln-pilot'].result"},
		"result overwritten":  {"          echo \"kiln_history=", "          KILN_HISTORY_RESULT=success\n          echo \"kiln_history="},
		"the case taken away": {`case "$KILN_HISTORY_RESULT" in`, `case "success" in`},
	} {
		head := repository(t)
		head.edit(t, ciWorkflow, edit[0], edit[1])
		if v := validate(t, head, repository(t), ciWorkflow); !strings.Contains(codes(v.Failures), "job-wiring") {
			t.Error(name, v.Failures)
		}
		if err := DeferToHistoryJob(head)(historyPackage); err == nil {
			t.Error(name, "a retirement would be deferred to it")
		}
	}
	if err := DeferToHistoryJob(tree{})(historyPackage); err == nil {
		t.Error("no ci.yml")
	}
}

// What the check accepts is what the gate really writes: a report of [Run] on
// a native package, encoded as the command encodes it.
func TestAReportTheGateWritesIsReadAsClean(t *testing.T) {
	r := run(t, config(t, asCommitted(t), asCommitted(t)))
	data, err := json.MarshalIndent(r, "", "  ")
	if err != nil {
		t.Fatal(err)
	}
	if err := cleanReport(data, HistoryRun{HeadSHA: r.Head}, historyPackage, r.OS); err != nil {
		t.Fatal(err, string(data))
	}
}

// Clean runs of commits main never had are not counted, however many there
// are: they cannot stand in for main's, nor push its findings out of reach.
func TestRunsOfCommitsNotOnMainAreNotEvidence(t *testing.T) {
	// The newest 40 runs are forged; main's own, older, hold a finding.
	f := record(t, 80, time.Hour)
	f.off = map[string]bool{}
	for _, r := range f.runs[:40] {
		f.off[r.run.HeadSHA] = true
	}
	found := goodReport(t, f.runs[42].run.HeadSHA, "linux")
	found.Packages[0].Comparison.Findings = []string{"a difference"}
	f.runs[42].reports["ubuntu-latest"] = [][]byte{encode(t, found)}
	mustRefuse(t, f, "unresolved finding")

	// Without the finding, main's runs alone decide: they span too little.
	f = record(t, 80, time.Hour)
	f.off = map[string]bool{}
	for _, r := range f.runs[:40] {
		f.off[r.run.HeadSHA] = true
	}
	mustRefuse(t, f, "end before")

	// Nothing on main at all.
	f = record(t, 60, 10*time.Hour)
	f.off = map[string]bool{}
	for _, r := range f.runs {
		f.off[r.run.HeadSHA] = true
	}
	mustRefuse(t, f, "ubuntu-latest: 0 clean comparisons")

	// An unclean run stops the count even from a commit that is not on main.
	f = record(t, 60, 10*time.Hour)
	f.off = map[string]bool{f.runs[2].run.HeadSHA: true}
	delete(f.runs[2].reports, "ubuntu-latest")
	mustRefuse(t, f, "kept no report")
}

func TestEachCommitIsAskedAboutOnce(t *testing.T) {
	f := record(t, 40, 10*time.Hour)
	f.asked = map[string]int{}
	if _, err := prove(f); err != nil {
		t.Fatal(err)
	}
	if len(f.asked) == 0 {
		t.Fatal("nothing was asked")
	}
	for sha, n := range f.asked {
		if n != 1 {
			t.Fatal(sha, n)
		}
	}
	if _, err := Prove(context.Background(), f, historyPackage, headID, "main", historyNow); err == nil {
		t.Fatal("a base that is not a commit id")
	}
}

// A job that is neither skipped nor cancelled and lists no steps may have run
// the gate: unclean.
func TestAJobWithoutStepDataFails(t *testing.T) {
	for _, conclusion := range []string{"failure", "timed_out", "success", ""} {
		f := record(t, 60, 10*time.Hour)
		f.runs[2].legs[0] = Leg{Host: "ubuntu-latest", Conclusion: conclusion}
		mustRefuse(t, f, "lists no steps")
	}
	for _, conclusion := range []string{"skipped", "cancelled"} {
		f := record(t, 60, 10*time.Hour)
		f.runs[2].legs[0] = Leg{Host: "ubuntu-latest", Conclusion: conclusion}
		if _, err := prove(f); err != nil {
			t.Fatal(conclusion, err)
		}
	}
}

// Rule 6 for the called workflow, and why it is a file of its own.
func TestHistoryWorkflowIsFixed(t *testing.T) {
	for name, edit := range map[string][2]string{
		"a top-level env":      {"\npermissions:\n", "\nenv:\n  BASH_ENV: head/x\n\npermissions:\n"},
		"other defaults":       {"        shell: bash\n", "        shell: bash\n        working-directory: head\n"},
		"built from head":      {`source="$GITHUB_WORKSPACE/base/`, `source="$GITHUB_WORKSPACE/head/`},
		"a relative path":      {`--head "$GITHUB_WORKSPACE/head"`, `--head head`},
		"not run":              {`"$RUNNER_TEMP/kiln-history/kiln" pilot history`, `echo pilot history`},
		"more permission":      {"      actions: read\n    defaults:", "      actions: write\n    defaults:"},
		"an expression hidden": {"          cd \"$source\"\n", "          # ${{ github.event.pull_request.title }}\n          cd \"$source\"\n"},
		"an if":                {"  prove:\n", "  prove:\n    if: false\n"},
	} {
		head := repository(t)
		head.edit(t, historyWorkflow, edit[0], edit[1])
		if v := validate(t, head, repository(t), historyWorkflow); !strings.Contains(codes(v.Failures), "job-wiring") {
			t.Error(name, v.Failures)
		}
		if err := DeferToHistoryJob(head)(historyPackage); err == nil {
			t.Error(name, "a retirement would be deferred to it")
		}
	}
	head := repository(t)
	head[historyWorkflow] = strings.ReplaceAll(head[historyWorkflow], "\n", "\r\n")
	if wrong := checkHistoryFile(head); len(wrong) != 0 {
		t.Error("line endings are not a change", wrong)
	}
	delete(head, historyWorkflow)
	if v := validate(t, head, repository(t), historyWorkflow); !strings.Contains(codes(v.Failures), "gate-removed") {
		t.Error(v.Failures)
	}
	if err := DeferToHistoryJob(head)(historyPackage); err == nil {
		t.Error("no workflow")
	}
}
