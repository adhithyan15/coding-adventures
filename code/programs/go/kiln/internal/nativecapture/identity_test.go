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
	p, _ := simple()
	got, err := PlanIdentity(p)
	if err != nil {
		t.Fatal(err)
	}
	if got != (Identity{Size: 312, SHA256: "9bf79b72c03881ba9cf28d1dd78a6dd9e8d248104b9a74bdf53bfe533b8d9eef"}) {
		t.Fatalf("got %#v", got)
	}
	argv, err := EffectiveArgvIdentity("mkdir", []string{"scratch"})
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

	bad := p
	bad.Tools = nil
	if _, err := PlanIdentity(bad); err == nil || err.Error() != PreflightPlan(bad).Error() {
		t.Fatalf("shared preflight error not forwarded: %v", err)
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
		{"bad name", []string{strings.Repeat("x", 65536)}, "argv_identity", "name"},
		{"tool", []string{strings.Repeat("x", 65536)}, "argv_identity", "count"},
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
	if _, err := EffectiveArgvIdentity("tool", []string{""}); err != nil {
		t.Fatal(err)
	}
}
