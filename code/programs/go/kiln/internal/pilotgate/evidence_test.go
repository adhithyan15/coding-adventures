package pilotgate

import (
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
