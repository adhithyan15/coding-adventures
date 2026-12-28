package pilotgate

import (
	"regexp"
	"slices"
	"strings"
	"testing"
)

const withCodes = oneExample + "  error E = ONE | TWO\n"

// CWE-693: a change that takes a code out of its own contract, so that its
// fuzzer need not reach it.
func TestCWE693_AnErrorCodeRemovedIsRefused(t *testing.T) {
	base := contracted(t, withCodes, "one")
	for _, contract := range []string{oneExample + "  error E = ONE\n", oneExample} {
		head := base.clone()
		head[contractFile] = contract
		refused(t, validate(t, head, base), "contract-error-removed", "drops an error code")
	}
	// Adding one, or moving one to another declaration, keeps them all.
	head := base.clone()
	head[contractFile] = oneExample + "  error E = TWO\n  error F = ONE | THREE\n"
	if v := validate(t, head, base); len(v.Failures) != 0 {
		t.Error(v.Failures)
	}
}

func TestErrorCodesThatCannotBeReadAreRefused(t *testing.T) {
	base := contracted(t, withCodes, "one")
	head := base.clone()
	head[contractFile] = oneExample + "  error E = ONE |\n    TWO\n"
	refused(t, validate(t, head, base), "contract-unreadable", "error codes")
}

// CWE-693: a floor a marker raised cannot be lowered or dropped again.
func TestCWE693_AFloorLoweredIsRefused(t *testing.T) {
	const at = `"removed_actions":[]`
	raised := func(floors string) tree {
		tr := repository(t)
		tr.edit(t, markerAt, at, at+`,"evidence_floors":`+floors)
		return tr
	}
	base := raised(`{"cases":2000,"iterations":30000,"accepted":2000}`)
	for _, head := range []tree{
		raised(`{"cases":1999,"iterations":30000,"accepted":2000}`),
		raised(`{"cases":2000,"accepted":2000}`),
		raised(`{"cases":2000,"iterations":30000,"accepted":1}`),
		repository(t),
	} {
		refused(t, validate(t, head, base), "evidence-floor-lowered", "floor")
	}
	for _, head := range []tree{base.clone(), raised(`{"cases":3000,"iterations":30000,"accepted":2000}`)} {
		if v := validate(t, head, base); len(v.Failures) != 0 {
			t.Error(v.Failures)
		}
	}
	// Raising for the first time.
	if v := validate(t, base.clone(), repository(t)); len(v.Failures) != 0 {
		t.Error(v.Failures)
	}
}

func TestAnInvalidFloorIsAnInvalidMarker(t *testing.T) {
	head := repository(t)
	head.edit(t, markerAt, `"removed_actions":[]`, `"removed_actions":[],"evidence_floors":{"cases":0}`)
	v := validate(t, head, repository(t))
	refused(t, v, "marker-invalid", "evidence_floors")
	if !strings.HasPrefix(v.Failures[0].Detail, "head: ") {
		t.Error(v.Failures)
	}
}

// ownFiles are the files only one action's tests use; a change that removes
// the action removes them too, or the package cannot be planned.
var ownFiles = map[string][]string{
	"property": {"tests/property.test.ts", "tests/generators.ts", "tsconfig.property.json"},
	"fuzz":     {"tests/fuzz.test.ts", "tests/fuzz-corpus.ts", "tsconfig.fuzz.json"},
	"bounds":   {"tests/bounds.test.ts", "tsconfig.bounds.json"},
}

// dropAction removes an action's declaration and files, and marks it removed.
// It returns the tests the action ran.
func dropAction(t *testing.T, tr tree, action string) []any {
	t.Helper()
	s := state(t, tr)
	key := "@actions:action:" + action
	tests := s.Values[key].(map[string]any)["tests"].([]any)
	changes := []map[string]any{{"key": key, "previous": s.Heads[key], "value": nil}}
	for _, file := range ownFiles[action] {
		changes = append(changes, map[string]any{"key": "@file:" + file, "previous": s.Heads["@file:"+file], "value": nil})
		delete(tr, lz77+"/"+file)
		// The type check's list names the test sources too.
		if name := lz77 + "/tsconfig.test.json"; strings.Contains(tr[name], `"`+file+`"`) {
			tr[name] = regexp.MustCompile(`,?\s*"`+regexp.QuoteMeta(file)+`"`).ReplaceAllString(tr[name], "")
		}
	}
	for _, change := range changes {
		shard(t, tr, change)
	}
	tr.edit(t, markerAt, `"removed_actions":[]`, `"removed_actions":["`+action+`"]`)
	return tests
}

// removeAction drops an action and lists its tests in unit, which is all a
// change could do to say so.
func removeAction(t *testing.T, tr tree, action string) {
	t.Helper()
	tests := dropAction(t, tr, action)
	redeclare(t, tr, "unit", func(value map[string]any) {
		value["removed_tests"] = append(value["removed_tests"].([]any), tests...)
	})
}

// CWE-693: the floors and codes go with the action, so the action stays.
func TestCWE693_RemovingAnEvidenceActionIsRefused(t *testing.T) {
	for _, action := range []string{"property", "fuzz"} {
		head := repository(t)
		removeAction(t, head, action)
		refused(t, validate(t, head, repository(t)), "evidence-removed", "the "+action+" action")
	}
}

func TestCWE693_FewerFuzzTargetsAreRefused(t *testing.T) {
	head := repository(t)
	redeclare(t, head, "fuzz", func(value map[string]any) {
		tests := value["tests"].([]any)
		at := slices.IndexFunc(tests, func(x any) bool { return strings.Contains(x.(string), "> fuzz target ") })
		value["removed_tests"] = append(value["removed_tests"].([]any), tests[at])
		value["tests"] = slices.Delete(tests, at, at+1)
	})
	refused(t, validate(t, head, repository(t)), "evidence-removed", "fuzz targets went from 3 to 2")
}

// An action named in removed_actions still lists its tests.
func TestARemovedActionsTestsAreListed(t *testing.T) {
	unlisted := repository(t)
	dropAction(t, unlisted, "bounds")
	listed := repository(t)
	removeAction(t, listed, "bounds")
	refused(t, validate(t, unlisted, repository(t)), "test-removed", "bounds no longer runs")
	// An action with no floors may still be removed, once its tests are listed.
	if v := validate(t, listed, repository(t)); len(v.Failures) != 0 {
		t.Error(v.Failures)
	}
}

// CWE-693: removing a marker and adding it again, over two changes, would
// reset its floors.  The first change already fails.
func TestCWE693_AMarkerWithFloorsIsNotRemoved(t *testing.T) {
	base := repository(t)
	base.edit(t, markerAt, `"removed_actions":[]`, `"removed_actions":[],"evidence_floors":{"cases":2000}`)
	head := base.clone()
	delete(head, markerAt)
	refused(t, validate(t, head, base), "evidence-floor-lowered", "cases")
}

// CWE-693: dropping the contract from the inputs would leave nothing to hold
// the tests and the codes to.
func TestCWE693_AnUndeclaredContractIsRefused(t *testing.T) {
	base := contracted(t, withCodes, "one")
	for _, action := range []string{"unit", "property"} {
		head := base.clone()
		redeclare(t, head, action, func(value map[string]any) {
			value["inputs"] = slices.DeleteFunc(value["inputs"].([]any), func(x any) bool { return x == declaredAs })
		})
		refused(t, validate(t, head, base), "contract-undeclared", action+" must declare")
	}
}

// CWE-693: a property moved out of the property action has no case floor,
// whatever removed_tests says.
func TestCWE693_FewerPropertiesAreRefused(t *testing.T) {
	for _, moved := range []bool{false, true} {
		head := repository(t)
		var test any
		redeclare(t, head, "property", func(value map[string]any) {
			tests := value["tests"].([]any)
			at := slices.IndexFunc(tests, func(x any) bool { return strings.HasPrefix(x.(string), "weakness emulation > ") })
			test = tests[at]
			value["removed_tests"] = append(value["removed_tests"].([]any), test)
			value["tests"] = slices.Delete(tests, at, at+1)
		})
		if moved {
			redeclare(t, head, "unit", func(value map[string]any) {
				value["tests"] = append(value["tests"].([]any), test)
			})
		}
		refused(t, validate(t, head, repository(t)), "evidence-removed", "property tests went from")
	}
}

// CWE-693: a marker removed now and added back later would have no base to
// keep to, so it stays, with or without raised floors.
func TestCWE693_AMarkerOfAPackageWithEvidenceIsNotRemoved(t *testing.T) {
	head := repository(t)
	delete(head, markerAt)
	refused(t, validate(t, head, repository(t)), "evidence-marker-removed", "is not removed")
}

// swapped moves the first test of an action that starts with prefix to unit
// under the name as(test), and declares placeholder in its place, so that no
// count changes.  It returns the test's old name.
func swapped(t *testing.T, tr tree, action, prefix, placeholder string, as func(string) string) string {
	t.Helper()
	var test string
	redeclare(t, tr, action, func(value map[string]any) {
		tests := value["tests"].([]any)
		at := slices.IndexFunc(tests, func(x any) bool { return strings.HasPrefix(x.(string), prefix) })
		test = tests[at].(string)
		value["removed_tests"] = append(value["removed_tests"].([]any), test)
		tests[at] = placeholder
	})
	redeclare(t, tr, "unit", func(value map[string]any) {
		value["tests"] = append(value["tests"].([]any), as(test))
	})
	return test
}

// CWE-693: a move that keeps every count is refused by name.
func TestCWE693_AMovedPropertyOrTargetIsRefused(t *testing.T) {
	same := func(s string) string { return s }
	plain := func(s string) string { return strings.Replace(s, "fuzz target ", "", 1) }
	for _, c := range []struct {
		action, prefix, placeholder string
		as                          func(string) string
	}{
		{"property", "weakness emulation > ", "weakness emulation > placeholder", same},
		{"fuzz", "fuzz campaigns > fuzz target ", "fuzz campaigns > fuzz target placeholder", plain},
	} {
		head := repository(t)
		test := swapped(t, head, c.action, c.prefix, c.placeholder, c.as)
		v := validate(t, head, repository(t))
		refused(t, v, "evidence-removed", `"`+test+`" of the `+c.action+" action is in the unit action")
		for _, f := range v.Failures {
			if f.Code != "evidence-removed" {
				t.Error("only the names should be refused:", f)
			}
		}
	}
	// A new property, with nothing moved, passes.
	head := repository(t)
	redeclare(t, head, "property", func(value map[string]any) {
		value["tests"] = append(value["tests"].([]any), "weakness emulation > a new property")
	})
	if v := validate(t, head, repository(t)); len(v.Failures) != 0 {
		t.Error(v.Failures)
	}
}
