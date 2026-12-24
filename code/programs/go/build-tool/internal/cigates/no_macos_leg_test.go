package cigates

import (
	"strings"
	"testing"
)

// No registry gate may summon a macOS build leg.
//
// GitHub-hosted macOS runners are scarce: pull-request macOS legs used to
// queue for one to five hours, and most were cancelled by a newer push before
// a runner ever picked them up. So macOS runs only in the daily cross-OS full
// build (ci.yml `cross_os_full`), which repeats every shard on a Mac, and a
// macOS-only regression is fixed forward from that run.
//
// The registry used to carry `build-macos-os-suites`, which set
// RUN_MACOS_OS_SUITES and put `macos-latest` back into the PR matrix whenever
// the Go capability analyzer, the Forme macOS sandbox or the ADJ containment
// code changed. Those suites still run -- they are gated on runner.os, so the
// daily macOS shards execute them -- but no gate may reintroduce the per-PR
// leg. A gate whose id names macOS is the shape that did it, so refuse it.
//
//	gate id contains "macos"   ->  test fails
//	any other gate id          ->  fine
func TestNoGateSummonsAMacOSLeg(t *testing.T) {
	reg := loadRealRegistry(t)
	for id := range reg.Gates {
		if strings.Contains(strings.ToLower(id), "macos") {
			t.Errorf("gate %q would summon a pull-request macOS leg; macOS runs only in the daily cross-OS build", id)
		}
	}
}

// The analyzer, Forme sandbox and ADJ containment changes that used to add a
// macOS leg must no longer select any gate output named for macOS.
func TestFormerMacOSSuiteChangesSelectNoMacOSGate(t *testing.T) {
	reg := loadRealRegistry(t)
	for _, tc := range []struct {
		name     string
		affected map[string]bool
		paths    []string
	}{
		{name: "capability analyzer", affected: map[string]bool{"go/ca-capability-analyzer": true}, paths: []string{}},
		{name: "forme macOS sandbox", affected: map[string]bool{"typescript/forme-sandbox-macos": true}, paths: []string{}},
		{name: "ADJ containment", affected: map[string]bool{}, paths: []string{"code/scripts/adj_stdlib_provenance.py"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			for id, fired := range mustEvaluate(t, reg, tc.affected, tc.paths, false) {
				if fired && strings.Contains(strings.ToLower(id), "macos") {
					t.Fatalf("gate %q fired; no change may summon a macOS leg", id)
				}
			}
		})
	}
}
