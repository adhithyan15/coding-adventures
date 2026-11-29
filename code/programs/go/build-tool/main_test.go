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
	"runtime"
	"strings"
	"testing"

	directedgraph "github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/cigates"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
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

	persisted, err := plan.Read(outputPath)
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
		if code != 1 || !strings.Contains(string(stderr), "PR shard workers are Linux-only (got "+runtime.GOOS+")") {
			t.Fatalf("non-Linux PR shard worker: exit %d, stderr %q", code, stderr)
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
