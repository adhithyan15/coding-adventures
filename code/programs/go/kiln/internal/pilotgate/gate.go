package pilotgate

// `kiln pilot gate`: the CI job's one decision (KILN22 sections 5 and 9).

import (
	"context"
	"regexp"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
)

// ReportSchema names the gate's report.
const ReportSchema = "kiln-pilot-gate-report/1"

// Pilot runs one package's declared actions on a tree, with Kiln.  Nothing is
// skipped in this slice.  prior is base's copy of the package's contract, by
// repository path, and empty if base has none.
type Pilot func(ctx context.Context, pkg string, files Tree, prior map[string][]byte) (pilot.Report, error)

// Judge says where the running gate came from, as its adapter found it.
type Judge struct {
	// Base is the commit the workflow says the judge was built from.
	Base string
	// BuiltFrom is the commit stamped into the running binary.
	BuiltFrom string
	// BaseCheckout is the commit of the base tree, and Head and HeadParent
	// those of the head tree and of its first parent.
	BaseCheckout, Head, HeadParent string
	// Bootstrap says base has no gate to build, so this one was built from
	// head (section 9.1, once).
	Bootstrap bool
}

var commitID = regexp.MustCompile(`^[0-9a-f]{40}$`)

// Check holds the running program to section 5.1: the judge is built from the
// first parent of the commit under test.
func (j Judge) Check(base Tree) []kp.Failure {
	var v Validation
	if !commitID.MatchString(j.Base) || !commitID.MatchString(j.Head) {
		v.fail("judge-not-from-base", "the commit ids are not full commit ids")
		return v.Failures
	}
	if j.HeadParent != j.Base {
		v.fail("judge-not-from-base", "the base commit is not the first parent of the commit under test")
	}
	if j.BaseCheckout != j.Base {
		v.fail("judge-not-from-base", "the base tree is not at the base commit")
	}
	want := j.Base
	if j.Bootstrap {
		want = j.Head
		tracked, err := base.Files("", nil)
		if err != nil {
			v.fail("judge-not-from-base", "the base tree cannot be listed")
		}
		for _, f := range tracked {
			if f == gateSources[0] {
				v.fail("judge-not-from-base", "base has a gate, so the judge is built from it and not from head")
			}
		}
	}
	if j.BuiltFrom != want {
		v.fail("judge-not-from-base", "this program was not built from "+want)
	}
	return v.Failures
}

// Config is everything the gate needs.  Every service is injected.
type Config struct {
	Input
	Judge Judge
	// OS is the host's operating system, as the runtime names it.
	OS    string
	Pilot Pilot
	Older Older
}

// PackageReport is one package's part of the report.
type PackageReport struct {
	PackagePlan
	Kiln       *pilot.Report `json:"kiln"`
	Comparison Comparison    `json:"comparison"`
}

// Report is kiln-pilot-gate-report/1.  Passed is true only if nothing in
// Failures and every package's actions passed.
type Report struct {
	Schema        string          `json:"schema"`
	Base          string          `json:"base_commit"`
	Head          string          `json:"head_commit"`
	Bootstrap     bool            `json:"bootstrap"`
	OS            string          `json:"os"`
	Passed        bool            `json:"passed"`
	EngineChanged bool            `json:"engine_changed"`
	Failures      []kp.Failure    `json:"failures"`
	Packages      []PackageReport `json:"packages"`
}

// Run is the gate.  An error means it could not reach a verdict, which is a
// failure like any other.
func Run(ctx context.Context, c Config) (Report, error) {
	r := Report{Schema: ReportSchema, Base: c.Judge.Base, Head: c.Judge.Head, Bootstrap: c.Judge.Bootstrap,
		OS: c.OS, Failures: []kp.Failure{}, Packages: []PackageReport{}}
	r.Failures = append(r.Failures, c.Judge.Check(c.Base)...)
	if len(r.Failures) > 0 {
		return r, nil
	}
	v, err := Validate(c.Input)
	if err != nil {
		return r, err
	}
	r.EngineChanged = v.EngineChanged
	r.Failures = append(r.Failures, v.Failures...)
	for _, p := range v.Packages {
		r.Packages = append(r.Packages, PackageReport{PackagePlan: p, Comparison: Comparison{Findings: []string{}}})
	}
	if len(r.Failures) > 0 {
		return r, nil
	}
	if len(r.Packages) == 0 {
		r.Failures = append(r.Failures, kp.Failure{Code: "no-package-planned", Detail: "the pilot would check nothing"})
		return r, nil
	}
	files := Overlay{Head: c.Head, Base: c.Base, Prefixes: JudgeSources(c.Packs)}
	// Every Kiln verdict first.  Only then does any BUILD line run.
	for i := range r.Packages {
		p := &r.Packages[i]
		report, err := c.Pilot(ctx, p.Name, files, basePrior(c.Base, p.Name))
		if err != nil {
			r.Failures = append(r.Failures, kp.Failure{Code: "kiln-run", Detail: p.Name + ": " + err.Error()})
			continue
		}
		p.Kiln = &report
		r.Failures = append(r.Failures, judgeReport(p.PackagePlan, report)...)
	}
	for i := range r.Packages {
		p := &r.Packages[i]
		if p.Kiln == nil || (p.State != Shadow && p.State != Native) {
			continue
		}
		p.Comparison = comparePackage(ctx, c, p.Name, *p.Kiln)
		// A finding blocks a move past shadow (section 8.1).
		if p.State != p.PreviousState && rank[p.State] > rank[Shadow] && len(p.Comparison.Findings) > 0 {
			r.Failures = append(r.Failures, kp.Failure{Code: "findings-block-state-change",
				Detail: p.Name + " cannot move to " + p.State + " while Kiln and BUILD differ"})
		}
	}
	r.Passed = len(r.Failures) == 0
	return r, nil
}

// judgeReport is section 9's rule for one package's report: something ran a
// test, and every required action is listed as passed.  Any other status,
// "skipped" included, is a failure: this slice skips nothing.
func judgeReport(p PackagePlan, r pilot.Report) []kp.Failure {
	var v Validation
	if r.Schema != pilot.ReportSchema || r.Package != p.Name {
		v.fail("report-invalid", p.Name+": not a report for this package")
		return v.Failures
	}
	if !r.Passed {
		v.fail("kiln-failed", p.Name+": Kiln did not pass")
	}
	for _, f := range r.Failures {
		v.fail(f.Code, p.Name+": "+f.Detail)
	}
	status := map[string]string{}
	tests := 0
	for _, a := range r.Actions {
		status[a.Name] = a.Status
		if a.Status != pilot.Passed {
			v.fail("action-not-passed", p.Name+": "+a.Name+" is "+a.Status)
			continue
		}
		tests += len(a.Tests)
	}
	for _, a := range p.Required {
		if status[a] != pilot.Passed {
			v.fail("required-action-not-passed", p.Name+": "+a+" did not run and pass")
		}
	}
	if tests == 0 {
		v.fail("no-test-ran", p.Name+": no test passed")
	}
	return v.Failures
}
