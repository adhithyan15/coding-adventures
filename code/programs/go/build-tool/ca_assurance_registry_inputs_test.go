package main

import (
	"bytes"
	"os"
	"path"
	"path/filepath"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func makeCaAssuranceHashFixture(t *testing.T) (string, discovery.Package) {
	t.Helper()
	root := t.TempDir()
	packageRoot := filepath.Join(root, "code/packages/rust/ca-assurance-report")
	writeCaAssurancePackage(t, packageRoot, "ca-assurance-report")
	for _, input := range caAssuranceReporterFileInputs() {
		if input == caAssuranceCompileInputPath {
			copyCanonicalRegistry(t, root)
			continue
		}
		writeCaAssuranceFixtureFile(t, root, input)
	}
	for _, tree := range caAssuranceReporterTreeInputs() {
		treeRoot := filepath.Join(root, filepath.FromSlash(tree))
		if err := os.MkdirAll(treeRoot, 0o755); err != nil {
			t.Fatal(err)
		}
		writeCaAssuranceFixtureFile(t, root, tree+"/fixture.txt")
	}
	return root, discovery.Package{
		Name: "rust/ca-assurance-report", Language: "rust", Path: packageRoot,
		BuildContent: "echo reporter-hash-probe", BuildCommands: []string{"echo reporter-hash-probe"},
	}
}

func makeCaAssurancePlanFixture(t *testing.T) string {
	t.Helper()
	root := t.TempDir()
	if err := os.MkdirAll(filepath.Join(root, "code"), 0o755); err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"ca-assurance-report", "warrant-ir", "fixed-point"} {
		writeCaAssurancePackage(t, filepath.Join(root, "code/packages/rust", name), name)
	}
	// The adopter crates are read as data (#22678); each needs a BUILD so the
	// synthetic repository passes orphan-crate validation.
	for _, name := range caAssuranceAdopters {
		writeCaAssurancePackage(t, filepath.Join(root, "code/packages/rust", name), name)
	}
	writeCaAssuranceFixtureBytes(t, root, "code/BUILD-EXEMPTIONS",
		[]byte("EXCLUDED code/packages/rust  # synthetic Rust Cargo workspace root has no package target\n"))
	for _, input := range caAssuranceReporterFileInputs() {
		if input == caAssuranceCompileInputPath {
			copyCanonicalRegistry(t, root)
		} else {
			writeCaAssuranceFixtureFile(t, root, input)
		}
	}
	for _, tree := range caAssuranceReporterTreeInputs() {
		writeCaAssuranceFixtureFile(t, root, tree+"/fixture.txt")
	}
	return root
}

func writeCaAssurancePackage(t *testing.T, packageRoot, name string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Join(packageRoot, "src"), 0o755); err != nil {
		t.Fatal(err)
	}
	for rel, body := range map[string]string{
		"Cargo.toml": "[package]\nname = \"" + name + "\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
		"BUILD":      "echo " + name + "\n",
		"src/lib.rs": "pub fn fixture() -> u8 { 1 }\n",
	} {
		writeCaAssuranceFixtureBytes(t, packageRoot, rel, []byte(body))
	}
}

func copyCanonicalRegistry(t *testing.T, root string) {
	t.Helper()
	source := filepath.Join(toolchainFixtureRepoRoot(t), filepath.FromSlash(caAssuranceCompileInputPath))
	data, err := os.ReadFile(source)
	if err != nil {
		t.Fatalf("read pinned canonical registry fixture: %v", err)
	}
	writeCaAssuranceFixtureBytes(t, root, caAssuranceCompileInputPath, data)
}

// writeCaAssuranceFixtureFile writes a stand-in for one registered input.
// Most inputs are only hashed, so any text will do. Some are read by build-tool
// selection, and those need the shape it parses: a crate's evidence.bindings
// must hold exactly one `spec` line naming that crate's Warrant document
// (bindWarrantEvidenceRows refuses anything else).
func writeCaAssuranceFixtureFile(t *testing.T, root, relative string) {
	t.Helper()
	contents := "synthetic registered input: " + relative + "\n"
	for _, name := range caAssuranceAdopters {
		if relative == "code/packages/rust/"+name+"/Cargo.toml" {
			contents = "[package]\nname = \"" + name + "\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"
		}
	}
	if path.Base(relative) == "evidence.bindings" {
		crate := path.Base(path.Dir(relative))
		contents = "spec code/specs/" + crate + ".warrant\n"
	}
	switch relative {
	case ".cargo/config.toml", "code/packages/rust/.cargo/config.toml":
		contents = "[build]\ntarget-dir = \"target\"\n"
	case "code/packages/rust/Cargo.toml":
		contents = "[workspace]\nresolver = \"2\"\nmembers = [\"ca-assurance-report\", \"fixed-point\", \"warrant-ir\", \"" + strings.Join(caAssuranceAdopters, "\", \"") + "\"]\n"
	case "code/packages/rust/Cargo.lock":
		contents = "version = 4\n"
	case "code/packages/rust/fixed-point/Cargo.toml":
		contents = "[package]\nname = \"fixed-point\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"
	}
	writeCaAssuranceFixtureBytes(t, root, relative, []byte(contents))
}

func writeCaAssuranceFixtureBytes(t *testing.T, root, relative string, contents []byte) {
	t.Helper()
	target := filepath.Join(root, filepath.FromSlash(relative))
	if err := os.MkdirAll(filepath.Dir(target), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(target, contents, 0o644); err != nil {
		t.Fatal(err)
	}
}

func TestWeaknessRegistryCompiledInputSelectsOnlyAssuranceReporter(t *testing.T) {
	reporter := discovery.Package{Name: "rust/ca-assurance-report", Language: "rust"}
	sibling := discovery.Package{Name: "rust/warrant-ir", Language: "rust"}
	packages := []discovery.Package{reporter, sibling}
	const expectedPath = "code/specs/data/weakness-registry-v1.json"
	if len(caAssuranceCompileInputPaths) != 1 || caAssuranceCompileInputPaths[0] != expectedPath {
		t.Fatalf("compiled path declaration = %v, want exactly %q", caAssuranceCompileInputPaths, expectedPath)
	}
	path := expectedPath

	selected, err := repositoryInputConsumersForChange([]string{path}, packages, "rust")
	if err != nil {
		t.Fatal(err)
	}
	if len(selected) != 1 || !selected[reporter.Name] || selected[sibling.Name] {
		t.Fatalf("registry change selected %v, want only %s", selected, reporter.Name)
	}
	for _, nearMiss := range []string{path + ".bak", "code/specs/data/weakness-registry-v2.json", "code/specs/weakness-registry-v1.json"} {
		selected, err := repositoryInputConsumersForChange([]string{nearMiss}, packages, "rust")
		if err != nil {
			t.Fatalf("near miss %q: %v", nearMiss, err)
		}
		if selected[reporter.Name] {
			t.Errorf("near miss %q selected %s", nearMiss, reporter.Name)
		}
	}
	selected, err = repositoryInputConsumersForChange([]string{path}, []discovery.Package{sibling}, "rust")
	if err == nil || !strings.Contains(err.Error(), reporter.Name) {
		t.Fatalf("missing reporter discovery should fail closed, got selected=%v err=%v", selected, err)
	}
}

func TestWeaknessRegistryChangesAssuranceReporterHashAndMissingFails(t *testing.T) {
	root, pkg := makeCaAssuranceHashFixture(t)
	const expectedPath = "code/specs/data/weakness-registry-v1.json"
	registry := filepath.Join(root, filepath.FromSlash(expectedPath))
	before, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if err != nil {
		t.Fatalf("hash reporter with declared inputs: %v", err)
	}
	original, err := os.ReadFile(registry)
	if err != nil {
		t.Fatal(err)
	}
	old := []byte("\"name\": \"Use After Free\"")
	if count := bytes.Count(original, old); count != 1 {
		t.Fatalf("expected one independent CWE-416 name, found %d", count)
	}
	mutated := bytes.Replace(original, old, []byte("\"name\": \"Use After Free (compiled-input probe)\""), 1)
	if bytes.Equal(original, mutated) {
		t.Fatal("fixture did not contain the independently chosen CWE-416 name field")
	}
	sibling := registry + ".bak"
	if err := os.WriteFile(sibling, []byte("unregistered sibling content"), 0o644); err != nil {
		t.Fatal(err)
	}
	withSibling, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if err != nil || withSibling != before {
		t.Fatalf("unrelated sibling file changed reporter hash: before=%s after=%s err=%v", before, withSibling, err)
	}
	if err := os.WriteFile(registry, mutated, 0o644); err != nil {
		t.Fatal(err)
	}
	after, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if err != nil {
		t.Fatalf("rehash reporter after registry mutation: %v", err)
	}
	if before == after {
		t.Fatal("registry-only mutation did not change the production package hash")
	}
	if err := os.Remove(registry); err != nil {
		t.Fatal(err)
	}
	missingHash, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if err == nil || !strings.Contains(err.Error(), "repository file input is not stable") {
		t.Fatalf("missing declared registry did not produce the expected fail-closed input refusal: %v", err)
	}
	if missingHash != "" {
		t.Fatalf("missing declared registry returned partial hash %q with error %v", missingHash, err)
	}
	if err := os.WriteFile(registry, original, 0o644); err != nil {
		t.Fatal(err)
	}
	recovered, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if err != nil || recovered != before {
		t.Fatalf("restoring the exact registry did not restore its original hash: before=%s recovered=%s err=%v", before, recovered, err)
	}
}

func TestWeaknessRegistryInputIsExportedOnlyForReporter(t *testing.T) {
	root := t.TempDir()
	reporterRoot := filepath.Join(root, "code/packages/rust/ca-assurance-report")
	siblingRoot := filepath.Join(root, "code/packages/rust/warrant-ir")
	for _, packageRoot := range []string{reporterRoot, siblingRoot} {
		if err := os.MkdirAll(packageRoot, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(packageRoot, "BUILD"), []byte("cargo test --offline\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	packages := []discovery.Package{
		{Name: "rust/ca-assurance-report", Language: "rust", Path: reporterRoot},
		{Name: "rust/warrant-ir", Language: "rust", Path: siblingRoot},
	}
	graph, err := buildKilnLegacyGraph(packages, root)
	if err != nil {
		t.Fatal(err)
	}
	foundReporter, foundSibling := false, false
	for _, pkg := range graph.Packages {
		switch pkg.Name {
		case "rust/ca-assurance-report":
			foundReporter = true
			if !containsString(pkg.RepoInputs, "code/specs/data/weakness-registry-v1.json") || pkg.RepoInputsUnknown {
				t.Fatalf("reporter Kiln inputs omit exact compiled registry: %+v", pkg)
			}
			for _, required := range []string{"code/specs/ct-compare.warrant", "code/packages/rust/fixed-point/effect_certificate.json", "code/packages/rust/fixed-point/src"} {
				if !containsString(pkg.RepoInputs, required) {
					t.Errorf("reporter Kiln inputs lost existing relation %q", required)
				}
			}
		case "rust/warrant-ir":
			foundSibling = true
			if containsString(pkg.RepoInputs, "code/specs/data/weakness-registry-v1.json") {
				t.Errorf("registry input leaked to sibling WIR package: %+v", pkg.RepoInputs)
			}
		}
	}
	if !foundReporter || !foundSibling {
		t.Fatalf("Kiln graph omitted fixture packages: reporter=%v sibling=%v", foundReporter, foundSibling)
	}
}
