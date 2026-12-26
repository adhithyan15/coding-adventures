package pilot

import (
	"context"
	"errors"
	"strconv"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

const logTail = 16 << 10

// networkNotEnforced is the only answer until actions run sandboxed.
const networkNotEnforced = "not-enforced"

// ReportSchema names the report format.
const ReportSchema = "kiln-pilot-report/1"

// Config is everything a run needs.  Every service is injected.
type Config struct {
	Package string // "<language>/<name>"
	Packs   []kp.Pack
	Entries HostEntryList
	Texts   HostTextRead
	Trees   Trees
	Runner  Runner
	Report  HostReport
	// Getenv reads the host environment, for the few variables passed through.
	Getenv func(string) string
	// OS is the host's operating system, as the runtime names it.
	OS string
	// Files says where the tracked files came from: "git" or "folder".
	Files string
	// PriorContracts are earlier copies of contract files, by repository path.
	// An action that declares one of those paths is handed the copy for its
	// judge (kp.Action.PriorContracts); nothing stages or runs it.
	PriorContracts map[string][]byte
}

// Status of one action.
const (
	Passed = "passed"
	Failed = "failed"
	NotRun = "not-run"
)

// ActionReport is the outcome of one action.
type ActionReport struct {
	Name     string        `json:"name"`
	Rule     string        `json:"rule"`
	Status   string        `json:"status"`
	Failures []kp.Failure  `json:"failures"`
	Tests    []kp.Test     `json:"tests"`
	Coverage []kp.Coverage `json:"coverage"`
	// Inputs are the SHA-256 of the staged bytes, which is what ran.
	Inputs map[string]string `json:"inputs"`
	// Outputs are the SHA-256 of the files a compile action (one with no
	// tests) made, by repository path, for comparing with the older build.
	Outputs map[string]string `json:"outputs,omitempty"`
}

// Report is kiln-pilot-report/1.  Passed is true only if every action passed.
type Report struct {
	Schema  string `json:"schema"`
	Package string `json:"package"`
	// Files is "git" (tracked files) or "folder" (everything in it).
	Files string `json:"files"`
	// NetworkIsolation says what keeps an action off the network.
	NetworkIsolation string            `json:"network_isolation"`
	Pack             string            `json:"pack"`
	Passed           bool              `json:"passed"`
	Tools            map[string]string `json:"tools"`
	ToolRoots        []string          `json:"tool_roots"`
	// Failures are about the package as a whole, before any action.
	Failures []kp.Failure   `json:"failures"`
	Actions  []ActionReport `json:"actions"`
}

// Run plans, runs and judges a package.  An error means the run could not be
// carried out; a report with Passed false means it was and something failed.
// Both must be treated as failure.
func Run(ctx context.Context, c Config) (Report, error) {
	p, err := plan(c)
	if err != nil {
		return Report{}, err
	}
	report := Report{Schema: ReportSchema, Package: c.Package, Pack: p.packName, Passed: true,
		Files: c.Files, NetworkIsolation: networkNotEnforced}
	_ = c.Report.Info("network isolation is not enforced in this slice: any action could reach the network")
	if len(p.unaccounted) > 0 {
		report.Passed, report.Failures = false, p.unaccounted
		for _, f := range p.unaccounted {
			_ = c.Report.Problem("FAIL " + f.Code + ": " + f.Detail)
		}
		return report, nil
	}
	t, err := probeTools(ctx, c, p.fragment)
	if err != nil {
		return Report{}, err
	}
	report.Tools, report.ToolRoots = t.versions, t.roots
	done := map[string]stagedRun{}
	status := map[string]string{}
	for _, name := range p.order {
		a := p.actions[name]
		a.PriorContracts = priorContracts(c.PriorContracts, p.dir, a.Inputs)
		ar := ActionReport{Name: name, Rule: a.Rule, Status: NotRun}
		ready := true
		for _, u := range a.Uses {
			if status[u] != Passed {
				ready = false
				ar.Failures = append(ar.Failures, kp.Failure{Code: "dependency-not-passed", Detail: u + " did not pass"})
			}
		}
		if ready {
			run, err := runAction(ctx, c, p, t, a, done)
			if err != nil {
				return Report{}, errors.New("action " + name + ": " + err.Error())
			}
			done[name] = run
			ar.Inputs = run.inputs
			ar.Failures, ar.Tests, ar.Coverage = run.verdict.Failures, run.verdict.Tests, run.verdict.Coverage
			if a.Kind == kp.Exec && len(a.Tests) == 0 {
				ar.Outputs = map[string]string{}
				for _, o := range run.outputs {
					ar.Outputs[o] = run.after[o].Sum
				}
			}
			ar.Status = Failed
			if run.verdict.Passed && len(run.verdict.Failures) == 0 {
				ar.Status = Passed
			}
			tell(c.Report, ar, run.steps)
		} else {
			_ = c.Report.Problem("action " + name + ": not run")
		}
		status[name] = ar.Status
		report.Passed = report.Passed && ar.Status == Passed
		report.Actions = append(report.Actions, ar)
	}
	return report, nil
}

// tell reports one action: its counts and coverage, and on failure why, with
// the end of what the last step printed.  A line that cannot be written is
// dropped: the verdict is a value and never travels through the report.
func tell(r HostReport, a ActionReport, steps []Output) {
	_ = r.Info("action " + a.Name + ": " + a.Status + " (" + strconv.Itoa(len(a.Tests)) + " tests)")
	for _, c := range a.Coverage {
		_ = r.Info("  coverage " + c.File + ": line " + percent(c.Line) + " branch " + percent(c.Branch) +
			" range " + percent(c.Range))
	}
	if a.Status == Passed {
		return
	}
	for _, f := range a.Failures {
		_ = r.Problem("  FAIL " + f.Code + ": " + f.Detail)
	}
	if len(steps) == 0 {
		return
	}
	last := steps[len(steps)-1]
	for _, out := range [][]byte{last.Stdout, last.Stderr} {
		if len(out) > logTail {
			out = out[len(out)-logTail:]
		}
		for _, line := range strings.Split(strings.TrimRight(string(out), "\n"), "\n") {
			_ = r.Problem("  | " + line)
		}
	}
}

func percent(hundredths int) string {
	frac := strconv.Itoa(hundredths % 100)
	if len(frac) == 1 {
		frac = "0" + frac
	}
	return strconv.Itoa(hundredths/100) + "." + frac
}

// priorContracts picks the earlier copies an action's inputs name, keyed as the
// action spells them.
func priorContracts(prior map[string][]byte, dir string, inputs []string) map[string][]byte {
	var out map[string][]byte
	for _, in := range inputs {
		full, err := within(dir, in)
		if data, ok := prior[full]; err == nil && ok {
			if out == nil {
				out = map[string][]byte{}
			}
			out[in] = data
		}
	}
	return out
}
