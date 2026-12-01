package main

import (
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestGoVirtualIOFixtureRoutesOnlyItsExactNativeConsumer(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/os-architecture-simulator", Language: "go"},
		{Name: "python/os-architecture-simulator", Language: "python"},
		{Name: "typescript/os-architecture-simulator", Language: "typescript"},
		{Name: "typescript/programs/unix-history-simulator", Language: "typescript"},
		{Name: "go/adjacent", Language: "go"},
	}
	inputs := []string{virtualIOFixturePath, virtualIOGoReplayPath}
	wantGo := map[string]bool{"go/os-architecture-simulator": true}
	for _, changed := range inputs {
		for _, language := range []string{"all", "go"} {
			selected, err := repositoryInputConsumersForChange([]string{changed}, packages, language)
			if err != nil || !reflect.DeepEqual(selected, wantGo) {
				t.Errorf("%s (%s) selected %v, err %v; want %v", changed, language, selected, err, wantGo)
			}
		}
		for _, language := range []string{"python", "typescript"} {
			selected, err := repositoryInputConsumersForChange([]string{changed}, packages, language)
			if err != nil || len(selected) != 0 {
				t.Errorf("%s (%s) selected %v, err %v; want none", changed, language, selected, err)
			}
		}
	}
	selected, err := repositoryInputConsumersForChange(
		[]string{osArchitectureProfilesPath, virtualIOFixturePath}, packages, "all",
	)
	wantCombined := map[string]bool{
		"go/os-architecture-simulator":               true,
		"python/os-architecture-simulator":           true,
		"typescript/os-architecture-simulator":       true,
		"typescript/programs/unix-history-simulator": true,
	}
	if err != nil || !reflect.DeepEqual(selected, wantCombined) {
		t.Fatalf("profile plus virtual-I/O change selected %v, err %v; want %v", selected, err, wantCombined)
	}

	for _, lookalike := range []string{
		virtualIOFixturePath + ".bak",
		"code/specs/fixtures/virtual-io-v1/README.md",
		"code/specs/fixtures/virtual-io-v1/cases.schema.json",
		"code/specs/fixtures/virtual-io-v10/cases.json",
		"code/specs/fixtures/virtual-io-v1/test-adapters/go",
		virtualIOGoReplayPath + ".bak",
		`code\specs\fixtures\virtual-io-v1\cases.json`,
	} {
		if isGoVirtualIOFixtureInput(lookalike) {
			t.Errorf("predicate accepted lookalike %q", lookalike)
		}
		selected, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", lookalike, selected, err)
		}
	}
	if selected, err := repositoryInputConsumersForChange([]string{virtualIOFixturePath}, packages[1:], "all"); err == nil || len(selected) != 0 {
		t.Fatalf("missing Go consumer did not fail closed: selected %v, err %v", selected, err)
	}
	if got := repositoryInputsForPackage("go/os-architecture-simulator"); !reflect.DeepEqual(got, []string{
		osArchitectureProfilesPath, osArchitectureGoConformancePath,
		virtualIOFixturePath, virtualIOGoReplayPath,
	}) {
		t.Fatalf("Go package cache inputs = %v", got)
	}
	exported := repositoryInputsByPackage()["go/os-architecture-simulator"]
	if exported == nil || !reflect.DeepEqual(exported.paths, []string{
		osArchitectureProfilesPath, osArchitectureGoConformancePath,
		virtualIOFixturePath, virtualIOGoReplayPath,
	}) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Go Kiln input export = %#v", exported)
	}
	if got := repositoryInputsForPackage("python/os-architecture-simulator"); !reflect.DeepEqual(got, []string{
		osArchitectureProfilesPath, osArchitecturePythonVerifyPath,
	}) {
		t.Fatalf("Python package inputs changed unexpectedly: %v", got)
	}
	if got := repositoryInputsForPackage("typescript/os-architecture-simulator"); len(got) != 6 {
		t.Fatalf("TypeScript package inputs changed unexpectedly: %v", got)
	}
}

func TestGoVirtualIOInputsChangeOnlyTheirFallbackHash(t *testing.T) {
	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "go", "os-architecture-simulator")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "core.go"), []byte("package simulator\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	inputs := repositoryInputsForPackage("go/os-architecture-simulator")
	for _, input := range inputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "go/os-architecture-simulator", Language: "go", Path: packageRoot}
	for _, input := range []string{virtualIOFixturePath, virtualIOGoReplayPath} {
		before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatalf("hash before editing %s: %v", input, err)
		}
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatalf("hash after editing %s: %v", input, err)
		}
		if before == after {
			t.Errorf("editing declared Go input %s did not change package hash", input)
		}
	}

	// The adjacent schema and prose are not read by the package BUILD adapter.
	for _, unread := range []string{
		"code/specs/fixtures/virtual-io-v1/cases.schema.json",
		"code/specs/fixtures/virtual-io-v1/README.md",
	} {
		path := filepath.Join(root, filepath.FromSlash(unread))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	for _, unread := range []string{
		"code/specs/fixtures/virtual-io-v1/cases.schema.json",
		"code/specs/fixtures/virtual-io-v1/README.md",
	} {
		path := filepath.Join(root, filepath.FromSlash(unread))
		if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if before != after {
		t.Fatal("editing unconsumed virtual-I/O schema or README changed Go package hash")
	}
}

func TestGoVirtualIOReplayExistsInBothPhysicalBuildFronts(t *testing.T) {
	root := findRepoRoot("")
	packageRoot := filepath.Join(root, "code", "packages", "go", "os-architecture-simulator")
	command := "go run ../../../specs/fixtures/virtual-io-v1/test-adapters/go/replay.go"
	for _, platform := range []string{"linux", "darwin", "windows"} {
		buildFile := discovery.GetBuildFileForPlatform(packageRoot, platform)
		if buildFile == "" {
			t.Fatalf("no Go OS architecture BUILD front for %s", platform)
		}
		content, err := os.ReadFile(buildFile)
		if err != nil {
			t.Fatalf("read %s: %v", buildFile, err)
		}
		found := false
		for _, line := range strings.Split(string(content), "\n") {
			if strings.TrimSpace(line) == command {
				found = true
				break
			}
		}
		if !found {
			t.Errorf("%s does not run the virtual-I/O replay command", buildFile)
		}
	}
}
