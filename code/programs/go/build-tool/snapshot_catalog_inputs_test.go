package main

import (
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/plan"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/resolver"
)

// Literal expectations are independent of the production selector/path helper.
var snapshotCatalogExpectedInputs = []string{
	"code/packages/typescript/capability-registry/package-lock.json",
	"code/packages/typescript/capability-registry/package.json",
	"code/packages/typescript/capability-registry/required_capabilities.json",
	"code/packages/typescript/capability-registry/src/bytes.ts",
	"code/packages/typescript/capability-registry/src/errors.ts",
	"code/packages/typescript/capability-registry/src/host.ts",
	"code/packages/typescript/capability-registry/src/index.ts",
	"code/packages/typescript/capability-registry/src/internal.ts",
	"code/packages/typescript/capability-registry/tsconfig.json",
	"code/specs/schemas/capability_operations.schema.json",
	"code/specs/schemas/capability_operations.v1.json",
}

func TestSnapshotCatalogConsumerUsesActualDiscoveredIdentity(t *testing.T) {
	root := findRepoRoot("")
	packages, err := discovery.DiscoverPackages(filepath.Join(root, "code/packages/typescript"))
	if err != nil {
		t.Fatal(err)
	}
	found := 0
	for _, pkg := range packages {
		if pkg.Name == "typescript/capability-ts-generator" {
			found++
			if pkg.Language != "typescript" || pkg.Path != filepath.Join(root, "code/packages/typescript/capability-ts-generator") {
				t.Fatalf("unexpected discovered identity: %+v", pkg)
			}
		}
	}
	if found != 1 {
		t.Fatalf("discovered consumer count %d, want one", found)
	}
	selected, err := repositoryInputConsumersForChange(snapshotCatalogExpectedInputs, packages, "typescript")
	if err != nil || !reflect.DeepEqual(selected, map[string]bool{"typescript/capability-ts-generator": true}) {
		t.Fatalf("actual discovery selected %v, error %v", selected, err)
	}
}

func TestSnapshotCatalogExactSelectionAndOwnedPaths(t *testing.T) {
	packages := []discovery.Package{{Name: "typescript/capability-ts-generator", Language: "typescript"},
		{Name: "typescript/unrelated", Language: "typescript"}}
	for _, input := range snapshotCatalogExpectedInputs {
		for _, language := range []string{"all", "typescript"} {
			got, err := repositoryInputConsumersForChange([]string{input}, packages, language)
			if err != nil || !reflect.DeepEqual(got, map[string]bool{"typescript/capability-ts-generator": true}) {
				t.Fatalf("%s/%s selected %v, error %v", input, language, got, err)
			}
		}
		if got, err := repositoryInputConsumersForChange([]string{input}, packages, "python"); err != nil || len(got) != 0 {
			t.Fatalf("python selected %v, error %v", got, err)
		}
		if _, err := repositoryInputConsumersForChange([]string{input}, packages[1:], "all"); err == nil {
			t.Fatal("missing exact consumer was silently skipped")
		}
	}
	for _, input := range []string{
		"code/specs/schemas/capability_operations.v10.json", "code/specs/schemas/capability_operations.v1.json.bak",
		"code/specs/schemas/capability_operations.v1.json/child", "nested/code/specs/schemas/capability_operations.v1.json",
		`code\specs\schemas\capability_operations.v1.json`, "code/specs/schemas/required_capabilities.schema.json",
		"code/specs/schemas", "code/specs/schemas/Capability_operations.v1.json",
	} {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "typescript")
		if err != nil || len(got) != 0 {
			t.Fatalf("lookalike %q selected %v, error %v", input, got, err)
		}
	}
	// Exact raw paths include deleted inputs; near misses never normalize to one.
	for _, input := range snapshotCatalogExpectedInputs {
		for _, near := range []string{input + ".bak", input + "/child", "nested/" + input} {
			got, err := repositoryInputConsumersForChange([]string{near}, packages, "typescript")
			if err != nil || len(got) != 0 {
				t.Fatalf("registry lookalike %q selected %v: %v", near, got, err)
			}
		}
	}
	paths := repositoryInputsForPackage("typescript/capability-ts-generator")
	if !reflect.DeepEqual(paths, snapshotCatalogExpectedInputs) {
		t.Fatalf("cache paths %v, want %v", paths, snapshotCatalogExpectedInputs)
	}
	paths[0] = "caller-owned-change"
	if !reflect.DeepEqual(repositoryInputsForPackage("typescript/capability-ts-generator"), snapshotCatalogExpectedInputs) {
		t.Fatal("returned path slice leaked mutation into future inputs")
	}
}

// All input/hash mutations occur under this owned fixture, never the real repo.
func snapshotCatalogWorld(t *testing.T) (string, discovery.Package) {
	t.Helper()
	root := t.TempDir()
	pkg := discovery.Package{Name: "typescript/capability-ts-generator", Language: "typescript",
		Path: filepath.Join(root, "code/packages/typescript/capability-ts-generator")}
	files := map[string]string{
		"code/packages/typescript/capability-ts-generator/BUILD":        "npm run test\n",
		"code/packages/typescript/capability-ts-generator/package.json": `{"name":"@coding-adventures/capability-ts-generator","version":"0.2.0","type":"module","dependencies":{}}`,
		"code/packages/typescript/capability-ts-generator/src/index.ts": "export {};\n",
		"code/specs/schemas/capability_operations.schema.json":          "schema-a", "code/specs/schemas/capability_operations.v1.json": "catalog-a",
	}
	// Every added cross-package file exists before the baseline is computed.
	for _, path := range snapshotCatalogExpectedInputs {
		if _, exists := files[path]; !exists {
			files[path] = "registry-a"
		}
	}
	for path, content := range files {
		absolute := filepath.Join(root, filepath.FromSlash(path))
		if err := os.MkdirAll(filepath.Dir(absolute), 0o700); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(absolute, []byte(content), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	return root, pkg
}

func TestSnapshotCatalogFallbackHashTracksEveryExactFileAndRefusesMissingOrDirectory(t *testing.T) {
	root, pkg := snapshotCatalogWorld(t)
	baseline, err := hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(pkg.Name))
	if err != nil {
		t.Fatal(err)
	}
	for _, input := range snapshotCatalogExpectedInputs {
		absolute := filepath.Join(root, filepath.FromSlash(input))
		original, err := os.ReadFile(absolute)
		if err != nil {
			t.Fatal(err)
		}
		changed := append([]byte(nil), original...)
		changed[0] = 'X'
		if err := os.WriteFile(absolute, changed, 0o600); err != nil {
			t.Fatal(err)
		}
		updated, err := hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(pkg.Name))
		if err != nil || updated == baseline {
			t.Fatalf("%s was not tracked: %v", input, err)
		}
		if err := os.WriteFile(absolute, original, 0o600); err != nil {
			t.Fatal(err)
		}
		restored, err := hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(pkg.Name))
		if err != nil || restored != baseline {
			t.Fatalf("%s restore mismatch: %v", input, err)
		}
		if err := os.Remove(absolute); err != nil {
			t.Fatal(err)
		}
		if _, err := hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(pkg.Name)); err == nil {
			t.Fatal("missing required file was omitted")
		}
		if err := os.Mkdir(absolute, 0o700); err != nil {
			t.Fatal(err)
		}
		if _, err := hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(pkg.Name)); err == nil {
			t.Fatal("directory substituted for exact file was accepted")
		}
		if err := os.Remove(absolute); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(absolute, original, 0o600); err != nil {
			t.Fatal(err)
		}
	}
}

func TestSnapshotCatalogGraphExportsOnlyExactInputFiles(t *testing.T) {
	root, pkg := snapshotCatalogWorld(t)
	graph, err := buildKilnLegacyGraph([]discovery.Package{pkg}, root)
	if err != nil {
		t.Fatal(err)
	}
	if len(graph.Packages) != 1 || graph.Packages[0].Name != pkg.Name ||
		!reflect.DeepEqual(graph.Packages[0].RepoInputs, snapshotCatalogExpectedInputs) {
		t.Fatalf("graph omitted or widened exact inputs: %+v", graph.Packages)
	}
}

func TestSnapshotCatalogPlanAddsPrerequisitesWithoutDependents(t *testing.T) {
	root, consumer := snapshotCatalogWorld(t)
	packages := []discovery.Package{consumer}
	for _, name := range []string{"pre", "dependent", "unrelated"} {
		pkg := discovery.Package{Name: "typescript/" + name, Language: "typescript",
			Path: filepath.Join(root, "code/packages/typescript", name)}
		if err := os.MkdirAll(pkg.Path, 0o700); err != nil {
			t.Fatal(err)
		}
		dependencies := map[string]string{}
		if name == "dependent" {
			dependencies["@coding-adventures/capability-ts-generator"] = "file:../capability-ts-generator"
		}
		data, err := json.Marshal(map[string]any{"name": "@coding-adventures/" + name, "version": "0.2.0", "dependencies": dependencies})
		if err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(pkg.Path, "package.json"), data, 0o600); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(pkg.Path, "BUILD"), []byte("npm run test\n"), 0o600); err != nil {
			t.Fatal(err)
		}
		packages = append(packages, pkg)
	}
	data := []byte(`{"name":"@coding-adventures/capability-ts-generator","version":"0.2.0","dependencies":{"@coding-adventures/pre":"file:../pre"}}`)
	if err := os.WriteFile(filepath.Join(consumer.Path, "package.json"), data, 0o600); err != nil {
		t.Fatal(err)
	}
	graph, err := resolver.ResolveDependencies(packages)
	if err != nil {
		t.Fatal(err)
	}
	selected, err := repositoryInputConsumersForChange(snapshotCatalogExpectedInputs, packages, "all")
	if err != nil {
		t.Fatal(err)
	}
	affected := withRepositoryInputConsumers(graph, map[string]bool{}, selected)
	want := []string{"typescript/capability-ts-generator", "typescript/pre"}
	if got := affectedListFromSet(affected); !reflect.DeepEqual(got, want) {
		t.Fatalf("affected %v, want prerequisites without dependents %v", got, want)
	}
	out := filepath.Join(root, "plan.json")
	if code := emitBuildPlan(packages, graph, affected, map[string]bool{}, snapshotCatalogExpectedInputs,
		false, nil, "origin/main", root, out, false, 0, false, "", "all"); code != 0 {
		t.Fatalf("plan exit %d", code)
	}
	raw, err := os.ReadFile(out)
	if err != nil {
		t.Fatal(err)
	}
	var planned plan.BuildPlan
	if err := json.Unmarshal(raw, &planned); err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(planned.AffectedPackages, want) {
		t.Fatalf("planned %v, want %v", planned.AffectedPackages, want)
	}
	for _, platform := range []string{"linux", "darwin", "windows"} {
		if got := planned.StateForPlatform(platform).AffectedPackages; !reflect.DeepEqual(got, want) {
			t.Fatalf("%s planned %v, want %v", platform, got, want)
		}
	}
}
