package fixture

import (
	"os"
	"testing"
)

func TestRun(t *testing.T) {
	cases := []struct {
		a, b bool
		want bool
	}{
		{true, true, true},
		{true, false, false},
		{false, true, false},
	}
	for _, tc := range cases {
		if got := Run(tc.a, tc.b); got != tc.want {
			t.Fatalf("Run(%v,%v)=%v want %v", tc.a, tc.b, got, tc.want)
		}
	}
	if !Value(true, true) || Value(true, false) || Value(false, true) || !LocalFunc(true, true) || LocalFunc(true, false) || LocalFunc(false, true) {
		t.Fatal("short-circuit value or nested function literal result mismatch")
	}
	if !Negated(false) || Negated(true) || !NegatedAnd(false, true) || NegatedAnd(true, true) || NegatedAnd(false, false) {
		t.Fatal("negation outcome mismatch")
	}
	if !Named(Flag(true), Flag(true)) || Named(Flag(true), Flag(false)) || Named(Flag(false), Flag(true)) || !Constant(true) || Constant(false) {
		t.Fatal("named bool or runtime constant contextual result mismatch")
	}
}

func TestStatusFailure(t *testing.T) {
	if os.Getenv("COVERAGE_TEST_STATUS_FAILURE") == "1" {
		t.Fatal("requested generated-child status failure")
	}
}
