package pilotgate

// The comparison of section 9: what the older BUILD file did against what Kiln
// did, on the same commit, in the same job.
//
//	compared            Kiln's side               the BUILD's side
//	overall result      every action passed       every line exited 0
//	test names          each action's tests       the runner's TAP report
//	coverage            per measured file         the coverage records
//	compiled files      compile actions' outputs  the files left on disk
//
// A difference is a finding: listed, not a failed build (KILN18 section 9.1).
// Whatever cannot be read is a finding too, never an agreement.

import (
	"context"
	"path"
	"sort"
	"strconv"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
)

// OlderOutcome is what running the BUILD lines did.
type OlderOutcome struct {
	Passed bool
	// Report and Coverage are the files the runner was asked to write, nil if
	// there are none.
	Report, Coverage []byte
	// Tail is the end of what a failed line printed, for the log.
	Tail string
}

// Older runs the lines of a BUILD file, in order, in a directory of the head
// checkout, stopping at the first failure.  env is given the paths of two
// files the adapter chooses, and returns what to add to the environment.
type Older interface {
	Run(ctx context.Context, dir string, lines []string, env func(reportFile, coverageFile string) []kp.Env) (OlderOutcome, error)
}

// Comparison is the outcome for one package.
type Comparison struct {
	Ran       bool     `json:"ran"`
	BuildFile string   `json:"build_file,omitempty"`
	Findings  []string `json:"findings"`
	// Tail is the end of a failed line's output, for the log only.
	Tail string `json:"-"`
}

const (
	maxFindings = 50
	maxBuild    = 64 << 10
)

// buildNames are the BUILD files a host takes, best first, as the build tool
// chooses them.
func buildNames(goos string) []string {
	switch goos {
	case "windows":
		return []string{"BUILD_windows", "BUILD"}
	case "darwin":
		return []string{"BUILD_mac", "BUILD_mac_and_linux", "BUILD"}
	}
	return []string{"BUILD_linux", "BUILD_mac_and_linux", "BUILD"}
}

func buildLines(text string) []string {
	var out []string
	for _, line := range strings.Split(strings.ReplaceAll(text, "\r\n", "\n"), "\n") {
		line = strings.TrimSpace(line)
		if line != "" && !strings.HasPrefix(line, "#") {
			out = append(out, line)
		}
	}
	return out
}

// comparePackage runs the BUILD lines of one package and compares.
func comparePackage(ctx context.Context, c Config, name string, report pilot.Report) Comparison {
	out := Comparison{Ran: true, Findings: []string{}}
	add := func(finding string) {
		if len(out.Findings) == maxFindings {
			finding = "more findings are not listed"
		}
		if len(out.Findings) <= maxFindings {
			out.Findings = append(out.Findings, name+": "+finding)
		}
	}
	var pack kp.Comparer
	for _, p := range c.Packs {
		if p.Describe().Name == report.Pack {
			pack, _ = p.(kp.Comparer)
		}
	}
	if pack == nil {
		add("the pack " + report.Pack + " cannot read the BUILD's results")
		return out
	}
	dir := path.Join("code/packages", name)
	var lines []string
	for _, f := range buildNames(c.OS) {
		data, err := read(c.Head, dir+"/"+f, maxBuild)
		if err == nil {
			out.BuildFile, lines = f, buildLines(string(data))
			break
		}
	}
	if len(lines) == 0 {
		add("there is no BUILD line to compare with")
		return out
	}
	older, err := c.Older.Run(ctx, dir, lines, pack.LegacyEnv)
	if err != nil {
		add("the BUILD could not be run: " + err.Error())
		return out
	}
	if older.Passed != report.Passed {
		add("overall: Kiln " + verdictWord(report.Passed) + ", " + out.BuildFile + " " + verdictWord(older.Passed))
	}
	if !older.Passed {
		out.Tail = older.Tail
	}
	tests, covered, err := pack.LegacyResults(older.Report, older.Coverage)
	if err != nil {
		add("the BUILD's results cannot be read: " + err.Error())
		return out
	}
	var kilnTests []kp.Test
	var kilnCoverage []kp.Coverage
	outputs := map[string]string{}
	for _, a := range report.Actions {
		kilnTests = append(kilnTests, a.Tests...)
		kilnCoverage = append(kilnCoverage, a.Coverage...)
		for file, sum := range a.Outputs {
			outputs[file] = sum
		}
	}
	compareTests(add, kilnTests, tests)
	compareCoverage(add, kilnCoverage, covered)
	compiled := make([]string, 0, len(outputs))
	for f := range outputs {
		compiled = append(compiled, f)
	}
	sort.Strings(compiled)
	for _, f := range compiled {
		switch got := digestOf(c.Head, f); {
		case got == "":
			add("compiled file " + f + ": the BUILD did not leave it")
		case got != outputs[f]:
			add("compiled file " + f + ": the bytes differ")
		}
	}
	return out
}

func verdictWord(passed bool) string {
	if passed {
		return "passed"
	}
	return "failed"
}

// results names each test's outcomes; a name may have run more than once.
func results(tests []kp.Test) map[string]string {
	by := map[string][]string{}
	for _, t := range tests {
		by[t.Name] = append(by[t.Name], verdictWord(t.Passed))
	}
	out := map[string]string{}
	for name, got := range by {
		sort.Strings(got)
		out[name] = strings.Join(got, ", ")
	}
	return out
}

func compareTests(add func(string), kiln, older []kp.Test) {
	k, o := results(kiln), results(older)
	names := map[string]bool{}
	for n := range k {
		names[n] = true
	}
	for n := range o {
		names[n] = true
	}
	for _, n := range sortedKeys(names) {
		a, b := k[n], o[n]
		if a == b {
			continue
		}
		if a == "" {
			a = "did not run it"
		}
		if b == "" {
			b = "did not run it"
		}
		add("test " + n + ": Kiln " + a + ", BUILD " + b)
	}
}

// compareCoverage looks at every file Kiln measured.  The BUILD may measure
// more (the re-export file, say), which Kiln does not score.
func compareCoverage(add func(string), kiln, older []kp.Coverage) {
	by := map[string]kp.Coverage{}
	for _, c := range older {
		by[c.File] = c
	}
	for _, k := range kiln {
		o, ok := by[k.File]
		switch {
		case !ok:
			add("coverage " + k.File + ": the BUILD did not measure it")
		case o.Line != k.Line || o.Branch != k.Branch:
			add("coverage " + k.File + ": line/branch in hundredths, Kiln " + pair(k) + ", BUILD " + pair(o))
		}
	}
}

func pair(c kp.Coverage) string { return itoa(c.Line) + "/" + itoa(c.Branch) }

func itoa(n int) string { return strconv.Itoa(n) }
