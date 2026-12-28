package pilotgate

// `kiln pilot validate` (KILN22 section 8.2): what a change may do to the
// pilot, decided by a base-built program from both trees, before any of the
// change's code runs.
//
//	rule  what fails
//	  1   a marker that does not parse, in either tree
//	  2   (nothing: the packages to run are the union of both trees' markers)
//	  3   a state moving more than one step; a marker removed from a state
//	      other than shadow, or together with changes to its package; a move
//	      to retired, which nothing can yet prove safe (see [retireRule])
//	  4   retired with a BUILD file; any other state without one
//	  5   a marker whose directory cannot be planned
//	  6   ci.yml not wiring the pilot's job into "CI gate"
//	  7   a test file that no test action runs
//	  8   a required action, its rule or one of its test names dropped without
//	      saying so
//	  9   a block of the package's contract, as base or head states it, that no
//	      declared test stands for, or an error code base states and head's
//	      copy does not
//	 10   an evidence floor lowered or dropped, or a marker with one removed
//	 11   the property or fuzz action removed, fewer property tests or fuzz
//	      targets, or one of them moved elsewhere by name
//	 12   the marker of a package with such an action removed

import (
	"errors"
	"path"
	"sort"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
)

// The gate's own source: a change may not remove it, or the one-time bootstrap
// of section 9.1 would apply again.
var gateSources = []string{"code/programs/go/kiln/pilotgatecmd.go",
	"code/programs/go/kiln/internal/pilotgate/gate.go", gateWorkflow}

const (
	kilnModuleDir = "code/programs/go/kiln"
	maxWorkflow   = 4 << 20
)

// Input is what validation reads.
type Input struct {
	Head, Base Tree
	Packs      []kp.Pack
	// Changed are the paths that differ between base and head.
	Changed []string
}

// PackagePlan is one package the gate must run.
type PackagePlan struct {
	Name          string `json:"package"`
	State         string `json:"state"`
	PreviousState string `json:"previous_state"`
	// Required is the union of both markers' required actions, less the ones
	// the head marker removes.
	Required       []string `json:"required_actions"`
	RemovedActions []string `json:"removed_actions"`
	// RemovedTests are the base test names the head drops, by action.
	RemovedTests map[string][]string `json:"removed_tests"`
	// StaleRetired are the head marker's retired names that no declared test
	// has any more.  Information, not a failure: the entry can be deleted.
	StaleRetired []string `json:"stale_retired_tests,omitempty"`
}

// Validation is the outcome.
type Validation struct {
	Packages []PackagePlan `json:"packages"`
	Failures []kp.Failure  `json:"failures"`
	// EngineChanged says the change touches a gate path, so the engine's own
	// tests run too (section 5.1).
	EngineChanged bool `json:"engine_changed"`
}

func (v *Validation) fail(code, detail string) {
	v.Failures = append(v.Failures, kp.Failure{Code: code, Detail: detail})
}

// JudgeSources are the prefixes the packs say belong to the judge.
func JudgeSources(packs []kp.Pack) []string {
	var out []string
	for _, p := range packs {
		out = append(out, p.Describe().JudgeSources...)
	}
	return out
}

// Validate applies the rules.  An error means a tree could not be read; a
// Validation with failures means the change is refused.  Both must be treated
// as failure.
func Validate(in Input) (Validation, error) {
	var v Validation
	headFiles, err := in.Head.Files("", nil)
	if err != nil {
		return v, err
	}
	baseFiles, err := in.Base.Files("", nil)
	if err != nil {
		return v, err
	}
	v.EngineChanged = engineChanged(in)

	head, err := markers(in.Head, headFiles)
	if err != nil {
		v.fail("marker-invalid", "head: "+err.Error())
		return v, nil
	}
	base, err := markers(in.Base, baseFiles)
	if err != nil {
		v.fail("marker-invalid", "base: "+err.Error())
		return v, nil
	}
	names := map[string]bool{}
	for n := range head {
		names[n] = true
	}
	for n := range base {
		names[n] = true
	}
	if len(names) == 0 {
		v.fail("no-package-planned", "neither tree marks any package; the pilot would check nothing")
		return v, nil
	}
	if len(head) > 0 {
		text, err := read(in.Head, ciWorkflow, maxWorkflow)
		if err != nil {
			v.fail("job-wiring", ciWorkflow+" cannot be read")
		} else {
			for _, w := range checkWorkflow(string(text)) {
				v.fail("job-wiring", w)
			}
		}
	}
	present := map[string]bool{}
	for _, f := range headFiles {
		present[f] = true
	}
	for _, f := range gateSources {
		if !present[f] {
			v.fail("gate-removed", f+" is part of the gate and is missing")
		}
	}

	for _, alias := range judgeAliases(headFiles, JudgeSources(in.Packs)) {
		v.fail("judge-path-alias", alias+" is another spelling of a path of the judge; some file systems would make them one")
	}
	for _, name := range sortedKeys(names) {
		contract := contractPath(path.Join("code/packages", name))
		for _, alias := range contractAliases(headFiles, contract) {
			v.fail("judge-path-alias", alias+" is another spelling of "+name+"'s contract path; some file systems would make them one")
		}
	}
	overlay := Overlay{Head: in.Head, Base: in.Base, Prefixes: JudgeSources(in.Packs)}
	for _, name := range sortedKeys(names) {
		h, inHead := head[name]
		b, inBase := base[name]
		p := PackagePlan{Name: name, State: Legacy, PreviousState: Legacy, RemovedTests: map[string][]string{}}
		effective := b
		if inBase {
			p.PreviousState = b.State
		}
		if inHead {
			p.State, effective = h.State, h
		}
		p.RemovedActions = union(h.RemovedActions, nil)
		for _, a := range union(b.RequiredActions, h.RequiredActions) {
			if !contains(h.RemovedActions, a) {
				p.Required = append(p.Required, a)
			}
		}
		dir := path.Join("code/packages", name)
		if step := rank[p.State] - rank[p.PreviousState]; step > 1 || step < -1 {
			v.fail("state-jump", name+" moves from "+p.PreviousState+" to "+p.State+"; a pull request moves one step")
		}
		if inBase && !inHead {
			for _, f := range in.Changed {
				if strings.HasPrefix(f, dir+"/") {
					v.fail("marker-removal-not-alone", name+": removing a marker is its own change, but "+f+" changed too")
					break
				}
			}
		}
		retireRule(&v, p)
		buildRule(&v, name, dir, effective.State, headFiles)
		if inBase {
			// A marker that head removes has no floors there, so a marker
			// with raised floors cannot be removed.
			floorRule(&v, name, b.Floors, h.Floors)
		}
		inspectPackage(&v, &p, in, overlay, inBase, h)
		v.Packages = append(v.Packages, p)
	}
	return v, nil
}

// retireRule refuses every move to retired.
//
// Section 8.1 allows that move only after 20 consecutive clean comparisons on
// each host over at least 7 days, checked by a job, `kiln-pilot-history`, that
// does not exist yet.  Without it the gate has no evidence either way, and a
// check that cannot run must not read as passed.  The change that adds the
// job replaces this rule with its verdict.  Because this binary is built from
// the base commit, that change has to merge before the one that retires a
// package.  A package already retired at base is not moving, and passes.
func retireRule(v *Validation, p PackagePlan) {
	if p.State == Retired && p.PreviousState != Retired {
		v.fail("retire-unproven", p.Name+" cannot move to retired: nothing here can show the clean comparisons section 8.1 requires")
	}
}

// floorRule is rule 10: an evidence floor a marker raised stays raised.  The
// run reads head's marker, and this is what makes that no lower than base's.
// A removed marker reads as all zero: removing and later re-adding it would
// otherwise reset the floors.
func floorRule(v *Validation, name string, base, head kp.Floors) {
	for _, f := range []struct {
		kind       string
		base, head int
	}{
		{"cases", base.Cases, head.Cases},
		{"iterations", base.Iterations, head.Iterations},
		{"accepted", base.Accepted, head.Accepted},
	} {
		if f.head < f.base {
			v.fail("evidence-floor-lowered", name+": the "+f.kind+" floor is lower than base's, or gone")
		}
	}
}

// buildRule is rule 4: the BUILD files go exactly when the package is retired.
func buildRule(v *Validation, name, dir, state string, tracked []string) {
	plain, any := false, ""
	for _, f := range tracked {
		rest, ok := strings.CutPrefix(f, dir+"/")
		if !ok || strings.Contains(rest, "/") || !strings.HasPrefix(rest, "BUILD") {
			continue
		}
		any = rest
		plain = plain || rest == "BUILD"
	}
	switch {
	case state == Retired && any != "":
		v.fail("retired-with-build", name+" is retired and still has "+any)
	case state != Retired && !plain:
		v.fail("build-missing", name+" is "+state+" and has no BUILD file")
	}
}

func inspect(packs []kp.Pack, tree Tree, name string) (pilot.Inspection, error) {
	return pilot.Inspect(pilot.Config{Package: name, Packs: packs, Entries: tree, Texts: tree})
}

// inspectPackage applies rules 5, 7 and 8, which need the declarations.
func inspectPackage(v *Validation, p *PackagePlan, in Input, overlay Tree, inBase bool, h Marker) {
	head, err := inspect(in.Packs, overlay, p.Name)
	if err != nil {
		v.fail("marker-stale", p.Name+": "+err.Error())
		return
	}
	for _, f := range head.Unaccounted {
		v.fail(f.Code, p.Name+": "+f.Detail)
	}
	testRules(v, p.Name, in.Packs, head)
	stagedRules(v, p.Name, JudgeSources(in.Packs), head)
	toolingRules(v, p.Name, in, overlay, head)
	var base pilot.Inspection
	if inBase {
		// Base is planned as base was: its own tooling, its own files.
		if base, err = inspect(in.Packs, in.Base, p.Name); err != nil {
			v.fail("marker-stale", p.Name+" at base: "+err.Error())
			return
		}
	}
	keptRules(v, p, base.Declared, head.Declared, h.RemovedActions)
	evidenceRules(v, p.Name, head, base)
	if inBase && p.State == Legacy {
		markerKept(v, p.Name, base)
	}
	p.StaleRetired = staleRetired(h.RetiredTests, head.Declared)
	contractRules(v, p.Name, in, head, base)
}

// staleRetired lists the retired names that no action declares as a test.
func staleRetired(retired []string, declared map[string]kp.Declared) []string {
	var out []string
	for _, name := range retired {
		used := false
		for _, d := range declared {
			used = used || contains(d.Tests, name)
		}
		if !used {
			out = append(out, name)
		}
	}
	return out
}

// keptRules is rule 8: what base required and tested is still required and
// tested, unless the change says otherwise by name.
func keptRules(v *Validation, p *PackagePlan, base, head map[string]kp.Declared, removedActions []string) {
	for _, action := range p.Required {
		now, declared := head[action]
		if !declared {
			v.fail("required-action-missing", p.Name+": "+action+" is required and not declared")
			continue
		}
		before, known := base[action]
		if known && before.Rule != now.Rule {
			v.fail("rule-changed", p.Name+": "+action+" was a "+before.Rule+" action and is now "+now.Rule)
		}
	}
	// Every test name base had is still run, or is listed as removed.  Naming
	// an action in removed_actions does not excuse its tests: each is listed
	// too, in any action, since a removed action has nowhere of its own.
	var listed []string
	for _, action := range sortedDeclared(head) {
		listed = union(listed, head[action].RemovedTests)
	}
	for _, action := range sortedDeclared(base) {
		removed := contains(removedActions, action)
		before := base[action]
		now := head[action]
		var dropped []string
		for _, test := range before.Tests {
			if contains(now.Tests, test) {
				continue
			}
			dropped = append(dropped, test)
			excused := now.RemovedTests
			if removed {
				excused = listed
			}
			if !contains(excused, test) {
				v.fail("test-removed", p.Name+": "+action+" no longer runs "+test+" and removed_tests does not list it")
			}
		}
		if len(dropped) > 0 {
			p.RemovedTests[action] = dropped
		}
		if !removed && len(before.Tests) > 0 && len(now.Tests) == 0 {
			v.fail("test-action-removed", p.Name+": "+action+" ran tests and no longer does")
		}
	}
}

// evidenceKeeper is a pack that holds some of its actions to evidence floors.
type evidenceKeeper interface {
	EvidenceRemoved(base, head map[string]kp.Declared) []string
}

// evidenceRules is rule 11: what carries an evidence floor is not removed
// (section 11, slice 4b).
func evidenceRules(v *Validation, name string, head, base pilot.Inspection) {
	if keeper, ok := base.Pack.(evidenceKeeper); ok {
		for _, lost := range keeper.EvidenceRemoved(base.Declared, head.Declared) {
			v.fail("evidence-removed", name+": "+lost)
		}
	}
}

// markerKept is rule 12: a marker is not removed from a package that carries
// evidence floors, with raised ones or not.  A marker added again later would
// have no base to keep to, so everything rules 10 and 11 hold could be left
// out on the way back.
func markerKept(v *Validation, name string, base pilot.Inspection) {
	// Against no declarations at all, everything base carries is "removed".
	if keeper, ok := base.Pack.(evidenceKeeper); ok && len(keeper.EvidenceRemoved(base.Declared, nil)) > 0 {
		v.fail("evidence-marker-removed", name+": the marker of a package with a property or fuzz action is not removed")
	}
}

// testRules is rule 7: a test file that is in the tree is run by some test
// action.  Which files are tests is for the pack to say.
func testRules(v *Validation, name string, packs []kp.Pack, got pilot.Inspection) {
	wired := map[string]bool{}
	for _, d := range got.Declared {
		if len(d.Tests) > 0 {
			for _, in := range d.Inputs {
				wired[path.Join(got.Dir, in)] = true
			}
		}
	}
	for _, f := range got.Tracked {
		rel, ours := strings.CutPrefix(f, got.Dir+"/")
		if !ours || wired[f] {
			continue
		}
		for _, p := range packs {
			d := p.Describe()
			if d.TestSuffix != "" && strings.HasPrefix(rel, d.TestPrefix) && strings.HasSuffix(rel, d.TestSuffix) {
				v.fail("unwired-test", name+": "+rel+" is a test that no test action runs")
				break
			}
		}
	}
}

// GatePaths are the prefixes whose change means the judge is changing
// (section 5.1): fixed directories, what the packs name, and every in-repo
// module in Kiln's module graph, read from its go.mod in both trees so that
// no hand list goes stale.
func GatePaths(in Input) ([]string, error) {
	out := []string{kilnModuleDir + "/", "code/packages/go/kiln-plugin/", "code/kiln/", ".github/",
		"code/specs/contracts/host-", "code/packages/go/host-"}
	out = append(out, JudgeSources(in.Packs)...)
	for _, p := range in.Packs {
		out = append(out, p.Describe().GatePaths...)
	}
	for _, t := range []Tree{in.Base, in.Head} {
		data, err := read(t, kilnModuleDir+"/go.mod", maxFile)
		if err != nil {
			return nil, err
		}
		found := 0
		for _, line := range strings.Split(string(data), "\n") {
			fields := strings.Fields(line)
			for i, f := range fields {
				if f == "=>" && i+1 < len(fields) && strings.HasPrefix(fields[i+1], ".") {
					out = append(out, path.Join(kilnModuleDir, fields[i+1])+"/")
					found++
				}
			}
		}
		if found == 0 {
			return nil, errors.New("Kiln's go.mod names no in-repo module, which cannot be right")
		}
	}
	return out, nil
}

// engineChanged errs on the side of running the engine's tests.
func engineChanged(in Input) bool {
	paths, err := GatePaths(in)
	if err != nil {
		return true
	}
	for _, f := range in.Changed {
		for _, p := range paths {
			if strings.HasPrefix(f, p) {
				return true
			}
		}
	}
	return false
}

func sortedKeys[V any](m map[string]V) []string {
	out := make([]string, 0, len(m))
	for k := range m {
		out = append(out, k)
	}
	sort.Strings(out)
	return out
}

func sortedDeclared(m map[string]kp.Declared) []string {
	out := make([]string, 0, len(m))
	for k := range m {
		out = append(out, k)
	}
	sort.Strings(out)
	return out
}
