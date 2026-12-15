package nativecapture

import (
	"strings"
	"testing"
)

func TestEffectiveArgvIdentityUsesCanonicalEncoding(t *testing.T) {
	got, err := EffectiveArgvIdentity("tool", []string{"a\"b", "line\n"})
	if err != nil {
		t.Fatal(err)
	}
	data := []byte("[\"tool\",\"a\\\"b\",\"line\\n\"]\n")
	if want := IdentityOf(data); got != want {
		t.Fatalf("got %#v want %#v", got, want)
	}
}

func TestEffectiveArgvIdentityRejectsLocallyAndZeroes(t *testing.T) {
	for _, tc := range []struct {
		name string
		args []string
		kind string
	}{
		{"bad name", []string{"x"}, "name"},
		{"tool", []string{"bad\x00arg"}, "text"},
		{"tool", []string{strings.Repeat("x", 1<<20+1)}, "text"},
	} {
		got, err := EffectiveArgvIdentity(tc.name, tc.args)
		if err == nil || got != (Identity{}) {
			t.Fatalf("%q: got %#v err %v", tc.kind, got, err)
		}
	}
}

func TestPlanIdentityForwardsPreflight(t *testing.T) {
	got, err := PlanIdentity(Plan{})
	if err == nil || got != (Identity{}) {
		t.Fatalf("got %#v err %v", got, err)
	}
	if err != nil && err.Error() != PreflightPlan(Plan{}).Error() {
		t.Fatalf("preflight error changed: %v", err)
	}
}

func TestPlanIdentityK14FixedOracle(t *testing.T) {
	p := Plan{Schema: 1, Status: "unresolved-structural", Package: "p", Target: "t", Inputs: []string{}, Outputs: []string{}, Tools: []string{}, Phases: []PlanPhase{{Name: "build", DependsOn: []string{}, Inputs: []string{}, Outputs: []string{}, Steps: []PlanStep{}}, {Name: "test", DependsOn: []string{"t:build"}, Inputs: []string{}, Outputs: []string{}, Steps: []PlanStep{{Kind: "builtin", Name: "mkdir", Argv: []string{"x"}}}}}}
	got, err := PlanIdentity(p)
	if err != nil {
		t.Fatal(err)
	}
	if got != (Identity{Size: 312, SHA256: "9bf79b72c03881ba9cf28d1dd78a6dd9e8d248104b9a74bdf53bfe533b8d9eef"}) {
		t.Fatalf("got %#v", got)
	}
	argv, err := EffectiveArgvIdentity("mkdir", []string{"x"})
	if err != nil {
		t.Fatal(err)
	}
	if argv != (Identity{Size: 14, SHA256: "728faf90392fd6948768352b8191c8dedb57a06ec5485e62dcb9029c375d4e0c"}) {
		t.Fatalf("got %#v", argv)
	}
}

func TestPlanIdentityToolDomainAndSharedPreflight(t *testing.T) {
	p := toolPlan(1, []string{"src"})
	got, err := PlanIdentity(p)
	if err != nil {
		t.Fatal(err)
	}
	prepared, err := Prepare(p, factsFor(p))
	if err != nil {
		t.Fatal(err)
	}
	legacy := IdentityOf(mustPlanBytes(t, p))
	if got != legacy {
		t.Fatalf("helper %#v legacy-preflight encoder %#v", got, legacy)
	}
	if prepared == nil {
		t.Fatal("Prepare returned nil")
	}
	// Differential compatibility only; this reuses the existing writer, not an independent golden.

	bad := p
	bad.Tools = nil
	if _, err := PlanIdentity(bad); err == nil || err.Error() != PreflightPlan(bad).Error() {
		t.Fatalf("shared preflight error not forwarded: %v", err)
	}
	large := toolPlan(1, []string{strings.Repeat("a", 1<<20), strings.Repeat("b", 1<<20), strings.Repeat("c", 1<<20), strings.Repeat("d", 1<<20), strings.Repeat("e", 1<<20), strings.Repeat("f", 1<<20), strings.Repeat("g", 1<<20), strings.Repeat("h", 1<<20)})
	if _, err := PlanIdentity(large); err == nil || err.Error() != PreflightPlan(large).Error() {
		t.Fatalf("shared preimage limit not forwarded: %v", err)
	}
}

func mustPlanBytes(t *testing.T, p Plan) []byte {
	t.Helper()
	size, err := measure(MaxPreimageBytes, func(w *jsonBytes) { writePlan(w, p) })
	if err != nil {
		t.Fatal(err)
	}
	b, err := emit(size, func(w *jsonBytes) { writePlan(w, p) })
	if err != nil {
		t.Fatal(err)
	}
	return b
}

func TestEffectiveArgvIdentityOrderAndBounds(t *testing.T) {
	checks := []struct {
		name        string
		args        []string
		field, kind string
	}{
		{"bad name", invalidUTF8Args(maxArgStrings), "argv_identity", "name"},
		{"tool", invalidUTF8Args(maxArgStrings), "argv_identity", "count"},
		{"tool", []string{"\xff"}, "argv_identity", "text"},
		{"tool", []string{"x\x00y"}, "argv_identity", "text"},
		{"tool", []string{strings.Repeat("x", 1<<20+1)}, "argv_identity", "text"},
	}
	for _, tc := range checks {
		got, err := EffectiveArgvIdentity(tc.name, tc.args)
		if got != (Identity{}) {
			t.Fatalf("refusal returned identity %#v", got)
		}
		e, ok := err.(*Error)
		if !ok || e.Field != tc.field || e.Kind != tc.kind {
			t.Fatalf("got error %#v", err)
		}
		if strings.Contains(err.Error(), "x\x00y") {
			t.Fatalf("operand leaked: %v", err)
		}
	}
	args := make([]string, 65535)
	if _, err := EffectiveArgvIdentity("tool", args); err != nil {
		t.Fatalf("65536 effective args refused: %v", err)
	}
	if _, err := EffectiveArgvIdentity("tool", append(args, "")); err == nil {
		t.Fatal("65537 effective args accepted")
	}
	if _, err := EffectiveArgvIdentity("tool", nil); err != nil {
		t.Fatal(err)
	}
	if empty, err := EffectiveArgvIdentity("tool", []string{}); err != nil {
		t.Fatal(err)
	} else if nilID, _ := EffectiveArgvIdentity("tool", nil); empty != nilID {
		t.Fatal("nil and empty operands differ")
	}
	if withEmpty, err := EffectiveArgvIdentity("tool", []string{""}); err != nil {
		t.Fatal(err)
	} else if nilID, _ := EffectiveArgvIdentity("tool", nil); withEmpty == nilID {
		t.Fatal("empty operand collapsed into absent operands")
	}
	if _, err := EffectiveArgvIdentity("tool", []string{""}); err != nil {
		t.Fatal(err)
	}
}

func invalidUTF8Args(n int) []string { a := make([]string, n); a[0] = "\xff"; return a }

func TestEffectiveArgvIdentityExactByteBoundary(t *testing.T) {
	args := make([]string, 16)
	for i := range args {
		args[i] = strings.Repeat("c", 1<<20)
	}
	overhead := len("[\"tool\"]\n") + 3*len(args)
	args[15] = strings.Repeat("c", (1<<20)-overhead)
	got, err := EffectiveArgvIdentity("tool", args)
	if err != nil || got.Size != MaxPreimageBytes {
		t.Fatalf("exact limit: %#v %v", got, err)
	}
	args[15] += "x"
	got, err = EffectiveArgvIdentity("tool", args)
	e, ok := err.(*Error)
	if !ok || e.Field != "argv_identity" || e.Kind != "byte_limit" || got != (Identity{}) {
		t.Fatalf("limit +1: %#v %v", got, err)
	}
	if _, err := EffectiveArgvIdentity(strings.Repeat("n", 64), []string{strings.Repeat("x", 1<<20)}); err != nil {
		t.Fatal(err)
	}
	if _, err := EffectiveArgvIdentity("tool", []string{strings.Repeat("x", 1<<20+1)}); err == nil {
		t.Fatal("operand limit +1 accepted")
	}
	if _, err := EffectiveArgvIdentity(strings.Repeat("n", 65), nil); err == nil {
		t.Fatal("name limit +1 accepted")
	}
	if _, err := EffectiveArgvIdentity("mkdir", nil); err != nil {
		t.Fatalf("local helper imposed builtin arity: %v", err)
	}
	if _, err := EffectiveArgvIdentity("tool", []string{strings.Repeat("\x01", 1<<20), strings.Repeat("\x01", 1<<20), strings.Repeat("\x01", 1<<20)}); err == nil {
		t.Fatal("escaped expanded size accepted")
	}
}
