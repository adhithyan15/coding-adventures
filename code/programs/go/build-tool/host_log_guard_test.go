package main

import (
	"strings"
	"testing"
)

func TestHostLogGuardReadsGitHubActions(t *testing.T) {
	random := strings.NewReader("")
	for value, want := range map[string]bool{"true": true, "": false, "false": false, "TRUE": false} {
		got := hostLogGuard(func(name string) string {
			if name != "GITHUB_ACTIONS" {
				t.Fatalf("unexpected environment read %q", name)
			}
			return value
		}, random)
		if got.Actions != want || got.Random != random {
			t.Fatalf("GITHUB_ACTIONS=%q: got %+v", value, got)
		}
	}
}
