package main

import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"

	directedgraph "github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/plan"
)

// The real Haskell manifests have graph -> directed-graph -> build-tool.
// Keep that BUILD closure visible in the emitted plan while checking that a
// source edit to the graph does not select unrelated Unicode jobs.
func TestUnicode17NormalPlanKeepsBuildClosureWithoutJobFanout(t *testing.T) {
	root := t.TempDir()
	paths := []struct{ name, rel string }{
		{"haskell/graph", "code/packages/haskell/graph"},
		{"haskell/directed-graph", "code/packages/haskell/directed-graph"},
		{"haskell/programs/build-tool", "code/programs/haskell/build-tool"},
	}
	packages := make([]discovery.Package, 0, len(paths))
	graph := directedgraph.New()
	for _, item := range paths {
		graph.AddNode(item.name)
		packages = append(packages, discovery.Package{Name: item.name, Path: filepath.Join(root, filepath.FromSlash(item.rel)), Language: "haskell"})
	}
	graph.AddEdge(paths[0].name, paths[1].name)
	graph.AddEdge(paths[1].name, paths[2].name)
	changed := map[string]bool{paths[0].name: true}
	affected := affectedForGraph(graph, changed, nil, false)
	if !affected[paths[2].name] {
		t.Fatal("Graph change lost the genuine Haskell build-tool BUILD dependency")
	}
	registry := filepath.Join(toolchainFixtureRepoRoot(t), "code", "specs", "data", "ci-gates.json")
	output := filepath.Join(root, "plan.json")
	files := []string{"code/packages/haskell/graph/src/Graph.hs"}
	if code := emitBuildPlan(packages, graph, affected, changed, files, false, nil, "origin/main", root, output, false, 0, false, registry, "all"); code != 0 {
		t.Fatalf("normal emitted plan exit %d", code)
	}
	data, err := os.ReadFile(output)
	if err != nil {
		t.Fatal(err)
	}
	var built plan.BuildPlan
	if err := json.Unmarshal(data, &built); err != nil {
		t.Fatal(err)
	}
	if built.Force || len(built.AffectedPackages) != 3 {
		t.Fatalf("Graph edit plan force=%t affected=%v, want the three-package BUILD chain", built.Force, built.AffectedPackages)
	}
	for _, runtime := range []string{"elixir", "lua", "perl", "haskell", "swift", "dart"} {
		id := "unicode17-" + runtime + "-conformance"
		if built.CIJobs[id] {
			t.Errorf("Graph-only normal plan selected unrelated %s", id)
		}
	}
	// These paths need not exist in the disposable checkout: git diff reports
	// deleted and renamed old names too. The normal emitted plan must still
	// select their readers from the path identity alone.
	for _, path := range []string{
		"code/programs/elixir/build-tool/lib/build_tool/tracked_artifact_unicode17.ex",
		"code/programs/lua/build-tool/lib/build_tool/tracked_artifact_unicode17.lua",
		"code/programs/perl/build-tool/lib/CodingAdventures/BuildTool/TrackedArtifactUnicode17.pm",
		"code/programs/haskell/build-tool/src/TrackedArtifactUnicode17.hs",
		"code/programs/swift/build-tool/Sources/BuildToolCore/TrackedArtifactUnicode17.swift",
		"code/programs/dart/build-tool/lib/src/tracked_artifact_unicode17.dart",
		"code/scripts/generate_tracked_artifact_unicode17.py",
		"code/specs/fixtures/build-tool-v1/UNICODE-LICENSE.txt",
	} {
		if code := emitBuildPlan(packages, graph, map[string]bool{}, map[string]bool{}, []string{path}, false, nil, "origin/main", root, output, false, 0, false, registry, "all"); code != 0 {
			t.Fatalf("normal emitted plan for %s exit %d", path, code)
		}
		data, err := os.ReadFile(output)
		if err != nil {
			t.Fatal(err)
		}
		if err := json.Unmarshal(data, &built); err != nil {
			t.Fatal(err)
		}
		for _, runtime := range []string{"elixir", "lua", "perl", "haskell", "swift", "dart"} {
			id := "unicode17-" + runtime + "-conformance"
			if !built.CIJobs[id] {
				t.Errorf("normal plan for %s omitted %s", path, id)
			}
		}
	}
}
