// Package plan provides serialization and deserialization for build plans.
//
// A build plan captures the results of the build tool's discovery,
// dependency resolution, and change detection steps as a JSON file.
// This enables CI to compute the plan once in a fast "detect" job and
// share it across build jobs on multiple platforms — eliminating
// redundant computation.
//
// # Schema versioning
//
// The plan uses a simple integer version scheme (schema_version field).
// Readers MUST reject plans with a version higher than what they support,
// falling back to the normal discovery flow. Writers always stamp the
// current version. See code/specs/build-plan-v1.md for the full spec.
//
// # Path conventions
//
// All paths in the plan use forward slashes (/) regardless of platform.
// On write, filepath.ToSlash normalizes paths. On read, consumers call
// filepath.FromSlash to convert back to platform-native separators.
package plan

import (
	"encoding/json"
	"fmt"
)

// CurrentSchemaVersion is the schema version that this implementation
// reads and writes. Plans with a higher version are rejected.
const CurrentSchemaVersion = 1

// BuildPlan is the top-level structure serialized to JSON.
//
// See code/specs/build-plan-v1.md for the full schema definition,
// versioning rules, and evolution examples.
type BuildPlan struct {
	// SchemaVersion identifies the plan format. Readers MUST reject
	// plans with a version higher than CurrentSchemaVersion.
	SchemaVersion int `json:"schema_version"`

	// DiffBase is the git ref used for change detection (informational).
	DiffBase string `json:"diff_base"`

	// Force indicates whether --force was set. When true, all packages
	// should be rebuilt regardless of change detection.
	Force bool `json:"force"`

	// AffectedPackages lists the qualified names of packages that need
	// building. Semantics:
	//   nil/null  → rebuild all (force mode or git diff unavailable)
	//   []        → nothing changed, build nothing
	//   [a, b, …] → only these packages need building
	AffectedPackages []string `json:"affected_packages"`

	// Packages contains ALL discovered packages, not just affected ones.
	// The executor needs the full list for dep-skipped detection.
	Packages []PackageEntry `json:"packages"`

	// DependencyEdges are directed edges [from, to] where from→to means
	// "to depends on from" (from must be built before to).
	DependencyEdges [][2]string `json:"dependency_edges"`

	// LanguagesNeeded maps language names to booleans indicating whether
	// that language's toolchain is needed for this build.
	LanguagesNeeded map[string]bool `json:"languages_needed"`

	// PlatformOverrides contains dependency and affected-package state for
	// runners whose platform BUILD file differs from the detect job's view.
	// Missing keys fall back to the top-level state for compatibility with
	// plans written before this optional field existed.
	PlatformOverrides map[string]PlatformState `json:"platform_overrides,omitempty"`

	// Shards describes optional prerequisite-closed package slices that
	// can be executed independently by parallel CI runners.
	Shards []ShardEntry `json:"shards,omitempty"`

	// PRShardingSelected says the adaptive incremental PR policy selected a
	// Linux-only split. PRShards is deliberately separate from Shards, whose
	// entries cover the union of platforms for forced full builds.
	PRShardingSelected bool         `json:"pr_sharding_selected,omitempty"`
	PRShards           []ShardEntry `json:"pr_shards,omitempty"`

	// WindowsPRShardingSelected and WindowsPRShards are the same opt-in
	// policy for the Windows leg. They partition the Windows affected set
	// (platform_overrides.windows), which BUILD_windows files make differ
	// from Linux's, so they never share entries with PRShards. See
	// build-plan-sharding.md, "Adaptive Windows pull-request sharding".
	WindowsPRShardingSelected bool         `json:"windows_pr_sharding_selected,omitempty"`
	WindowsPRShards           []ShardEntry `json:"windows_pr_shards,omitempty"`

	// CIJobs maps each gate id in the CI gate registry to whether this change
	// requires that job. Absent when no registry was consulted. See
	// code/specs/ci-gate-registry.md and internal/cigates.
	//
	// This is an additive optional field: build-plan-v1.schema.json sets
	// additionalProperties true, and build-plan-v1.md lists adding an optional
	// top-level field as NOT requiring a schema version bump — the same
	// treatment platform_overrides and shards received.
	CIJobs map[string]bool `json:"ci_jobs,omitempty"`
}

// PlatformState is the platform-specific portion of a build plan. Package
// discovery is shared, while dependency edges and affected closure may differ
// when BUILD_windows or another platform override declares native prerequisites.
type PlatformState struct {
	DependencyEdges  [][2]string `json:"dependency_edges"`
	AffectedPackages []string    `json:"affected_packages"`
}

// StateForPlatform returns the platform-specific graph state when present and
// otherwise preserves the top-level v1 behavior for older plans.
func (bp *BuildPlan) StateForPlatform(goos string) PlatformState {
	if bp != nil && bp.PlatformOverrides != nil {
		if state, ok := bp.PlatformOverrides[goos]; ok {
			return state
		}
	}
	if bp == nil {
		return PlatformState{}
	}
	return PlatformState{
		DependencyEdges:  bp.DependencyEdges,
		AffectedPackages: bp.AffectedPackages,
	}
}

// ShardEntry describes one independently executable slice of a build plan.
//
// AssignedPackages are the packages whose work was directly assigned to this
// shard. PackageNames includes AssignedPackages plus their transitive
// prerequisites, so a runner can execute the shard without artifacts from
// another runner.
type ShardEntry struct {
	Index            int             `json:"index"`
	Name             string          `json:"name"`
	AssignedPackages []string        `json:"assigned_packages"`
	PackageNames     []string        `json:"package_names"`
	LanguagesNeeded  map[string]bool `json:"languages_needed"`
	EstimatedCost    int             `json:"estimated_cost"`
}

// ShardMatrixEntry is the compact representation emitted for GitHub Actions
// dynamic matrix expansion.
type ShardMatrixEntry struct {
	ShardIndex   int      `json:"shard_index"`
	ShardCount   int      `json:"shard_count"`
	Label        string   `json:"label"`
	PackageCount int      `json:"package_count"`
	Languages    []string `json:"languages"`
}

// PackageEntry represents a single package in the build plan.
type PackageEntry struct {
	// Name is the qualified package name: "language/package-name".
	Name string `json:"name"`

	// RelPath is the repo-root-relative path, always using forward slashes.
	RelPath string `json:"rel_path"`

	// Language is the package's programming language.
	Language string `json:"language"`

	// BuildCommands are the shell commands to execute for building/testing.
	BuildCommands []string `json:"build_commands"`

	// IsStarlark indicates whether the BUILD file uses Starlark syntax.
	IsStarlark bool `json:"is_starlark"`

	// EvalError says why the Starlark BUILD did not evaluate. A plan only
	// carries such a package when it does not run it; a worker that would
	// run it anyway fails it instead of running an empty command list.
	EvalError string `json:"eval_error,omitempty"`

	// DeclaredSrcs are glob patterns from the Starlark srcs field.
	DeclaredSrcs []string `json:"declared_srcs,omitempty"`

	// DeclaredDeps are source-level references from the Starlark deps field.
	// DependencyEdges contains their resolved package identities.
	DeclaredDeps []string `json:"declared_deps,omitempty"`
}

// Write serializes a build plan to a JSON file at the given path.
// It always stamps SchemaVersion to CurrentSchemaVersion.
//
// write is the only access to the file, and must replace it atomically without
// following a link.
func Write(bp *BuildPlan, path string, write func(path string, data []byte) error) error {
	bp.SchemaVersion = CurrentSchemaVersion
	if bp.Packages == nil {
		bp.Packages = []PackageEntry{}
	}
	if bp.DependencyEdges == nil {
		bp.DependencyEdges = [][2]string{}
	}
	if bp.LanguagesNeeded == nil {
		bp.LanguagesNeeded = map[string]bool{}
	}
	for i := range bp.Packages {
		if bp.Packages[i].BuildCommands == nil {
			bp.Packages[i].BuildCommands = []string{}
		}
	}
	for platform, state := range bp.PlatformOverrides {
		if state.DependencyEdges == nil {
			state.DependencyEdges = [][2]string{}
			bp.PlatformOverrides[platform] = state
		}
	}

	data, err := json.MarshalIndent(bp, "", "  ")
	if err != nil {
		return fmt.Errorf("marshal build plan: %w", err)
	}

	if err := write(path, data); err != nil {
		return fmt.Errorf("write build plan %s: %w", path, err)
	}
	return nil
}

// MaxFileBytes bounds a build plan file. The whole repository's plan is about
// 10 MB.
const MaxFileBytes = 64 << 20

// Read deserializes a build plan from a JSON file.
// Returns an error if the file is missing, unparseable, or has
// a schema_version higher than CurrentSchemaVersion.
//
// read is the only access to the file. It must refuse anything but a regular
// file, and one larger than the limit it is given: in CI the plan sits in the
// checkout, where a pull request chooses what is there.
func Read(path string, read func(path string, maxBytes int) ([]byte, error)) (*BuildPlan, error) {
	data, err := read(path, MaxFileBytes)
	if err != nil {
		return nil, fmt.Errorf("read build plan %s: %w", path, err)
	}

	var bp BuildPlan
	if err := json.Unmarshal(data, &bp); err != nil {
		return nil, fmt.Errorf("parse build plan: %w", err)
	}

	if bp.SchemaVersion > CurrentSchemaVersion {
		return nil, fmt.Errorf(
			"unsupported build plan version %d (this tool supports up to %d)",
			bp.SchemaVersion, CurrentSchemaVersion,
		)
	}

	return &bp, nil
}
