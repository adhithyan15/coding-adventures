package pilotgate

import (
	"encoding/json"
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
)

func validate(t *testing.T, head, base tree, changed ...string) Validation {
	t.Helper()
	v, err := Validate(input(head, base, changed...))
	if err != nil {
		t.Fatal(err)
	}
	return v
}

func refused(t *testing.T, v Validation, code, detail string) {
	t.Helper()
	for _, f := range v.Failures {
		if f.Code == code && strings.Contains(f.Detail, detail) {
			return
		}
	}
	t.Errorf("wanted %s (%s), got %v", code, detail, v.Failures)
}

func TestTheRepositoryValidates(t *testing.T) {
	v := validate(t, asCommitted(t), asCommitted(t))
	if len(v.Failures) != 0 || len(v.Packages) != 1 {
		t.Fatalf("%+v", v)
	}
	p := v.Packages[0]
	if p.Name != "typescript/lz77" || p.State != Native || p.PreviousState != Native || len(p.Required) == 0 {
		t.Fatalf("%+v", p)
	}
	if v.EngineChanged {
		t.Error("an empty change is not an engine change")
	}
}

// The moves that stay open: one step forward to native, and one back.
func TestTheStepBetweenShadowAndNative(t *testing.T) {
	for _, c := range []struct {
		head, base tree
		from, to   string
	}{
		{asCommitted(t), repository(t), Shadow, Native},
		{repository(t), asCommitted(t), Native, Shadow},
	} {
		v := validate(t, c.head, c.base, markerAt)
		if len(v.Failures) != 0 || v.Packages[0].PreviousState != c.from || v.Packages[0].State != c.to || !v.EngineChanged {
			t.Fatalf("%s to %s: %+v", c.from, c.to, v)
		}
	}
}

// KILN22 section 11, slice 5: the controls of a native package.
func TestNativeAndRetiredControls(t *testing.T) {
	retired := func(tr tree) {
		tr.edit(t, markerAt, `"state":"native"`, `"state":"retired"`)
		// BUILD is a declared file, so deleting it also takes a tombstone.
		delete(tr, lz77+"/BUILD")
		shard(t, tr, map[string]any{"key": "@file:BUILD", "previous": state(t, tr).Heads["@file:BUILD"], "value": nil})
	}
	// native keeps its BUILD file.
	head := asCommitted(t)
	delete(head, lz77+"/BUILD")
	refused(t, validate(t, head, asCommitted(t)), "build-missing", "native")
	// With nothing to read the history ([Input.Retirement] nil), even the
	// one-step move to retired is refused, and it is the only thing refused
	// about an otherwise well-formed one.
	head = asCommitted(t)
	retired(head)
	v := validate(t, head, asCommitted(t))
	if codes(v.Failures) != "retire-unproven" {
		t.Fatal(v.Failures)
	}
	// A package that was already retired at base is not moving.
	if v := validate(t, head, head.clone()); len(v.Failures) != 0 {
		t.Fatal(v.Failures)
	}
	// shadow to retired in one step.
	v = validate(t, head, repository(t))
	refused(t, v, "state-jump", "shadow to retired")
	refused(t, v, "retire-unproven", "")
}

// Rule 2: a marker added by the change is planned by the change's own gate.
func TestAMarkerAddedInAPullRequestIsPlanned(t *testing.T) {
	base := repository(t)
	delete(base, markerAt)
	v := validate(t, repository(t), base, markerAt)
	if len(v.Failures) != 0 || len(v.Packages) != 1 || v.Packages[0].PreviousState != Legacy || v.Packages[0].State != Shadow {
		t.Fatalf("%+v", v)
	}
}

func TestZeroPackagesPlannedFails(t *testing.T) {
	head, base := repository(t), repository(t)
	delete(head, markerAt)
	delete(base, markerAt)
	refused(t, validate(t, head, base), "no-package-planned", "")
}

// Rule 6, and the job's own negative controls.
func TestJobWiring(t *testing.T) {
	for name, edit := range map[string][2]string{
		"the job removed":        {"\n  kiln-pilot:\n", "\n  kiln-pilot-old:\n"},
		"an if on the job":       {"    name: Kiln pilot (${{ matrix.os }})\n", "    name: Kiln pilot (${{ matrix.os }})\n    if: github.event_name == 'push'\n"},
		"a quoted if on the job": {"    name: Kiln pilot (${{ matrix.os }})\n", "    name: Kiln pilot (${{ matrix.os }})\n    \"if\": false\n"},
		"continue on error":      {"    name: Kiln pilot (${{ matrix.os }})\n", "    name: Kiln pilot (${{ matrix.os }})\n    continue-on-error: true\n"},
		"a leg dropped":          {`'["ubuntu-latest", "windows-2025"]') }}`, `'["ubuntu-latest"]') }}`},
		"another workflow":       {"uses: ./.github/workflows/kiln-pilot.yml", "uses: ./.github/workflows/other.yml"},
		"removed from needs":     {"phy00-phy01-fixture-consumers, kiln-sandbox, kiln-pilot, ", "phy00-phy01-fixture-consumers, kiln-sandbox, "},
		"skipped accepted":       {"            success) ;;\n            *) echo \"::error::the Kiln pilot", "            success|skipped) ;;\n            *) echo \"::error::the Kiln pilot"},
		"result not read":        {"needs['kiln-pilot'].result", "needs['kiln-sandbox'].result"},
		"result overwritten":     {"          echo \"kiln_pilot=", "          KILN_PILOT_RESULT=success\n          echo \"kiln_pilot="},
	} {
		head := repository(t)
		head.edit(t, ciWorkflow, edit[0], edit[1])
		v := validate(t, head, repository(t), ciWorkflow)
		if !strings.Contains(codes(v.Failures), "job-wiring") {
			t.Errorf("%s: %v", name, v.Failures)
		}
		if !v.EngineChanged {
			t.Errorf("%s: a workflow is a gate path", name)
		}
	}
}

func TestMarkerRules(t *testing.T) {
	native := func(tr tree) { tr.edit(t, markerAt, `"state":"shadow"`, `"state":"native"`) }
	retired := func(tr tree) { tr.edit(t, markerAt, `"state":"shadow"`, `"state":"retired"`) }
	cases := []struct {
		name, code string
		plant      func(head, base tree) []string
	}{
		{"two steps", "state-jump", func(h, _ tree) []string { retired(h); delete(h, lz77+"/BUILD"); return nil }},
		{"added as native", "state-jump", func(h, b tree) []string { native(h); delete(b, markerAt); return nil }},
		{"retired with a BUILD", "retired-with-build", func(h, b tree) []string { retired(h); native(b); return nil }},
		{"shadow without a BUILD", "build-missing", func(h, _ tree) []string { delete(h, lz77+"/BUILD"); return nil }},
		{"removed from native", "state-jump", func(h, b tree) []string { delete(h, markerAt); native(b); return nil }},
		{"removed with other changes", "marker-removal-not-alone", func(h, _ tree) []string {
			delete(h, markerAt)
			return []string{lz77 + "/src/lz77.ts"}
		}},
		{"a marker for nothing", "marker-stale", func(h, _ tree) []string {
			h["code/kiln/owners/typescript/gone.json"] = `{"schema":"kiln-owner/1","package":"typescript/gone","state":"shadow","required_actions":["unit"],"removed_actions":[]}`
			return nil
		}},
		{"a misnamed marker", "marker-invalid", func(h, _ tree) []string { h["code/kiln/owners/lz77.json"] = h[markerAt]; return nil }},
		{"another package's name", "marker-invalid", func(h, _ tree) []string {
			h.edit(t, markerAt, `"package":"typescript/lz77"`, `"package":"typescript/other"`)
			return nil
		}},
		{"a repeated field", "marker-invalid", func(h, _ tree) []string {
			h.edit(t, markerAt, `"state":"shadow"`, `"state":"native","state":"shadow"`)
			return nil
		}},
		{"a field spelled otherwise", "marker-invalid", func(h, _ tree) []string {
			h.edit(t, markerAt, `"state":"shadow"`, `"State":"shadow"`)
			return nil
		}},
		{"no required action", "marker-invalid", func(h, _ tree) []string {
			h[markerAt] = `{"schema":"kiln-owner/1","package":"typescript/lz77","state":"shadow","required_actions":[],"removed_actions":[]}`
			return nil
		}},
		{"a required action not declared", "required-action-missing", func(h, _ tree) []string {
			h.edit(t, markerAt, `"unit"]`, `"unit","sabotage"]`)
			return nil
		}},
		{"the gate removed", "gate-removed", func(h, _ tree) []string { delete(h, gateSources[0]); return nil }},
	}
	for _, c := range cases {
		head, base := repository(t), repository(t)
		changed := c.plant(head, base)
		v := validate(t, head, base, changed...)
		if !strings.Contains(codes(v.Failures), c.code) {
			t.Errorf("%s: wanted %s, got %v", c.name, c.code, v.Failures)
		}
	}
}

// A marker removed alone still has its actions run.  For a package with
// evidence floors, as this one is, the removal itself is refused (rule 12).
func TestAMarkerRemovedAloneStillRuns(t *testing.T) {
	head := repository(t)
	delete(head, markerAt)
	v := validate(t, head, repository(t), markerAt)
	if len(v.Failures) != 1 || v.Failures[0].Code != "evidence-marker-removed" || len(v.Packages) != 1 || v.Packages[0].State != Legacy || len(v.Packages[0].Required) == 0 {
		t.Fatalf("%+v", v)
	}
}

// Rule 7.
func TestAnUnwiredTestFails(t *testing.T) {
	head := repository(t)
	head[lz77+"/tests/new.test.ts"] = "export {};\n"
	refused(t, validate(t, head, repository(t)), "undeclared-file", "tests/new.test.ts")
	refused(t, validate(t, head, repository(t)), "unwired-test", "tests/new.test.ts")
	// Declared, and still run by no action: the pack refuses the package
	// before rule 7 is reached.
	shard(t, head, map[string]any{"key": "@file:tests/new.test.ts", "previous": []string{}, "value": map[string]any{"role": "test"}})
	v := validate(t, head, repository(t))
	refused(t, v, "marker-stale", "tests/new.test.ts")
}

// Rule 7 itself, whatever a pack lets through: a test file that only an action
// without tests reads is not run.
func TestRuleSevenDoesNotRelyOnThePack(t *testing.T) {
	var v Validation
	testRules(&v, "l/p", []kp.Pack{jsonPack{}}, pilot.Inspection{Dir: "d",
		Tracked: []string{"d/tests/a.test.ts", "d/tests/deep/b.test.ts", "d/tests/helper.ts", "d/src/c.test.ts", "e/tests/x.test.ts"},
		Declared: map[string]kp.Declared{"build": {Inputs: []string{"tests/a.test.ts"}},
			"unit": {Inputs: []string{"tests/deep/b.test.ts"}, Tests: []string{"t"}}}})
	if len(v.Failures) != 1 || v.Failures[0].Detail != "l/p: tests/a.test.ts is a test that no test action runs" {
		t.Fatal(v.Failures)
	}
}

// Rule 8.
func TestARemovedTestNeedsSaying(t *testing.T) {
	const gone = "Lz77Error > is a typed Error with a code and one fixed message per code"
	drop := func(listed bool) Validation {
		head := repository(t)
		redeclare(t, head, "unit", func(value map[string]any) {
			var kept []any
			for _, x := range value["tests"].([]any) {
				if x != gone {
					kept = append(kept, x)
				}
			}
			if len(kept) == len(value["tests"].([]any)) {
				t.Fatal("the test is not declared: " + gone)
			}
			value["tests"] = kept
			if listed {
				value["removed_tests"] = append(value["removed_tests"].([]any), gone)
			}
		})
		return validate(t, head, repository(t))
	}
	refused(t, drop(false), "test-removed", gone)
	v := drop(true)
	if len(v.Failures) != 0 || len(v.Packages[0].RemovedTests["unit"]) != 1 {
		t.Fatalf("%+v", v)
	}
}

func TestADroppedRequiredActionNeedsSaying(t *testing.T) {
	head, base := repository(t), repository(t)
	base.edit(t, markerAt, `"unit"]`, `"unit","sabotage"]`)
	refused(t, validate(t, head, base), "required-action-missing", "sabotage")
	head.edit(t, markerAt, `"removed_actions":[]`, `"removed_actions":["sabotage"]`)
	if v := validate(t, head, base); len(v.Failures) != 0 || v.Packages[0].RemovedActions[0] != "sabotage" {
		t.Fatalf("%+v", v)
	}
}

// Rule 8 keeps the kind of a required action, and a test action's tests.
func TestAChangedRuleOrAnEmptiedTestActionFails(t *testing.T) {
	var v Validation
	p := PackagePlan{Name: "l/p", Required: []string{"unit"}, RemovedTests: map[string][]string{}}
	base := map[string]kp.Declared{"unit": {Rule: "test", Tests: []string{"a"}}}
	head := map[string]kp.Declared{"unit": {Rule: "build", RemovedTests: []string{"a"}}}
	keptRules(&v, &p, base, head, nil)
	if codes(v.Failures) != "rule-changed test-action-removed" {
		t.Fatal(v.Failures)
	}
}

func TestGatePathsComeFromTheModuleGraph(t *testing.T) {
	paths, err := GatePaths(input(repository(t), repository(t)))
	if err != nil {
		t.Fatal(err)
	}
	joined := " " + strings.Join(paths, " ") + " "
	for _, want := range []string{"code/packages/go/action-key/", "code/packages/go/strace-parser/",
		"code/kiln/plugins/npm/", "code/packages/typescript/test-bootstrap/", ".github/"} {
		if !strings.Contains(joined, " "+want+" ") {
			t.Error("missing " + want)
		}
	}
	for changed, engine := range map[string]bool{
		"code/packages/go/lexer/lexer.go": true, "code/kiln/plugins/npm/judge.go": true,
		"code/packages/typescript/pbt/src/x.ts": true, lz77 + "/src/lz77.ts": false, "README.md": false,
	} {
		v := validate(t, repository(t), repository(t), changed)
		if v.EngineChanged != engine {
			t.Error(changed, v.EngineChanged)
		}
	}
}

// shard adds one change-log shard to the package.
func shard(t *testing.T, tr tree, changes ...any) {
	t.Helper()
	data, err := json.Marshal(map[string]any{"schema": "kiln-change/1", "package": "typescript/lz77", "note": "test", "changes": changes})
	if err != nil {
		t.Fatal(err)
	}
	tr[lz77+"/CHANGELOG.d/kiln-"+sum(data)+".json"] = string(data)
}

func state(t *testing.T, tr tree) pilot.State {
	t.Helper()
	shards := map[string][]byte{}
	for name, data := range tr {
		if rest, ok := strings.CutPrefix(name, lz77+"/CHANGELOG.d/"); ok && strings.HasPrefix(rest, "kiln-") {
			shards[rest] = []byte(data)
		}
	}
	s, err := pilot.Replay(shards, "typescript/lz77", false, map[string]string{"npm-ci": "node_modules/**"})
	if err != nil {
		t.Fatal(err)
	}
	return s
}

// redeclare replaces one action's declaration with an edited copy.
func redeclare(t *testing.T, tr tree, action string, edit func(map[string]any)) {
	t.Helper()
	key := "@actions:action:" + action
	s := state(t, tr)
	value := s.Values[key].(map[string]any)
	edit(value)
	shard(t, tr, map[string]any{"key": key, "previous": s.Heads[key], "value": value})
}
