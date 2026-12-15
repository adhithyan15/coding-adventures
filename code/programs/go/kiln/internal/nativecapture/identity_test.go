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
