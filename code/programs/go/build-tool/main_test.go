// Tests for repo-root auto-detection.
package main

import (
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"strings"
	"testing"

	directedgraph "github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/cache"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/cigates"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/executor"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/plan"
)

func TestEmitBuildPlanCeilingFailureWritesNoPlanOrGateOutputs(t *testing.T) {
	patterns := make([]string, 20)
	files := make([]string, 10)
	for index := range patterns {
		patterns[index] = "*" + strings.Repeat(string(rune('a'+index)), 497) + "*"
	}
	for index := range files {
		files[index] = strings.Repeat(string(rune('0'+index)), 499)
	}
	files[len(files)-1] += "9"

	root := t.TempDir()
	registryPath := filepath.Join(root, "ci-gates.json")
	registry := cigates.Registry{SchemaVersion: 1, Gates: map[string]cigates.Gate{
		"bounded-job": {Description: "Boundary.", Paths: patterns},
	}}
	data, err := json.Marshal(registry)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(registryPath, data, 0o644); err != nil {
		t.Fatal(err)
	}
	planPath := filepath.Join(root, "plan.json")
	githubOutput := filepath.Join(root, "github-output.txt")
	const sentinel = "existing=true\n"
	if err := os.WriteFile(githubOutput, []byte(sentinel), 0o644); err != nil {
		t.Fatal(err)
	}
	t.Setenv("GITHUB_OUTPUT", githubOutput)

	code := emitBuildPlan(
		nil,
		directedgraph.New(),
		map[string]bool{},
		map[string]bool{},
		files,
		false,
		map[string]bool{},
		"origin/main",
		root,
		planPath,
		false,
		0,
		false,
		registryPath,
		"all",
	)
	if code != 1 {
		t.Fatalf("emitBuildPlan code = %d, want 1", code)
	}
	if _, err := os.Stat(planPath); !os.IsNotExist(err) {
		t.Fatalf("plan file exists or stat failed unexpectedly: %v", err)
	}
	got, err := os.ReadFile(githubOutput)
	if err != nil {
		t.Fatal(err)
	}
	if string(got) != sentinel {
		t.Fatalf("GITHUB_OUTPUT changed on ceiling failure: %q", got)
	}
}

func TestAdaptivePRPlanEmitterWritesValidatedSelectedPlan(t *testing.T) {
	if planClosedLanguage != "" {
		t.Fatalf("CLI leaked closed-language filter %q into direct plan emitter", planClosedLanguage)
	}
	root := t.TempDir()
	packages := make([]discovery.Package, 64)
	affected := make(map[string]bool, len(packages))
	weights := &plan.ShardWeights{Schema: plan.ShardWeightsSchema, Unit: "seconds", Durations: make(map[string]float64, len(packages))}
	graph := directedgraph.New()
	for index := range packages {
		name := fmt.Sprintf("go/eligible-%02d", index)
		pkgPath := filepath.Join(root, "code", "packages", filepath.FromSlash(name))
		if err := os.MkdirAll(pkgPath, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(pkgPath, "BUILD"), []byte("true\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		packages[index] = discovery.Package{
			Name:          name,
			Path:          pkgPath,
			Language:      "go",
			BuildCommands: []string{"true"},
		}
		affected[name] = true
		weights.Durations[name] = 50
		graph.AddNode(name)
	}

	previousWeights := shardWeights
	shardWeights = weights
	t.Cleanup(func() { shardWeights = previousWeights })
	outputPath := filepath.Join(root, "build-plan.json")
	selectionOutput := filepath.Join(root, "github-output.txt")
	t.Setenv("GITHUB_OUTPUT", selectionOutput)
	if code := emitBuildPlanAgainst(
		packages, packages, graph, affected, nil, nil, nil, false, nil,
		"origin/main", root, outputPath, false, 0, false, true, "", "all",
	); code != 0 {
		t.Fatalf("adaptive plan emitter exit code = %d", code)
	}

	persisted, err := plan.Read(outputPath, anyFiles)
	if err != nil {
		t.Fatalf("read emitted plan: %v", err)
	}
	if persisted.SchemaVersion != plan.CurrentSchemaVersion {
		t.Fatalf("emitted schema version = %d, want %d", persisted.SchemaVersion, plan.CurrentSchemaVersion)
	}
	if err := plan.ValidatePRShardPlan(persisted); err != nil {
		t.Fatalf("emitted selected PR plan did not validate: %v", err)
	}
	if len(persisted.PRShards) < 2 || len(persisted.PRShards) > 3 {
		t.Fatalf("emitted PR shard count = %d, want 2 or 3", len(persisted.PRShards))
	}
	output, err := os.ReadFile(selectionOutput)
	if err != nil {
		t.Fatalf("read PR selection output: %v", err)
	}
	if !strings.Contains(string(output), "pr_sharded=true\n") {
		t.Fatalf("emitter did not publish selected PR shard output: %q", output)
	}

	// Every package here has a BUILD file on every OS, so the Windows leg
	// sees the same 64 packages (64 x 50 s x 1.3 Windows seconds) and splits
	// on its own partition, persisted beside the Linux one.
	if err := plan.ValidateWindowsPRShardPlan(persisted); err != nil {
		t.Fatalf("emitted selected Windows PR plan did not validate: %v", err)
	}
	if len(persisted.WindowsPRShards) < 2 || len(persisted.WindowsPRShards) > 3 {
		t.Fatalf("emitted Windows PR shard count = %d, want 2 or 3", len(persisted.WindowsPRShards))
	}
	if !strings.Contains(string(output), "windows_pr_sharded=true\n") {
		t.Fatalf("emitter did not publish selected Windows PR shard output: %q", output)
	}
}

// TestAdaptivePRPlanEmitterReportsUnsplitWindowsLeg covers a small change:
// both selection outputs are still published, as false, and the plan carries
// neither partition, so the matrix keeps today's single rows.
func TestAdaptivePRPlanEmitterReportsUnsplitWindowsLeg(t *testing.T) {
	root := t.TempDir()
	name := "go/small"
	pkgPath := filepath.Join(root, "code", "packages", "go", "small")
	if err := os.MkdirAll(pkgPath, 0o755); err != nil {
		t.Fatal(err)
	}
	packages := []discovery.Package{{Name: name, Path: pkgPath, Language: "go", BuildCommands: []string{"true"}}}
	graph := directedgraph.New()
	graph.AddNode(name)
	previousWeights := shardWeights
	shardWeights = &plan.ShardWeights{Schema: plan.ShardWeightsSchema, Unit: "seconds", Durations: map[string]float64{name: 5000}}
	t.Cleanup(func() { shardWeights = previousWeights })
	outputPath := filepath.Join(root, "build-plan.json")
	selectionOutput := filepath.Join(root, "github-output.txt")
	t.Setenv("GITHUB_OUTPUT", selectionOutput)
	if code := emitBuildPlanAgainst(
		packages, packages, graph, map[string]bool{name: true}, nil, nil, nil, false, nil,
		"origin/main", root, outputPath, false, 0, false, true, "", "all",
	); code != 0 {
		t.Fatalf("adaptive plan emitter exit code = %d", code)
	}
	persisted, err := plan.Read(outputPath, anyFiles)
	if err != nil {
		t.Fatal(err)
	}
	if persisted.PRShardingSelected || persisted.WindowsPRShardingSelected || persisted.PRShards != nil || persisted.WindowsPRShards != nil {
		t.Fatalf("one-package plan was split: %#v", persisted)
	}
	output, err := os.ReadFile(selectionOutput)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(output), "pr_sharded=false\n") || !strings.Contains(string(output), "windows_pr_sharded=false\n") {
		t.Fatalf("unsplit selections were not published: %q", output)
	}
}

// TestPRShardForPlatformReadsEachPlatformsOwnPartition pins which partition
// a -pr-shard-worker reads on each OS, and that macOS is still rejected.
func TestPRShardForPlatformReadsEachPlatformsOwnPartition(t *testing.T) {
	packages := []plan.PackageEntry{{Name: "go/a", Language: "go"}, {Name: "go/b", Language: "go"}, {Name: "go/w", Language: "go"}}
	linuxShards := []plan.ShardEntry{
		{Index: 0, Name: "shard-1-of-2", AssignedPackages: []string{"go/a"}, PackageNames: []string{"go/a"}},
		{Index: 1, Name: "shard-2-of-2", AssignedPackages: []string{"go/b"}, PackageNames: []string{"go/b"}},
	}
	windowsShards := []plan.ShardEntry{
		{Index: 0, Name: "shard-1-of-2", AssignedPackages: []string{"go/a", "go/w"}, PackageNames: []string{"go/a", "go/w"}},
		{Index: 1, Name: "shard-2-of-2", AssignedPackages: []string{"go/b"}, PackageNames: []string{"go/b"}},
	}
	both := func() *plan.BuildPlan {
		return &plan.BuildPlan{
			SchemaVersion: plan.CurrentSchemaVersion,
			Packages:      packages,
			PlatformOverrides: map[string]plan.PlatformState{
				"linux":   {AffectedPackages: []string{"go/a", "go/b"}},
				"windows": {AffectedPackages: []string{"go/a", "go/b", "go/w"}},
			},
			PRShardingSelected:        true,
			PRShards:                  linuxShards,
			WindowsPRShardingSelected: true,
			WindowsPRShards:           windowsShards,
		}
	}

	if shard, err := prShardForPlatform(both(), "linux", 0); err != nil || !reflect.DeepEqual(shard.PackageNames, []string{"go/a"}) {
		t.Fatalf("Linux worker shard 0 = %#v, %v", shard, err)
	}
	if shard, err := prShardForPlatform(both(), "windows", 0); err != nil || !reflect.DeepEqual(shard.PackageNames, []string{"go/a", "go/w"}) {
		t.Fatalf("Windows worker shard 0 = %#v, %v", shard, err)
	}

	rejected := []struct {
		name  string
		goos  string
		index int
		plan  func() *plan.BuildPlan
		want  string
	}{
		{name: "macOS stays unsharded", goos: "darwin", plan: both, want: "run only on Linux and Windows (got darwin)"},
		{name: "Windows worker without a Windows partition", goos: "windows", want: "does not select Windows PR sharding", plan: func() *plan.BuildPlan {
			bp := both()
			bp.WindowsPRShardingSelected, bp.WindowsPRShards = false, nil
			return bp
		}},
		{name: "Linux worker without a Linux partition", goos: "linux", want: "does not select PR sharding", plan: func() *plan.BuildPlan {
			bp := both()
			bp.PRShardingSelected, bp.PRShards = false, nil
			return bp
		}},
		{name: "Windows index out of range", goos: "windows", index: 2, plan: both, want: "PR shard 2 not found"},
		{name: "malformed Windows partition", goos: "windows", want: "invalid Windows PR shard partition", plan: func() *plan.BuildPlan {
			bp := both()
			bp.WindowsPRShards = linuxShards // leaves go/w unassigned
			return bp
		}},
	}
	for _, tt := range rejected {
		t.Run(tt.name, func(t *testing.T) {
			_, err := prShardForPlatform(tt.plan(), tt.goos, tt.index)
			if err == nil || !strings.Contains(err.Error(), tt.want) {
				t.Fatalf("error = %v, want it to mention %q", err, tt.want)
			}
		})
	}
}

func TestPRShardWorkerRequiresPlanAndIndex(t *testing.T) {
	originalArgs, originalFlags := os.Args, flag.CommandLine
	t.Cleanup(func() {
		os.Args = originalArgs
		flag.CommandLine = originalFlags
	})

	cases := []struct {
		name string
		args []string
	}{
		{name: "missing plan flag", args: []string{"-pr-shard-worker"}},
		{name: "missing shard index", args: []string{"-pr-shard-worker", "-plan-file", "missing-plan.json"}},
		{name: "missing plan file", args: []string{"-pr-shard-worker", "-plan-file", "missing-plan.json", "-shard-index", "0"}},
		{name: "filtered language", args: []string{"-pr-shard-worker", "-plan-file", "plan.json", "-shard-index", "0", "-language", "ruby"}},
		{name: "dry run", args: []string{"-pr-shard-worker", "-plan-file", "plan.json", "-shard-index", "0", "-dry-run"}},
		{name: "force", args: []string{"-pr-shard-worker", "-plan-file", "plan.json", "-shard-index", "0", "-force"}},
		{name: "emit plan", args: []string{"-pr-shard-worker", "-plan-file", "plan.json", "-shard-index", "0", "-emit-plan", "out.json"}},
		{name: "detect languages", args: []string{"-pr-shard-worker", "-plan-file", "plan.json", "-shard-index", "0", "-detect-languages"}},
		{name: "emit kiln graph", args: []string{"-pr-shard-worker", "-plan-file", "plan.json", "-shard-index", "0", "-emit-kiln-graph", "graph.json"}},
		{name: "emit kiln steps", args: []string{"-pr-shard-worker", "-plan-file", "plan.json", "-shard-index", "0", "-emit-kiln-graph", "graph.json", "-emit-kiln-steps", "steps.json"}},
	}
	for _, tt := range cases {
		t.Run(tt.name, func(t *testing.T) {
			flag.CommandLine = flag.NewFlagSet("build-tool-test", flag.ContinueOnError)
			flag.CommandLine.SetOutput(io.Discard)
			os.Args = append([]string{"build-tool", "-root", "."}, tt.args...)
			if code := runWithPackageHasher(func(discovery.Package) (string, error) { return "", nil }); code == 0 {
				t.Fatal("malformed PR shard invocation succeeded")
			}
		})
	}
}

func TestPRShardWorkerExecutesOnlyItsClosedShard(t *testing.T) {
	root := t.TempDir()
	for _, name := range []string{"go/shared", "go/owned", "go/other"} {
		pkgPath := filepath.Join(root, "code", "packages", filepath.FromSlash(name))
		if err := os.MkdirAll(pkgPath, 0o755); err != nil {
			t.Fatal(err)
		}
		marker := filepath.Join(root, strings.ReplaceAll(name, "/", "-")+".built")
		build := "#!/bin/sh\ntouch " + marker + "\n"
		if err := os.WriteFile(filepath.Join(pkgPath, "BUILD"), []byte(build), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	bp := plan.BuildPlan{
		SchemaVersion: 1,
		Packages: []plan.PackageEntry{
			{Name: "go/shared", Language: "go", RelPath: "code/packages/go/shared"},
			{Name: "go/owned", Language: "go", RelPath: "code/packages/go/owned"},
			{Name: "go/other", Language: "go", RelPath: "code/packages/go/other"},
		},
		AffectedPackages:   []string{"go/shared", "go/owned", "go/other"},
		DependencyEdges:    [][2]string{{"go/shared", "go/owned"}},
		PRShardingSelected: true,
		PRShards: []plan.ShardEntry{
			{Index: 0, AssignedPackages: []string{"go/shared", "go/owned"}, PackageNames: []string{"go/shared", "go/owned"}},
			{Index: 1, AssignedPackages: []string{"go/other"}, PackageNames: []string{"go/other"}},
		},
	}
	if err := plan.ValidatePRShardPlan(&bp); err != nil {
		t.Fatalf("test plan invalid: %v", err)
	}
	planPath := filepath.Join(root, "plan.json")
	data, err := json.Marshal(bp)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(planPath, data, 0o644); err != nil {
		t.Fatal(err)
	}

	originalArgs, originalFlags, originalStderr := os.Args, flag.CommandLine, os.Stderr
	originalClosedLanguage := planClosedLanguage
	reader, writer, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		os.Args, flag.CommandLine, os.Stderr = originalArgs, originalFlags, originalStderr
		planClosedLanguage = originalClosedLanguage
		reader.Close()
		writer.Close()
	})
	flag.CommandLine = flag.NewFlagSet("build-tool-test", flag.ContinueOnError)
	flag.CommandLine.SetOutput(io.Discard)
	os.Args = []string{"build-tool", "-root", root, "-plan-file", planPath, "-shard-index", "0", "-pr-shard-worker", "-validate-build-files=false", "-cache-file", filepath.Join(root, "cache.json")}
	os.Stderr = writer
	code := runWithPackageHasher(func(discovery.Package) (string, error) { return "test-hash", nil })
	if err := writer.Close(); err != nil {
		t.Fatal(err)
	}
	os.Stderr = originalStderr
	stderr, err := io.ReadAll(reader)
	if err != nil {
		t.Fatal(err)
	}
	if runtime.GOOS != "linux" {
		// This plan split only the Linux leg. A Windows worker must refuse it
		// rather than build the Linux partition; macOS never runs PR shards.
		want := "PR shard workers run only on Linux and Windows (got " + runtime.GOOS + ")"
		if runtime.GOOS == "windows" {
			want = "build plan does not select Windows PR sharding"
		}
		if code != 1 || !strings.Contains(string(stderr), want) {
			t.Fatalf("non-Linux PR shard worker: exit %d, stderr %q, want %q", code, stderr, want)
		}
		for _, marker := range []string{"go-shared.built", "go-owned.built", "go-other.built"} {
			if _, err := os.Stat(filepath.Join(root, marker)); !os.IsNotExist(err) {
				t.Errorf("non-Linux worker executed package marker %s (stat error %v)", marker, err)
			}
		}
		return
	}
	if code != 0 {
		t.Fatalf("Linux PR shard worker exit code = %d, stderr %q", code, stderr)
	}
	for _, name := range []string{"go/shared", "go/owned"} {
		marker := filepath.Join(root, strings.ReplaceAll(name, "/", "-")+".built")
		if _, err := os.Stat(marker); err != nil {
			t.Errorf("expected %s to run: %v", name, err)
		}
	}
	otherMarker := filepath.Join(root, "go-other.built")
	if _, err := os.Stat(otherMarker); !os.IsNotExist(err) {
		t.Errorf("other shard package ran (stat error %v)", err)
	}
}

// TestFindRepoRootAcceptsGitDirectory covers the normal checkout case, where
// .git is a directory.
func TestFindRepoRootAcceptsGitDirectory(t *testing.T) {
	root := t.TempDir()
	if err := os.Mkdir(filepath.Join(root, ".git"), 0o755); err != nil {
		t.Fatalf("failed to create .git dir: %v", err)
	}
	nested := filepath.Join(root, "code", "packages", "go", "some-pkg")
	if err := os.MkdirAll(nested, 0o755); err != nil {
		t.Fatalf("failed to create nested dir: %v", err)
	}

	got := findRepoRoot(nested)
	want, err := filepath.Abs(root)
	if err != nil {
		t.Fatalf("failed to resolve absolute root: %v", err)
	}
	if got != want {
		t.Errorf("findRepoRoot(%q) = %q, want %q", nested, got, want)
	}
}

// TestFindRepoRootAcceptsGitWorktreeFile covers running from inside a git
// worktree, where .git is a regular file containing "gitdir: <path>" rather
// than a directory. Before this fix, findRepoRoot required .git to be a
// directory and would walk straight past a worktree root, silently
// resolving to whatever ancestor directory happened to contain a real .git
// directory (e.g. the main checkout the worktree was created from).
func TestFindRepoRootAcceptsGitWorktreeFile(t *testing.T) {
	root := t.TempDir()
	gitFile := filepath.Join(root, ".git")
	if err := os.WriteFile(gitFile, []byte("gitdir: /somewhere/else/.git/worktrees/example\n"), 0o644); err != nil {
		t.Fatalf("failed to create .git worktree file: %v", err)
	}
	nested := filepath.Join(root, "code", "packages", "go", "some-pkg")
	if err := os.MkdirAll(nested, 0o755); err != nil {
		t.Fatalf("failed to create nested dir: %v", err)
	}

	got := findRepoRoot(nested)
	want, err := filepath.Abs(root)
	if err != nil {
		t.Fatalf("failed to resolve absolute root: %v", err)
	}
	if got != want {
		t.Errorf("findRepoRoot(%q) = %q, want %q (worktree root, not an outer ancestor)", nested, got, want)
	}
}

// TestFindRepoRootReturnsEmptyWhenNoGitFound covers the case where no .git
// entry exists anywhere up the tree.
func TestFindRepoRootReturnsEmptyWhenNoGitFound(t *testing.T) {
	root := t.TempDir()
	nested := filepath.Join(root, "a", "b", "c")
	if err := os.MkdirAll(nested, 0o755); err != nil {
		t.Fatalf("failed to create nested dir: %v", err)
	}

	// t.TempDir() itself lives under the OS temp dir, which should not
	// contain a .git anywhere above it in practice; if it does, this test
	// would be unreliable, but that's not the case in CI or local dev.
	got := findRepoRoot(nested)
	if got != "" {
		t.Errorf("findRepoRoot(%q) = %q, want empty string", nested, got)
	}
}

func TestRunReportsStablePackageHashFailure(t *testing.T) {
	root := t.TempDir()
	packageDir := filepath.Join(root, "code", "packages", "go", "demo")
	if err := os.MkdirAll(packageDir, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageDir, "BUILD"), []byte("echo building\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageDir, "main.go"), []byte("package demo\n"), 0o644); err != nil {
		t.Fatal(err)
	}

	originalArgs := os.Args
	originalFlags := flag.CommandLine
	originalStderr := os.Stderr
	reader, writer, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		os.Args = originalArgs
		flag.CommandLine = originalFlags
		os.Stderr = originalStderr
		reader.Close()
		writer.Close()
	})
	flag.CommandLine = flag.NewFlagSet("build-tool-test", flag.ContinueOnError)
	os.Args = []string{"build-tool", "-root", root, "-force", "-dry-run", "-validate-build-files=false"}
	os.Stderr = writer

	exitCode := runWithPackageHasher(func(pkg discovery.Package) (string, error) {
		if pkg.Name != "go/demo" {
			t.Fatalf("unexpected package passed to hasher: %s", pkg.Name)
		}
		return "", errors.New("host path intentionally withheld")
	})
	if err := writer.Close(); err != nil {
		t.Fatal(err)
	}
	os.Stderr = originalStderr
	stderr, err := io.ReadAll(reader)
	if err != nil {
		t.Fatal(err)
	}

	if exitCode != 2 {
		t.Fatalf("run exit code = %d, want 2; stderr=%s", exitCode, stderr)
	}
	want := "Error: HASH_PACKAGE_FAILED \"go/demo\"\n"
	if string(stderr) != want {
		t.Fatalf("stderr = %q, want %q", stderr, want)
	}
	if strings.Contains(string(stderr), root) || strings.Contains(string(stderr), "host path") {
		t.Fatalf("front door leaked hash failure details: %s", stderr)
	}
}

func TestShowSuccessOutputOnlyAddsSelectedBuiltPackagePayload(t *testing.T) {
	root := t.TempDir()
	writePackage := func(name, build string) {
		t.Helper()
		dir := filepath.Join(root, "code", "packages", "go", name)
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(dir, "BUILD"), []byte(build), 0o644); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(dir, "main.go"), []byte("package "+name+"\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	writePackage("demo", "echo selected-stdout\necho selected-stderr 1>&2\n")
	writePackage("failure", "echo failure-sentinel\nexit 1\n")

	originalArgs, originalFlags, originalStdout := os.Args, flag.CommandLine, os.Stdout
	reader, writer, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		os.Args, flag.CommandLine, os.Stdout = originalArgs, originalFlags, originalStdout
		_ = reader.Close()
		_ = writer.Close()
	})
	flag.CommandLine = flag.NewFlagSet("build-tool-test", flag.ContinueOnError)
	os.Args = []string{
		"build-tool", "-root", root, "-force", "-jobs", "2",
		"-validate-build-files=false", "-ci-gates=",
		"-show-success-output", "go/demo",
	}
	os.Stdout = writer

	code := runWithPackageHasher(func(discovery.Package) (string, error) { return "fixture-hash", nil })
	if err := writer.Close(); err != nil {
		t.Fatal(err)
	}
	os.Stdout = originalStdout
	output, err := io.ReadAll(reader)
	if err != nil {
		t.Fatal(err)
	}
	got := string(output)
	if code != 1 {
		t.Fatalf("exit code = %d, want 1 for unrelated failing package; output=%q", code, got)
	}
	reportEnd := strings.Index(got, "Total:")
	selectedOutput := strings.Index(got, "--- SUCCESS OUTPUT: go/demo stdout ---")
	if reportEnd < 0 || selectedOutput <= reportEnd {
		t.Fatalf("selected payload did not follow the normal report: %q", got)
	}
	for _, payload := range []string{"selected-stdout", "selected-stderr"} {
		if count := strings.Count(got, payload); count != 1 {
			t.Fatalf("selected payload %q appeared %d times, want once: %q", payload, count, got)
		}
	}
	if count := strings.Count(got, "failure-sentinel"); count != 1 {
		t.Fatalf("existing failure output appeared %d times, want once: %q", count, got)
	}
}

func TestCacheHashRootsFollowKnownAffectedExecutionPackages(t *testing.T) {
	t.Run("hashes cross-language providers but skips unrelated poison", func(t *testing.T) {
		root := t.TempDir()
		planPath := writeIncrementalHashPlan(t, root, []string{"go/app"}, false)
		cachePath := filepath.Join(root, "cache.json")
		oldEntries := map[string]cache.Entry{
			"python/mid": {
				PackageHash: "prior-python-package",
				DepsHash:    "prior-python-deps",
				LastBuilt:   "2026-01-02T03:04:05Z",
				Status:      "success",
			},
			"go/unrelated": {
				PackageHash: "prior-unrelated-package",
				DepsHash:    "prior-unrelated-deps",
				LastBuilt:   "2026-01-02T03:04:05Z",
				Status:      "success",
			},
		}
		writeTestCache(t, cachePath, oldEntries)

		code, calls, results := runIncrementalHashPlan(t, root, planPath, cachePath, nil, func(pkg discovery.Package) (string, error) {
			if pkg.Name == "go/unrelated" {
				return "", errors.New("unrelated package must not be hashed")
			}
			return "hash:" + pkg.Name, nil
		})
		if code != 0 {
			t.Fatalf("CLI exit code = %d, want 0", code)
		}
		wantCalls := []string{"go/app", "rust/base", "python/mid"}
		if !equalStrings(calls, wantCalls) {
			t.Fatalf("hasher calls = %v, want %v", calls, wantCalls)
		}
		if results == nil || results.Schema != kilnResultsSchema {
			t.Fatalf("results document = %#v, want schema %q", results, kilnResultsSchema)
		}
		statuses := make(map[string]string, len(results.Packages))
		for _, result := range results.Packages {
			statuses[result.Package] = result.Status
		}
		wantStatuses := map[string]string{
			"code/packages/go/app":       "built",
			"code/packages/rust/base":    "skipped",
			"code/packages/python/mid":   "skipped",
			"code/packages/go/unrelated": "skipped",
		}
		if !reflect.DeepEqual(statuses, wantStatuses) {
			t.Fatalf("reported statuses = %v, want %v", statuses, wantStatuses)
		}

		var persisted map[string]cache.Entry
		data, err := os.ReadFile(cachePath)
		if err != nil {
			t.Fatal(err)
		}
		if err := json.Unmarshal(data, &persisted); err != nil {
			t.Fatal(err)
		}
		for name, prior := range oldEntries {
			if got := persisted[name]; got != prior {
				t.Errorf("persisted skipped cache entry %q = %#v, want unchanged %#v", name, got, prior)
			}
		}
		app := persisted["go/app"]
		if app.PackageHash != "hash:go/app" || app.Status != "success" {
			t.Fatalf("persisted app cache entry = %#v, want package hash and success status", app)
		}
		graph := incrementalHashFixtureGraph()
		wantDepsHash, err := hasher.HashDeps("go/app", graph, map[string]string{
			"go/app":     "hash:go/app",
			"rust/base":  "hash:rust/base",
			"python/mid": "hash:python/mid",
		})
		if err != nil {
			t.Fatal(err)
		}
		if app.DepsHash != wantDepsHash {
			t.Fatalf("persisted app deps hash = %q, want %q", app.DepsHash, wantDepsHash)
		}
	})

	t.Run("known empty affected set hashes nothing", func(t *testing.T) {
		root := t.TempDir()
		planPath := writeIncrementalHashPlan(t, root, []string{}, false)
		code, calls, results := runIncrementalHashPlan(t, root, planPath, filepath.Join(root, "cache.json"), nil, func(pkg discovery.Package) (string, error) {
			return "", errors.New("empty affected set must not hash packages")
		})
		if code != 0 || len(calls) != 0 {
			t.Fatalf("empty selection: exit=%d, hasher calls=%v; want success without hashing", code, calls)
		}
		if results == nil || len(results.Packages) != len(incrementalHashPackages) {
			t.Fatalf("empty selection results = %#v, want all packages reported", results)
		}
		for _, result := range results.Packages {
			if result.Status != "skipped" {
				t.Errorf("empty selection status for %s = %q, want skipped", result.Package, result.Status)
			}
		}
	})

	t.Run("selected root and provider hash failures stop the CLI", func(t *testing.T) {
		for _, failName := range []string{"go/app", "python/mid"} {
			t.Run(failName, func(t *testing.T) {
				root := t.TempDir()
				planPath := writeIncrementalHashPlan(t, root, []string{"go/app"}, false)
				code, calls, results := runIncrementalHashPlan(t, root, planPath, filepath.Join(root, "cache.json"), nil, func(pkg discovery.Package) (string, error) {
					if pkg.Name == failName {
						return "", errors.New("selected input unavailable")
					}
					return "hash:" + pkg.Name, nil
				})
				if code != 2 {
					t.Fatalf("hash failure exit code = %d, want 2 (calls %v)", code, calls)
				}
				if results != nil {
					t.Fatalf("results were emitted after a hash failure: %#v", results)
				}
			})
		}
	})

	t.Run("nil affected set retains full fallback hashing", func(t *testing.T) {
		root := t.TempDir()
		planPath := writeIncrementalHashPlan(t, root, nil, false)
		code, calls, _ := runIncrementalHashPlan(t, root, planPath, filepath.Join(root, "cache.json"), nil, func(pkg discovery.Package) (string, error) {
			if pkg.Name == "go/unrelated" {
				return "", errors.New("fallback must include every execution root")
			}
			return "hash:" + pkg.Name, nil
		})
		if code != 2 || !equalStrings(calls, []string{"go/app", "rust/base", "python/mid", "go/unrelated"}) {
			t.Fatalf("nil fallback: exit=%d, hasher calls=%v; want all roots then fail", code, calls)
		}
	})

	t.Run("force retains full hashing despite a narrow plan set", func(t *testing.T) {
		root := t.TempDir()
		planPath := writeIncrementalHashPlan(t, root, []string{"go/app"}, false)
		code, calls, _ := runIncrementalHashPlan(t, root, planPath, filepath.Join(root, "cache.json"), []string{"-force"}, func(pkg discovery.Package) (string, error) {
			if pkg.Name == "go/unrelated" {
				return "", errors.New("force must include every execution root")
			}
			return "hash:" + pkg.Name, nil
		})
		if code != 2 || !equalStrings(calls, []string{"go/app", "rust/base", "python/mid", "go/unrelated"}) {
			t.Fatalf("forced fallback: exit=%d, hasher calls=%v; want all roots then fail", code, calls)
		}
	})

	t.Run("language filter still hashes cross-language providers", func(t *testing.T) {
		root := t.TempDir()
		planPath := writeIncrementalHashPlan(t, root, []string{"go/app"}, false)
		code, calls, _ := runIncrementalHashPlan(t, root, planPath, filepath.Join(root, "cache.json"), []string{"-language=go"}, func(pkg discovery.Package) (string, error) {
			return "hash:" + pkg.Name, nil
		})
		if code != 0 {
			t.Fatalf("language-filtered CLI exit code = %d, want 0", code)
		}
		wantCalls := []string{"go/app", "rust/base", "python/mid"}
		if !equalStrings(calls, wantCalls) {
			t.Fatalf("language-filtered hasher calls = %v, want providers from full graph %v", calls, wantCalls)
		}
	})
}

var incrementalHashPackages = []plan.PackageEntry{
	{Name: "go/app", RelPath: "code/packages/go/app", Language: "go", BuildCommands: []string{"echo built"}},
	{Name: "rust/base", RelPath: "code/packages/rust/base", Language: "rust", BuildCommands: []string{"echo built"}},
	{Name: "python/mid", RelPath: "code/packages/python/mid", Language: "python", BuildCommands: []string{"echo built"}},
	{Name: "go/unrelated", RelPath: "code/packages/go/unrelated", Language: "go", BuildCommands: []string{"echo built"}},
}

func writeIncrementalHashPlan(t *testing.T, root string, affected []string, force bool) string {
	t.Helper()

	packages := append([]plan.PackageEntry(nil), incrementalHashPackages...)
	for _, pkg := range packages {
		packageDir := filepath.Join(root, filepath.FromSlash(pkg.RelPath))
		if err := os.MkdirAll(packageDir, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(packageDir, "BUILD"), []byte("echo built\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}

	buildPlan := &plan.BuildPlan{
		DiffBase:         "fixture",
		Force:            force,
		AffectedPackages: affected,
		Packages:         packages,
		DependencyEdges: [][2]string{
			{"rust/base", "python/mid"},
			{"python/mid", "go/app"},
		},
		LanguagesNeeded: map[string]bool{},
	}
	path := filepath.Join(root, "build-plan.json")
	if err := plan.Write(buildPlan, path, writeBounded); err != nil {
		t.Fatal(err)
	}
	return path
}

func runIncrementalHashPlan(
	t *testing.T,
	root, planPath, cachePath string,
	extraArgs []string,
	hashPackage func(discovery.Package) (string, error),
) (int, []string, *kilnLegacyResults) {
	t.Helper()

	resultsPath := filepath.Join(root, "results.json")
	args := []string{
		"build-tool",
		"-root", root,
		"-plan-file", planPath,
		"-validate-build-files=false",
		"-cache-file", cachePath,
		"-emit-results", resultsPath,
		"-jobs=1",
		"-command-timeout=0",
	}
	args = append(args, extraArgs...)

	originalArgs, originalFlags, originalStdout, originalStderr := os.Args, flag.CommandLine, os.Stdout, os.Stderr
	originalExecWrapper := executor.ExecWrapper
	originalExecWrapperRepoRoot := executor.ExecWrapperRepoRoot
	originalPruneLeafCargoTargets := executor.PruneLeafCargoTargets
	originalCommandTimeout := executor.CommandTimeout
	originalRootContext := executor.RootContext
	originalPlanClosedLanguage, originalShardWeights := planClosedLanguage, shardWeights
	devnull, err := os.OpenFile(os.DevNull, os.O_WRONLY, 0)
	if err != nil {
		t.Fatal(err)
	}
	defer func() {
		os.Args, flag.CommandLine, os.Stdout, os.Stderr = originalArgs, originalFlags, originalStdout, originalStderr
		executor.ExecWrapper = originalExecWrapper
		executor.ExecWrapperRepoRoot = originalExecWrapperRepoRoot
		executor.PruneLeafCargoTargets = originalPruneLeafCargoTargets
		executor.CommandTimeout = originalCommandTimeout
		executor.RootContext = originalRootContext
		planClosedLanguage, shardWeights = originalPlanClosedLanguage, originalShardWeights
		devnull.Close()
	}()
	flag.CommandLine = flag.NewFlagSet("build-tool-incremental-hash-test", flag.ContinueOnError)
	flag.CommandLine.SetOutput(io.Discard)
	os.Args = args
	os.Stdout, os.Stderr = devnull, devnull

	calls := make([]string, 0, len(incrementalHashPackages))
	code := runWithPackageHasher(func(pkg discovery.Package) (string, error) {
		calls = append(calls, pkg.Name)
		return hashPackage(pkg)
	})

	data, readErr := os.ReadFile(resultsPath)
	if os.IsNotExist(readErr) {
		return code, calls, nil
	}
	if readErr != nil {
		t.Fatal(readErr)
	}
	var results kilnLegacyResults
	if err := json.Unmarshal(data, &results); err != nil {
		t.Fatal(err)
	}
	return code, calls, &results
}

func writeTestCache(t *testing.T, path string, entries map[string]cache.Entry) {
	t.Helper()
	data, err := json.Marshal(entries)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, data, 0o644); err != nil {
		t.Fatal(err)
	}
}

func incrementalHashFixtureGraph() *directedgraph.Graph {
	graph := directedgraph.New()
	for _, pkg := range incrementalHashPackages {
		graph.AddNode(pkg.Name)
	}
	graph.AddEdge("rust/base", "python/mid")
	graph.AddEdge("python/mid", "go/app")
	return graph
}

func equalStrings(left, right []string) bool {
	if len(left) != len(right) {
		return false
	}
	for index := range left {
		if left[index] != right[index] {
			return false
		}
	}
	return true
}

func TestFormatHashPackageErrorEscapesControlCharacters(t *testing.T) {
	got := formatHashPackageError("go/demo\n::error::forged\t\x1b")
	want := `Error: HASH_PACKAGE_FAILED "go/demo\n::error::forged\t\x1b"`
	if got != want {
		t.Fatalf("hash failure diagnostic = %q, want %q", got, want)
	}
	if strings.ContainsAny(got, "\n\r\t\x1b") {
		t.Fatalf("hash failure diagnostic contains a raw control character: %q", got)
	}
}
