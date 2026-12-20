package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

// Literal expectations are independent of the production selector/path helper.
var snapshotCatalogExpectedInputs = []string{
	"code/specs/schemas/capability_operations.schema.json",
	"code/specs/schemas/capability_operations.v1.json",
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
		"code/packages/typescript/capability-ts-generator/BUILD": "npm run test\n",
		"code/packages/typescript/capability-ts-generator/package.json": `{"name":"@coding-adventures/capability-ts-generator","version":"0.2.0","type":"module","dependencies":{}}`,
		"code/packages/typescript/capability-ts-generator/src/index.ts": "export {};\n",
		snapshotCatalogExpectedInputs[0]: "schema-a", snapshotCatalogExpectedInputs[1]: "catalog-a",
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
		if err != nil { t.Fatal(err) }
		changed := append([]byte(nil), original...); changed[0] = 'X'
		if err := os.WriteFile(absolute, changed, 0o600); err != nil { t.Fatal(err) }
		updated, err := hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(pkg.Name))
		if err != nil || updated == baseline { t.Fatalf("%s was not tracked: %v", input, err) }
		if err := os.WriteFile(absolute, original, 0o600); err != nil { t.Fatal(err) }
		restored, err := hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(pkg.Name))
		if err != nil || restored != baseline { t.Fatalf("%s restore mismatch: %v", input, err) }
		if err := os.Remove(absolute); err != nil { t.Fatal(err) }
		if _, err := hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(pkg.Name)); err == nil {
			t.Fatal("missing required file was omitted")
		}
		if err := os.Mkdir(absolute, 0o700); err != nil { t.Fatal(err) }
		if _, err := hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(pkg.Name)); err == nil {
			t.Fatal("directory substituted for exact file was accepted")
		}
		if err := os.Remove(absolute); err != nil { t.Fatal(err) }
		if err := os.WriteFile(absolute, original, 0o600); err != nil { t.Fatal(err) }
	}
}

func TestSnapshotCatalogGraphExportsOnlyExactInputFiles(t *testing.T) {
	root, pkg := snapshotCatalogWorld(t)
	graph, err := buildKilnLegacyGraph([]discovery.Package{pkg}, root)
	if err != nil { t.Fatal(err) }
	if len(graph.Packages) != 1 || graph.Packages[0].Name != pkg.Name ||
		!reflect.DeepEqual(graph.Packages[0].RepoInputs, snapshotCatalogExpectedInputs) {
		t.Fatalf("graph omitted or widened exact inputs: %+v", graph.Packages)
	}
}
