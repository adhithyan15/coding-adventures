package plan

// Tests for the adaptive Windows pull-request policy
// ===================================================
//
// The Windows leg reuses the Linux policy (shard_weights.go) with two
// differences, and every test here pins one of them or a guarantee that must
// survive them:
//
//  1. It partitions the *Windows* platform state, never the Linux one.
//  2. It reads Linux-measured seconds times windowsPRWeightFactor (1.3).
//
// Fixtures are 64+ Go packages with flat weights, the smallest shape the
// 64-package floor allows, and a two-way split is always beneficial for them.

import (
	"reflect"
	"strings"
	"testing"
)

// windowsPRPlan is adaptivePRPlan with its affected set moved into an
// explicit Windows override, and a different, small Linux set, so a test can
// tell which platform state the planner read.
func windowsPRPlan(count int, duration float64) (*BuildPlan, *ShardWeights) {
	bp, weights := adaptivePRPlan(count, duration)
	windowsAffected := append([]string(nil), bp.AffectedPackages...)
	bp.PlatformOverrides = map[string]PlatformState{
		"linux":   {AffectedPackages: []string{bp.AffectedPackages[0]}},
		"windows": {AffectedPackages: windowsAffected},
	}
	return bp, weights
}

// TestAdaptiveWindowsPRShardingThresholds covers the planning decision: met,
// not met, and the inputs that are not evidence at all.
func TestAdaptiveWindowsPRShardingThresholds(t *testing.T) {
	tests := []struct {
		name   string
		mutate func(*BuildPlan, **ShardWeights)
		want   bool
	}{
		{name: "threshold met", want: true, mutate: func(*BuildPlan, **ShardWeights) {}},
		{name: "63 packages is below the floor", mutate: func(bp *BuildPlan, _ **ShardWeights) {
			state := bp.PlatformOverrides["windows"]
			state.AffectedPackages = state.AffectedPackages[:63]
			bp.PlatformOverrides["windows"] = state
		}},
		{name: "too few Windows seconds", mutate: func(_ *BuildPlan, weights **ShardWeights) {
			// 64 x 20 s x 1.3 = 1,664 Windows seconds, below 1,800.
			for name := range (*weights).Durations {
				(*weights).Durations[name] = 20
			}
		}},
		{name: "empty Windows set", mutate: func(bp *BuildPlan, _ **ShardWeights) {
			bp.PlatformOverrides["windows"] = PlatformState{AffectedPackages: []string{}}
		}},
		{name: "null Windows set", mutate: func(bp *BuildPlan, _ **ShardWeights) {
			bp.PlatformOverrides["windows"] = PlatformState{}
		}},
		{name: "forced", mutate: func(bp *BuildPlan, _ **ShardWeights) { bp.Force = true }},
		{name: "unknown weights: no durations file", mutate: func(_ *BuildPlan, weights **ShardWeights) { *weights = nil }},
		{name: "unknown weights: nothing in the closure was measured", mutate: func(_ *BuildPlan, weights **ShardWeights) {
			*weights = &ShardWeights{Schema: ShardWeightsSchema, Unit: "seconds", Durations: map[string]float64{"rust/elsewhere": 100}}
		}},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			bp, weights := windowsPRPlan(64, 100)
			tt.mutate(bp, &weights)
			shards, selected, err := ComputeAdaptiveWindowsPRShards(bp, weights)
			if err != nil {
				t.Fatalf("ComputeAdaptiveWindowsPRShards: %v", err)
			}
			if selected != tt.want {
				t.Fatalf("selected=%v, want %v (shards=%#v)", selected, tt.want, shards)
			}
			if !tt.want && shards != nil {
				t.Fatalf("an unselected plan must return no shards, got %#v", shards)
			}
			if tt.want {
				bp.WindowsPRShardingSelected = true
				bp.WindowsPRShards = shards
				bp.SchemaVersion = CurrentSchemaVersion
				if err := ValidateWindowsPRShardPlan(bp); err != nil {
					t.Fatalf("selected partition does not validate: %v", err)
				}
			}
		})
	}
}

// TestWindowsWeightFactorMovesOnlyTheFloor pins what the 1.3 factor may and
// may not change. 64 x 25 s is 1,600 Linux seconds: below the floor for Linux,
// 2,080 Windows seconds and above it for Windows. The partition itself must
// be the one the unscaled weights produce, with costs multiplied by 1.3.
func TestWindowsWeightFactorMovesOnlyTheFloor(t *testing.T) {
	bp, weights := adaptivePRPlan(64, 25)
	bp.PlatformOverrides = map[string]PlatformState{
		"linux":   {AffectedPackages: append([]string(nil), bp.AffectedPackages...)},
		"windows": {AffectedPackages: append([]string(nil), bp.AffectedPackages...)},
	}
	if _, selected, err := ComputeAdaptivePRShards(bp, weights); err != nil || selected {
		t.Fatalf("Linux must stay unsharded below 1,800 Linux seconds: selected=%v err=%v", selected, err)
	}
	windows, selected, err := ComputeAdaptiveWindowsPRShards(bp, weights)
	if err != nil || !selected {
		t.Fatalf("Windows must split above 1,800 Windows seconds: selected=%v err=%v", selected, err)
	}
	if weights.Durations[bp.AffectedPackages[0]] != 25 {
		t.Fatal("scaling must not mutate the caller's durations")
	}

	unscaled := ComputePlatformShardsWithWeights(&BuildPlan{
		Packages:         bp.Packages,
		AffectedPackages: bp.AffectedPackages,
	}, len(windows), weights)
	if len(unscaled) != len(windows) {
		t.Fatalf("shard counts differ: unscaled=%d windows=%d", len(unscaled), len(windows))
	}
	for i := range windows {
		if !reflect.DeepEqual(windows[i].AssignedPackages, unscaled[i].AssignedPackages) ||
			!reflect.DeepEqual(windows[i].PackageNames, unscaled[i].PackageNames) {
			t.Fatalf("shard %d placement changed under uniform scaling:\nwindows=%#v\nunscaled=%#v", i, windows[i], unscaled[i])
		}
		want := float64(unscaled[i].EstimatedCost) * windowsPRWeightFactor
		if got := float64(windows[i].EstimatedCost); got < want-1 || got > want+1 {
			t.Fatalf("shard %d estimated_cost = %v, want about %v", i, got, want)
		}
	}
}

// TestAdaptiveWindowsPRShardingReadsOnlyTheWindowsState shows the partition
// covers the Windows affected set, includes a Windows-only package with its
// Windows-only prerequisite, and leaves out a Linux-only package.
func TestAdaptiveWindowsPRShardingReadsOnlyTheWindowsState(t *testing.T) {
	bp, weights := windowsPRPlan(64, 100)
	bp.Packages = append(bp.Packages,
		PackageEntry{Name: "go/linux-only", Language: "go"},
		PackageEntry{Name: "go/win-native", Language: "go"},
		PackageEntry{Name: "go/win-host", Language: "go"},
	)
	linux := bp.PlatformOverrides["linux"]
	linux.AffectedPackages = append(linux.AffectedPackages, "go/linux-only")
	bp.PlatformOverrides["linux"] = linux
	windows := bp.PlatformOverrides["windows"]
	windows.AffectedPackages = append(windows.AffectedPackages, "go/win-native", "go/win-host")
	windows.DependencyEdges = [][2]string{{"go/win-native", "go/win-host"}}
	bp.PlatformOverrides["windows"] = windows

	shards, selected, err := ComputeAdaptiveWindowsPRShards(bp, weights)
	if err != nil || !selected {
		t.Fatalf("selected=%v err=%v", selected, err)
	}
	assigned := map[string]bool{}
	for _, shard := range shards {
		members := map[string]bool{}
		for _, name := range shard.PackageNames {
			members[name] = true
			if name == "go/linux-only" {
				t.Fatal("Windows PR shard included a Linux-only package")
			}
		}
		if members["go/win-host"] && !members["go/win-native"] {
			t.Fatalf("shard %d holds go/win-host without its Windows prerequisite", shard.Index)
		}
		for _, name := range shard.AssignedPackages {
			assigned[name] = true
		}
	}
	if len(assigned) != len(windows.AffectedPackages) {
		t.Fatalf("assignments cover %d packages, Windows affected set has %d", len(assigned), len(windows.AffectedPackages))
	}

	// The same plan never makes a Linux decision from Windows data: its
	// Linux set is two packages, far below the floor.
	if _, linuxSelected, err := ComputeAdaptivePRShards(bp, weights); err != nil || linuxSelected {
		t.Fatalf("Linux decision leaked Windows state: selected=%v err=%v", linuxSelected, err)
	}
}

// TestValidateWindowsPRShardPlanFailsClosed is the strict reader contract a
// Windows shard worker relies on. Each case breaks one property of a valid
// plan; each must be rejected, with a reason a reader can act on.
func TestValidateWindowsPRShardPlanFailsClosed(t *testing.T) {
	valid := func() *BuildPlan {
		bp, weights := windowsPRPlan(64, 100)
		shards, selected, err := ComputeAdaptiveWindowsPRShards(bp, weights)
		if err != nil || !selected {
			t.Fatalf("fixture did not select: selected=%v err=%v", selected, err)
		}
		bp.SchemaVersion = CurrentSchemaVersion
		bp.WindowsPRShardingSelected = true
		bp.WindowsPRShards = shards
		return bp
	}
	if err := ValidateWindowsPRShardPlan(valid()); err != nil {
		t.Fatalf("valid plan rejected: %v", err)
	}

	tests := []struct {
		name   string
		mutate func(*BuildPlan)
		want   string
	}{
		{name: "nil plan", want: "missing build plan"},
		{name: "not selected", want: "does not select Windows PR sharding", mutate: func(bp *BuildPlan) { bp.WindowsPRShardingSelected = false }},
		{name: "only Linux selected", want: "does not select Windows PR sharding", mutate: func(bp *BuildPlan) {
			bp.PRShardingSelected, bp.PRShards = true, bp.WindowsPRShards
			bp.WindowsPRShardingSelected, bp.WindowsPRShards = false, nil
		}},
		{name: "forced", want: "forced build plan", mutate: func(bp *BuildPlan) { bp.Force = true }},
		{name: "future schema", want: "unsupported build plan version", mutate: func(bp *BuildPlan) { bp.SchemaVersion = CurrentSchemaVersion + 1 }},
		{name: "one shard", want: "outside [2,3]", mutate: func(bp *BuildPlan) { bp.WindowsPRShards = bp.WindowsPRShards[:1] }},
		{name: "duplicate index", want: "not contiguous", mutate: func(bp *BuildPlan) { bp.WindowsPRShards[1].Index = 0 }},
		{name: "empty shard", want: "empty assigned or package set", mutate: func(bp *BuildPlan) { bp.WindowsPRShards[1].AssignedPackages = nil }},
		{name: "assignment missing", want: "does not cover Windows affected count", mutate: func(bp *BuildPlan) {
			bp.WindowsPRShards[1].AssignedPackages = bp.WindowsPRShards[1].AssignedPackages[1:]
		}},
		{name: "null Windows set", want: "Windows affected set is null or empty", mutate: func(bp *BuildPlan) {
			bp.PlatformOverrides["windows"] = PlatformState{}
		}},
		{name: "shard not closed under Windows edges", want: "without prerequisite", mutate: func(bp *BuildPlan) {
			first, second := bp.WindowsPRShards[0].AssignedPackages[0], bp.WindowsPRShards[1].AssignedPackages[0]
			state := bp.PlatformOverrides["windows"]
			state.DependencyEdges = [][2]string{{first, second}}
			bp.PlatformOverrides["windows"] = state
		}},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			var bp *BuildPlan
			if tt.mutate != nil {
				bp = valid()
				tt.mutate(bp)
			}
			err := ValidateWindowsPRShardPlan(bp)
			if err == nil || !strings.Contains(err.Error(), tt.want) {
				t.Fatalf("error = %v, want it to mention %q", err, tt.want)
			}
		})
	}
}

// TestLinuxPRValidationIgnoresTheWindowsPartition keeps the Linux reader
// exactly as it was: a plan that split only Windows is not a Linux PR plan.
func TestLinuxPRValidationIgnoresTheWindowsPartition(t *testing.T) {
	bp, weights := windowsPRPlan(64, 100)
	shards, selected, err := ComputeAdaptiveWindowsPRShards(bp, weights)
	if err != nil || !selected {
		t.Fatalf("selected=%v err=%v", selected, err)
	}
	bp.SchemaVersion = CurrentSchemaVersion
	bp.WindowsPRShardingSelected = true
	bp.WindowsPRShards = shards
	if err := ValidatePRShardPlan(bp); err == nil || !strings.Contains(err.Error(), "does not select PR sharding") {
		t.Fatalf("Linux reader accepted a Windows-only partition: %v", err)
	}
}
