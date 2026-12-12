package main

import (
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/resolver"
)

func TestGMNAAGoFixtureSelectsOnlyItsNativeProfile(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/gmnaa-io-batch-monitor", Language: "go"},
		{Name: "go/os-architecture-simulator", Language: "go"},
		{Name: "python/process-table", Language: "python"},
		{Name: "typescript/process-table", Language: "typescript"},
		{Name: "typescript/os-architecture-simulator", Language: "typescript"},
	}
	want := map[string]bool{"go/gmnaa-io-batch-monitor": true}
	for _, input := range []string{gmnaaBatchFixturePath, gmnaaGoReplayPath} {
		for _, language := range []string{"all", "go"} {
			selected, err := repositoryInputConsumersForChange([]string{input}, packages, language)
			if err != nil || !reflect.DeepEqual(selected, want) {
				t.Errorf("%s (%s) selected %v, err %v; want %v", input, language, selected, err, want)
			}
		}
		for _, language := range []string{"python", "typescript", "rust"} {
			selected, err := repositoryInputConsumersForChange([]string{input}, packages, language)
			if err != nil || len(selected) != 0 {
				t.Errorf("%s (%s) selected %v, err %v; want none", input, language, selected, err)
			}
		}
	}
	for _, lookalike := range []string{
		gmnaaBatchFixturePath + ".bak",
		"code/specs/fixtures/gmnaa-batch-monitor-v1/schema.json",
		"code/specs/fixtures/gmnaa-batch-monitor-v1/README.md",
		"code/specs/fixtures/gmnaa-batch-monitor-v10/batches.json",
		"code/specs/HOS05-gmnaa-io-batch-monitor.md",
		"code/specs/fixtures/gmnaa-batch-monitor-v1/test-adapters/go",
		`code\specs\fixtures\gmnaa-batch-monitor-v1\batches.json`,
	} {
		if isGoGMNAABatchMonitorFixtureInput(lookalike) {
			t.Errorf("predicate accepted lookalike %q", lookalike)
		}
		selected, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", lookalike, selected, err)
		}
	}
	if _, err := repositoryInputConsumersForChange([]string{gmnaaBatchFixturePath}, packages[1:], "all"); err == nil {
		t.Fatal("an exact fixture change without its discovered Go package must fail closed")
	}
	if got := repositoryInputsForPackage("go/gmnaa-io-batch-monitor"); !reflect.DeepEqual(got, []string{gmnaaBatchFixturePath, gmnaaGoReplayPath}) {
		t.Fatalf("fallback hash inputs = %v", got)
	}
	if got := repositoryInputsForPackage("go/gmnaa-io-batch-monitor-extra"); len(got) != 0 {
		t.Fatalf("unrecognized package ID has inputs %v", got)
	}
	exported := repositoryInputsByPackage()["go/gmnaa-io-batch-monitor"]
	if exported == nil || !reflect.DeepEqual(exported.paths, []string{gmnaaBatchFixturePath, gmnaaGoReplayPath}) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Kiln input export = %#v; want exactly the fixture and replay adapter", exported)
	}
}

func TestGMNAAGoFixtureInputsChangeOnlyItsFallbackHash(t *testing.T) {
	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "go", "gmnaa-io-batch-monitor")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "profile.go"), []byte("package gmnaamonitor\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	inputs := repositoryInputsForPackage("go/gmnaa-io-batch-monitor")
	for _, input := range inputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "go/gmnaa-io-batch-monitor", Language: "go", Path: packageRoot}
	for _, input := range inputs {
		before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		if before == after {
			t.Errorf("editing declared input %s did not change the package hash", input)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for _, unread := range []string{
		"code/specs/fixtures/gmnaa-batch-monitor-v1/schema.json",
		"code/specs/fixtures/gmnaa-batch-monitor-v1/README.md",
		"code/specs/HOS05-gmnaa-io-batch-monitor.md",
	} {
		path := filepath.Join(root, filepath.FromSlash(unread))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		if before != after {
			t.Errorf("editing unconsumed %s changed the package hash", unread)
		}
	}
}

func TestGMNAAGoModuleAndBuildFrontsAreDiscovered(t *testing.T) {
	_, sourcePath, _, ok := runtime.Caller(0)
	if !ok {
		t.Fatal("locate route test source")
	}
	root := filepath.Clean(filepath.Join(filepath.Dir(sourcePath), "..", "..", "..", ".."))
	codeRoot := filepath.Join(root, "code")
	packages, err := discovery.DiscoverPackagesAllPlatforms(codeRoot)
	if err != nil {
		t.Fatal(err)
	}
	var profile, osProfile discovery.Package
	for _, pkg := range packages {
		switch pkg.Name {
		case "go/gmnaa-io-batch-monitor":
			profile = pkg
		case "go/os-architecture-simulator":
			osProfile = pkg
		}
	}
	if profile.Name == "" || profile.Language != "go" || osProfile.Name == "" {
		t.Fatalf("discovery omitted expected Go package identities: profile=%#v os=%#v", profile, osProfile)
	}
	for _, platform := range []struct{ goos, want string }{
		{"linux", "BUILD"}, {"darwin", "BUILD"}, {"windows", "BUILD_windows"},
	} {
		got := discovery.GetBuildFileForPlatform(profile.Path, platform.goos)
		if filepath.Base(got) != platform.want {
			t.Errorf("%s BUILD front = %q, want %q", platform.goos, filepath.Base(got), platform.want)
		}
	}
	graph, err := resolver.ResolveDependencies([]discovery.Package{osProfile, profile})
	if err != nil {
		t.Fatal(err)
	}
	if !graph.HasEdge("go/os-architecture-simulator", "go/gmnaa-io-batch-monitor") {
		t.Fatalf("go.mod local HOS03 dependency did not produce its graph edge: %v", graph.Edges())
	}
}
