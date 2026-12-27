package main

import (
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/globmatch"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestWarrantGrammarReaderStructuralSelection(t *testing.T) {
	if want := []string{warrantDocumentGlob, "code/packages/rust/?*/evidence.bindings", "code/packages/rust/?*/tests/generated/*.rs", warrantContractsDir, warrantContractsDir + "/**"}; !reflect.DeepEqual(warrantGrammarReaderGlobs, want) {
		t.Fatalf("reader input glob export = %v, want %v", warrantGrammarReaderGlobs, want)
	}
	row := rowForRepositoryInputConsumer(t, "rust/warrant-grammar")
	if !reflect.DeepEqual(row.globs, warrantGrammarReaderGlobs) {
		t.Fatalf("Warrant grammar selector globs=%v, want %v", row.globs, warrantGrammarReaderGlobs)
	}
	exported := repositoryInputsByPackage()["rust/warrant-grammar"]
	if exported == nil || !reflect.DeepEqual(exported.globs, warrantGrammarReaderGlobs) {
		t.Fatalf("Warrant grammar exported globs=%#v, want %v", exported, warrantGrammarReaderGlobs)
	}
	for _, tc := range []struct{ glob, input string }{
		{warrantDocumentGlob, "code/specs/new-direct.warrant"},
		{"code/packages/rust/?*/evidence.bindings", "code/packages/rust/bad.name/evidence.bindings"},
		{"code/packages/rust/?*/evidence.bindings", "code/packages/rust/3d-math/evidence.bindings"},
		{"code/packages/rust/?*/tests/generated/*.rs", "code/packages/rust/new-package/tests/generated/removed.rs"},
		{"code/packages/rust/?*/tests/generated/*.rs", "code/packages/rust/3d-math/tests/generated/.rs"},
	} {
		if !globmatch.MatchPath(tc.glob, tc.input) {
			t.Errorf("structural glob %q does not match %q", tc.glob, tc.input)
		}
	}
	packages := []discovery.Package{
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "go/programs/build-tool", Language: "go"},
		{Name: "python/warrant-oracle", Language: "python"},
	}
	for _, input := range []string{
		"code/specs/new-direct.warrant",
		"code/packages/rust/new-package/evidence.bindings",
		"code/packages/rust/new-package/tests/generated/evidence.rs",
		"code/packages/rust/3d-math/tests/generated/.rs",
		// Removed output and last-binding paths remain structural matches.
		"code/packages/rust/removed-package/evidence.bindings",
		"code/packages/rust/removed-package/tests/generated/old.rs",
		"code/packages/rust/3d-math/evidence.bindings",
		"code/packages/rust/3d-math/tests/generated/.rs",
		"code/packages/rust/bad.name/evidence.bindings", // selected so the fail-closed diagnostic runs
	} {
		if !isWarrantGrammarReaderPath(input) || !isWarrantGrammarInput(input) {
			t.Errorf("reader path %q not selected", input)
		}
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		want := map[string]bool{"rust/warrant-grammar": true}
		if strings.HasSuffix(input, "/evidence.bindings") {
			want["go/programs/build-tool"] = true
		}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("reader path %q consumers=%v err=%v", input, got, err)
		}
		if got, err := repositoryInputConsumersForChange([]string{input}, packages, "python"); err != nil || len(got) != 0 {
			t.Errorf("language filter selected %q: %v err=%v", input, got, err)
		}
	}
	for _, input := range []string{
		"code/specs/nested/new.warrant", // retained broad Warrant route, outside direct reader inventory
		"code/specs/.warrant",
		"code/packages/rustish/new-package/evidence.bindings",
		"code/packages/rust/new-package/tests/generated/nested/evidence.rs",
		"code/packages/rust/new-package/tests/generated/evidence.RS",
		"code/packages/rust/new-package/nested/evidence.bindings",
		`code\packages\rust\new-package\evidence.bindings`,
	} {
		if isWarrantGrammarReaderPath(input) {
			t.Errorf("non-reader path %q matched the direct inventory", input)
		}
	}
	if !isWarrantGrammarInput("code/specs/nested/new.warrant") {
		t.Fatal("existing broad Warrant-document selector was narrowed")
	}
	if isWarrantGrammarReaderPath("code/specs/.warrant") || isWarrantGrammarInput("code/specs/.warrant") {
		t.Fatal("bare .warrant path was selected although Rust Path::extension ignores it")
	}
	for _, glob := range warrantGrammarReaderGlobs {
		if glob == "code/packages/rust/?*/evidence.bindings" && !globmatch.MatchPath(glob, "code/packages/rust/deleted/evidence.bindings") {
			t.Error("evidence binding structural glob does not match a deleted path")
		}
		if glob == "code/packages/rust/?*/tests/generated/*.rs" &&
			(!globmatch.MatchPath(glob, "code/packages/rust/deleted/tests/generated/old.rs") ||
				!globmatch.MatchPath(glob, "code/packages/rust/deleted/tests/generated/.rs")) {
			t.Error("generated output structural glob does not match a deleted path")
		}
	}
}

func TestWarrantGrammarReaderInventoryIsExactAndFailsClosed(t *testing.T) {
	root := makeWarrantReaderFixture(t)
	inventory, err := discoverWarrantGrammarReaderInputs(root)
	if err != nil {
		t.Fatal(err)
	}
	want := []string{
		"code/packages/rust/3d-math/evidence.bindings",
		"code/packages/rust/3d-math/tests/generated/.rs",
		"code/packages/rust/sample/evidence.bindings",
		"code/packages/rust/sample/tests/generated/.rs",
		"code/packages/rust/sample/tests/generated/a.rs",
		"code/specs/ct-compare.warrant",
		"code/specs/extra.warrant",
		"code/specs/sample.warrant",
	}
	if !reflect.DeepEqual(inventory.files, want) {
		t.Fatalf("inventory = %v, want %v", inventory.files, want)
	}
	if len(inventory.dirs) != 8 {
		t.Fatalf("directory inventory has %d entries, want roots + two packages + tests/generated", len(inventory.dirs))
	}

	if err := os.RemoveAll(filepath.Join(root, "code", "packages", "rust", "sample", "tests", "generated")); err != nil {
		t.Fatal(err)
	}
	if _, err := discoverWarrantGrammarReaderInputs(root); err == nil || !strings.Contains(err.Error(), "code/packages/rust/sample/tests/generated") {
		t.Fatalf("missing required generated directory error = %v", err)
	}

	invalid := makeWarrantReaderFixture(t)
	writeReaderFixtureFile(t, invalid, "code/packages/rust/bad.name/evidence.bindings", "spec=code/specs/bad.name.warrant\noutput=code/packages/rust/bad.name/tests/generated/a.rs\n")
	if _, err := discoverWarrantGrammarReaderInputs(invalid); err == nil || !strings.Contains(err.Error(), "invalid package name") {
		t.Fatalf("invalid bound directory error = %v", err)
	}

	linked := makeWarrantReaderFixture(t)
	linkPath := filepath.Join(linked, "code", "specs", "linked.warrant")
	if err := os.Symlink(filepath.Join(linked, "code", "specs", "extra.warrant"), linkPath); err != nil {
		t.Skipf("symlink creation unavailable: %v", err)
	}
	if _, err := discoverWarrantGrammarReaderInputs(linked); err == nil || !strings.Contains(err.Error(), "linked") {
		t.Fatalf("symlinked consumed Warrant error = %v", err)
	}
}

func TestWarrantGrammarReaderInventoryLimitsFailClosed(t *testing.T) {
	if _, err := discoverWarrantGrammarReaderInputsWithLimits(t.TempDir(), warrantReaderLimits{}); err == nil || !strings.Contains(err.Error(), "limits are invalid") {
		t.Fatalf("zero limits error = %v", err)
	}
	tests := []struct {
		name   string
		limits warrantReaderLimits
		want   string
	}{
		{
			name:   "entry count",
			limits: warrantReaderLimits{readPage: 1, maxEntries: 1, maxPathBytes: 4096, maxPathTotal: 1 << 20, maxFileBytes: 1 << 20, maxTotalBytes: 2 << 20},
			want:   "entry limit",
		},
		{
			name:   "single file size",
			limits: warrantReaderLimits{readPage: 1, maxEntries: 100, maxPathBytes: 4096, maxPathTotal: 1 << 20, maxFileBytes: 4, maxTotalBytes: 2 << 20},
			want:   "file byte limit",
		},
		{
			name:   "aggregate file size",
			limits: warrantReaderLimits{readPage: 1, maxEntries: 100, maxPathBytes: 4096, maxPathTotal: 1 << 20, maxFileBytes: 1024, maxTotalBytes: 8},
			want:   "file byte limit",
		},
		{
			name:   "path size",
			limits: warrantReaderLimits{readPage: 1, maxEntries: 100, maxPathBytes: 8, maxPathTotal: 1 << 20, maxFileBytes: 1024, maxTotalBytes: 2 << 20},
			want:   "path limit",
		},
		{
			name:   "aggregate path size",
			limits: warrantReaderLimits{readPage: 1, maxEntries: 100, maxPathBytes: 4096, maxPathTotal: 30, maxFileBytes: 1024, maxTotalBytes: 2 << 20},
			want:   "path limit",
		},
	}
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			_, err := discoverWarrantGrammarReaderInputsWithLimits(makeWarrantReaderFixture(t), tc.limits)
			if err == nil || !strings.Contains(err.Error(), tc.want) {
				t.Fatalf("limit error = %v, want %q", err, tc.want)
			}
		})
	}
}

func TestWarrantGrammarReaderChargesDirectlyProbedPaths(t *testing.T) {
	root := t.TempDir()
	for _, dir := range []string{
		"code/specs",
		"code/packages/rust/demo/tests/generated",
	} {
		if err := os.MkdirAll(filepath.Join(root, filepath.FromSlash(dir)), 0o755); err != nil {
			t.Fatal(err)
		}
	}
	writeReaderFixtureFile(t, root, "code/packages/rust/demo/evidence.bindings", "")
	limits := defaultWarrantReaderLimits
	// The empty spec and generated directories still retain seven paths:
	// code, specs, rust, package, binding, tests, and generated.
	limits.maxEntries = 6
	if _, err := discoverWarrantGrammarReaderInputsWithLimits(root, limits); err == nil || !strings.Contains(err.Error(), "entry limit") {
		t.Fatalf("directly probed empty paths escaped the inventory entry budget: %v", err)
	}
}

func TestWarrantGrammarReaderRejectsUnstablePathsAndDetectsInventoryChanges(t *testing.T) {
	missingRoot := t.TempDir()
	if _, err := discoverWarrantGrammarReaderInputs(missingRoot); err == nil {
		t.Fatal("missing required code/specs directory was accepted")
	}
	root := makeWarrantReaderFixture(t)
	before, err := discoverWarrantGrammarReaderInputs(root)
	if err != nil {
		t.Fatal(err)
	}
	writeReaderFixtureFile(t, root, "code/specs/added.warrant", "new\n")
	after, err := discoverWarrantGrammarReaderInputs(root)
	if err != nil {
		t.Fatal(err)
	}
	if sameWarrantGrammarReaderInventory(before, after) {
		t.Fatal("inventory comparator accepted a changed membership")
	}
	contentPath := filepath.Join(root, "code", "packages", "rust", "sample", "tests", "generated", "a.rs")
	contentBefore, err := discoverWarrantGrammarReaderInputs(root)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(contentPath, []byte("// changed\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	contentAfter, err := discoverWarrantGrammarReaderInputs(root)
	if err != nil {
		t.Fatal(err)
	}
	if sameWarrantGrammarReaderInventory(contentBefore, contentAfter) {
		t.Fatal("inventory comparator accepted changed consumed-file metadata")
	}
	if sameWarrantReaderSnapshot(nil, nil) {
		t.Fatal("nil file snapshots compare equal")
	}
	if !isWarrantReaderLink(nil) {
		t.Fatal("nil file info did not fail closed as a link")
	}
	if err := ensureWarrantReaderPathComponents(root, filepath.Join(root, "..", "escape")); err == nil || !strings.Contains(err.Error(), "escapes") {
		t.Fatalf("escaping path check = %v", err)
	}

	invalidFile := makeWarrantReaderFixture(t)
	if err := os.Mkdir(filepath.Join(invalidFile, "code", "specs", "directory.warrant"), 0o755); err != nil {
		t.Fatal(err)
	}
	if _, err := discoverWarrantGrammarReaderInputs(invalidFile); err == nil || !strings.Contains(err.Error(), "regular file") {
		t.Fatalf("directory at consumed Warrant path error = %v", err)
	}

	linkedDirectory := makeWarrantReaderFixture(t)
	generated := filepath.Join(linkedDirectory, "code", "packages", "rust", "sample", "tests", "generated")
	if err := os.RemoveAll(generated); err != nil {
		t.Fatal(err)
	}
	target := filepath.Join(linkedDirectory, "external-generated")
	if err := os.MkdirAll(target, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(target, generated); err != nil {
		t.Skipf("symlink creation unavailable: %v", err)
	}
	if _, err := discoverWarrantGrammarReaderInputs(linkedDirectory); err == nil || !strings.Contains(err.Error(), "linked") {
		t.Fatalf("symlinked generated directory error = %v", err)
	}
}

func TestWarrantGrammarReaderInventoryChangesActualPackageHash(t *testing.T) {
	root := t.TempDir()
	for _, input := range repositoryFileInputsExcludingTrees(warrantGrammarPaths, warrantGrammarTreePaths) {
		writeReaderFixtureFile(t, root, input, "static input\n")
	}
	for _, tree := range warrantGrammarTreePaths {
		writeReaderFixtureFile(t, root, tree+"/marker", "tree input\n")
	}
	packageRoot := filepath.Join(root, "code", "packages", "rust", "warrant-grammar")
	writeReaderFixtureFile(t, root, "code/packages/rust/warrant-grammar/src/lib.rs", "pub fn marker() {}\n")
	writeReaderFixtureFile(t, root, "code/packages/rust/warrant-grammar/BUILD", "rust_library(name = \"warrant-grammar\")\n")
	pkg := discovery.Package{Name: "rust/warrant-grammar", Language: "rust", Path: packageRoot}
	hash := func() string {
		t.Helper()
		got, err := hashPackageWithRepositoryInputs(pkg, root, func(discovery.Package) (string, error) { return "fallback", nil })
		if err != nil {
			t.Fatalf("hash Warrant grammar fixture package: %v", err)
		}
		return got
	}

	base := hash()
	writeReaderFixtureFile(t, root, "code/specs/reader.warrant", "model one\n")
	added := hash()
	if added == base {
		t.Fatal("adding direct Warrant document did not change actual package hash")
	}
	writeReaderFixtureFile(t, root, "code/specs/reader.warrant", "model two\n")
	changed := hash()
	if changed == added {
		t.Fatal("editing direct Warrant document did not change actual package hash")
	}
	if err := os.Rename(filepath.Join(root, "code", "specs", "reader.warrant"), filepath.Join(root, "code", "specs", "renamed.warrant")); err != nil {
		t.Fatal(err)
	}
	renamed := hash()
	if renamed == changed {
		t.Fatal("renaming direct Warrant document did not change actual package hash")
	}
	if err := os.Remove(filepath.Join(root, "code", "specs", "renamed.warrant")); err != nil {
		t.Fatal(err)
	}
	if removed := hash(); removed != base {
		t.Fatalf("removing direct Warrant document did not restore hash: %s != %s", removed, base)
	}

	writeReaderFixtureFile(t, root, "code/specs/sample.warrant", "sample\n")
	writeReaderFixtureFile(t, root, "code/specs/.warrant", "ignored by Rust Path::extension\n")
	writeReaderFixtureFile(t, root, "code/packages/rust/sample/evidence.bindings", "binding one\n")
	writeReaderFixtureFile(t, root, "code/packages/rust/sample/tests/generated/evidence.rs", "// evidence one\n")
	withBinding := hash()
	writeReaderFixtureFile(t, root, "code/packages/rust/sample/evidence.bindings", "binding two\n")
	if after := hash(); after == withBinding {
		t.Fatal("editing evidence binding did not change actual package hash")
	}
	writeReaderFixtureFile(t, root, "code/packages/rust/sample/tests/generated/evidence.rs", "// evidence two\n")
	withEditedOutput := hash()
	if withEditedOutput == withBinding {
		t.Fatal("editing generated evidence did not change actual package hash")
	}
	if err := os.Rename(
		filepath.Join(root, "code", "packages", "rust", "sample", "tests", "generated", "evidence.rs"),
		filepath.Join(root, "code", "packages", "rust", "sample", "tests", "generated", "renamed.rs"),
	); err != nil {
		t.Fatal(err)
	}
	if after := hash(); after == withEditedOutput {
		t.Fatal("renaming generated evidence did not change actual package hash")
	}
	if err := os.Remove(filepath.Join(root, "code", "packages", "rust", "sample", "evidence.bindings")); err != nil {
		t.Fatal(err)
	}
	withoutBinding := hash()
	if withoutBinding == withEditedOutput {
		t.Fatal("removing last binding and its output inventory did not change actual package hash")
	}
	assertions := hash()
	writeReaderFixtureFile(t, root, "code/specs/fixtures/nested/non-reader.warrant", "ignored\n")
	writeReaderFixtureFile(t, root, "code/packages/rust/unbound/tests/generated/evidence.rs", "// ignored\n")
	writeReaderFixtureFile(t, root, "code/packages/rust/sample/tests/generated/ignored.txt", "ignored\n")
	if after := hash(); after != assertions {
		t.Fatal("nested, unbound, or non-.rs file changed reader inventory hash")
	}
}

func TestWarrantGrammarReaderInputsChangeRealProviderHashAndProtocolDeps(t *testing.T) {
	root, err := filepath.Abs(toolchainFixtureRepoRoot(t))
	if err != nil {
		t.Fatal(err)
	}
	packages, graph, _ := repositoryTriggerSnapshotFor(t)
	if graph.HasCycle() {
		t.Fatal("resolved repository graph contains a cycle")
	}
	providerPackage := findPackage(t, packages, "rust/warrant-grammar")
	protocolPackage := findPackage(t, packages, "rust/board-vm-protocol")
	tempRepo := t.TempDir()
	for _, input := range repositoryFileInputsExcludingTrees(warrantGrammarPaths, warrantGrammarTreePaths) {
		copyRepositoryInput(t, root, tempRepo, input)
	}
	for _, tree := range warrantGrammarTreePaths {
		copyRepositoryInput(t, root, tempRepo, tree)
	}
	if err := os.MkdirAll(filepath.Join(tempRepo, "code", "packages", "rust"), 0o755); err != nil {
		t.Fatal(err)
	}

	readHash := func() string {
		t.Helper()
		hash, err := hashPackageWithRepositoryInputs(providerPackage, tempRepo, hasher.HashPackage)
		if err != nil {
			t.Fatalf("hash provider reader inventory: %v", err)
		}
		return hash
	}
	depsHash := func(providerHash string) string {
		t.Helper()
		hash, err := hasher.HashDeps(protocolPackage.Name, graph, packageHashesForGraph(graph, providerPackage.Name, providerHash))
		if err != nil {
			t.Fatalf("hash protocol dependencies: %v", err)
		}
		return hash
	}
	assertSelected := func(path string) {
		t.Helper()
		selected, err := repositoryInputConsumersForChange([]string{path}, packages, "all")
		if err != nil || !selected[providerPackage.Name] {
			t.Fatalf("%s selects %v, err=%v", path, selected, err)
		}
	}

	base := readHash()
	baseDeps := depsHash(base)
	probe := filepath.Join(tempRepo, "code", "specs", "reader-probe.warrant")
	if err := os.WriteFile(probe, []byte("reader one\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	assertSelected("code/specs/reader-probe.warrant")
	added := readHash()
	if added == base || depsHash(added) == baseDeps {
		t.Fatal("new direct Warrant document changed neither provider input nor protocol HashDeps")
	}
	if err := os.WriteFile(probe, []byte("reader two\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	changed := readHash()
	if changed == added {
		t.Fatal("editing direct Warrant document did not change provider hash")
	}
	renamed := filepath.Join(tempRepo, "code", "specs", "renamed-probe.warrant")
	if err := os.Rename(probe, renamed); err != nil {
		t.Fatal(err)
	}
	assertSelected("code/specs/reader-probe.warrant")
	assertSelected("code/specs/renamed-probe.warrant")
	moveHash := readHash()
	if moveHash == changed {
		t.Fatal("renaming direct Warrant document did not change provider hash")
	}
	if err := os.Remove(renamed); err != nil {
		t.Fatal(err)
	}
	assertSelected("code/specs/renamed-probe.warrant")
	removed := readHash()
	if removed != base {
		t.Fatalf("removing the added Warrant document did not restore baseline hash: %s != %s", removed, base)
	}

	writeReaderFixtureFile(t, tempRepo, "code/specs/sample.warrant", "sample one\n")
	writeReaderFixtureFile(t, tempRepo, "code/packages/rust/sample/evidence.bindings", "binding one\n")
	writeReaderFixtureFile(t, tempRepo, "code/packages/rust/sample/tests/generated/evidence.rs", "// evidence one\n")
	withBinding := readHash()
	assertSelected("code/packages/rust/sample/evidence.bindings")
	assertSelected("code/packages/rust/sample/tests/generated/evidence.rs")
	if withBinding == base {
		t.Fatal("adding a bound package and generated evidence did not change provider hash")
	}
	for _, tc := range []struct {
		path string
		data string
	}{
		{"code/packages/rust/sample/evidence.bindings", "binding two\n"},
		{"code/packages/rust/sample/tests/generated/evidence.rs", "// evidence two\n"},
	} {
		before := readHash()
		writeReaderFixtureFile(t, tempRepo, tc.path, tc.data)
		if after := readHash(); after == before {
			t.Errorf("editing %s did not change provider hash", tc.path)
		}
	}
	output := filepath.Join(tempRepo, "code", "packages", "rust", "sample", "tests", "generated", "evidence.rs")
	outputRename := filepath.Join(tempRepo, "code", "packages", "rust", "sample", "tests", "generated", "renamed.rs")
	beforeOutputRename := readHash()
	if err := os.Rename(output, outputRename); err != nil {
		t.Fatal(err)
	}
	assertSelected("code/packages/rust/sample/tests/generated/evidence.rs")
	assertSelected("code/packages/rust/sample/tests/generated/renamed.rs")
	if afterOutputRename := readHash(); afterOutputRename == beforeOutputRename {
		t.Fatal("renaming direct generated output did not change provider hash")
	}
	beforeOutputRemove := readHash()
	if err := os.Remove(outputRename); err != nil {
		t.Fatal(err)
	}
	if afterOutputRemove := readHash(); afterOutputRemove == beforeOutputRemove {
		t.Fatal("removing direct generated output did not change provider hash")
	}

	beforeLookalikes := readHash()
	writeReaderFixtureFile(t, tempRepo, "code/specs/fixtures/non-reader/nested.warrant", "outside\n")
	writeReaderFixtureFile(t, tempRepo, "code/packages/rust/unbound/tests/generated/unbound.rs", "// unbound\n")
	writeReaderFixtureFile(t, tempRepo, "code/packages/rust/sample/tests/generated/nested/not-direct.rs", "// nested\n")
	writeReaderFixtureFile(t, tempRepo, "code/packages/rust/sample/tests/generated/readme.txt", "not rust\n")
	assertSelected("code/specs/fixtures/non-reader/nested.warrant")
	assertSelected("code/packages/rust/unbound/tests/generated/unbound.rs")
	if afterLookalikes := readHash(); afterLookalikes != beforeLookalikes {
		t.Fatalf("nested, unbound, or non-Rust lookalikes changed provider hash: %s != %s", afterLookalikes, beforeLookalikes)
	}
	oldBinding := filepath.Join(tempRepo, "code", "packages", "rust", "sample", "evidence.bindings")
	newBinding := filepath.Join(tempRepo, "code", "packages", "rust", "sample", "evidence-renamed.bindings")
	beforeRename := readHash()
	if err := os.Rename(oldBinding, newBinding); err != nil {
		t.Fatal(err)
	}
	assertSelected("code/packages/rust/sample/evidence.bindings")
	if afterRename := readHash(); afterRename == beforeRename {
		t.Fatal("renaming the last binding did not change provider hash")
	}
}

func makeWarrantReaderFixture(t *testing.T) string {
	t.Helper()
	root := t.TempDir()
	for _, dir := range []string{
		"code/specs",
		"code/packages/rust/sample/tests/generated",
		"code/packages/rust/3d-math/tests/generated",
	} {
		if err := os.MkdirAll(filepath.Join(root, filepath.FromSlash(dir)), 0o755); err != nil {
			t.Fatal(err)
		}
	}
	writeReaderFixtureFile(t, root, "code/specs/ct-compare.warrant", "spec\n")
	writeReaderFixtureFile(t, root, "code/specs/extra.warrant", "extra\n")
	writeReaderFixtureFile(t, root, "code/specs/sample.warrant", "sample\n")
	writeReaderFixtureFile(t, root, "code/specs/notes.txt", "ignored\n")
	writeReaderFixtureFile(t, root, "code/packages/rust/sample/evidence.bindings", "spec=code/specs/sample.warrant\noutput=code/packages/rust/sample/tests/generated/a.rs\n")
	writeReaderFixtureFile(t, root, "code/packages/rust/3d-math/evidence.bindings", "spec=code/specs/sample.warrant\noutput=code/packages/rust/3d-math/tests/generated/.rs\n")
	writeReaderFixtureFile(t, root, "code/packages/rust/3d-math/tests/generated/.rs", "// Rust accepts this direct .rs output name\n")
	writeReaderFixtureFile(t, root, "code/packages/rust/sample/tests/generated/a.rs", "// generated\n")
	writeReaderFixtureFile(t, root, "code/packages/rust/sample/tests/generated/.rs", "// empty stem is accepted by Rust\n")
	writeReaderFixtureFile(t, root, "code/packages/rust/sample/tests/generated/readme.txt", "ignored\n")
	if err := os.Mkdir(filepath.Join(root, "code", "packages", "rust", "sample", "tests", "generated", "nested"), 0o755); err != nil {
		t.Fatal(err)
	}
	writeReaderFixtureFile(t, root, "code/packages/rust/sample/tests/generated/nested/ignored.rs", "// nested\n")
	return root
}

func writeReaderFixtureFile(t *testing.T, root, rel, content string) {
	t.Helper()
	path := filepath.Join(root, filepath.FromSlash(rel))
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
		t.Fatal(err)
	}
}

func TestWarrantGrammarReaderInventoryIncludesContracts(t *testing.T) {
	root := makeWarrantReaderFixture(t)
	// The legal place, a misplaced document (hashed so its refusal reruns), and prose.
	writeReaderFixtureFile(t, root, "code/specs/contracts/lz/lz.warrant", "contract\n")
	writeReaderFixtureFile(t, root, "code/specs/contracts/lz/sub/other.warrant", "misplaced\n")
	writeReaderFixtureFile(t, root, "code/specs/contracts/lz/README.md", "prose\n")
	inventory, err := discoverWarrantGrammarReaderInputs(root)
	if err != nil {
		t.Fatal(err)
	}
	var got []string
	for _, file := range inventory.files {
		if strings.HasPrefix(file, "code/specs/contracts/") {
			got = append(got, file)
			if !isWarrantGrammarReaderPath(file) {
				t.Errorf("inventoried contract %q is not a reader path", file)
			}
		}
	}
	want := []string{"code/specs/contracts/lz/lz.warrant", "code/specs/contracts/lz/sub/other.warrant"}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("contract inventory = %v, want %v", got, want)
	}
	if isWarrantGrammarReaderPath("code/specs/contracts/lz/README.md") {
		t.Error("prose beside a contract is not a reader path")
	}
	link := filepath.Join(root, "code", "specs", "contracts", "linked")
	if err := os.Symlink(filepath.Join(root, "code", "specs", "contracts", "lz"), link); err != nil {
		t.Skipf("symlinks unavailable: %v", err)
	}
	if _, err := discoverWarrantGrammarReaderInputs(root); err == nil || !strings.Contains(err.Error(), "code/specs/contracts/linked") {
		t.Fatalf("linked contract directory error = %v", err)
	}
}

// A contract directory entry that is not a document still selects the tests
// that police the directory: a bare symlink, or prose beside a contract.
func TestAnyPathUnderContractsSelectsWarrantGrammar(t *testing.T) {
	packages := []discovery.Package{{Name: "rust/warrant-grammar", Language: "rust"}}
	for _, input := range []string{
		"code/specs/contracts",
		"code/specs/contracts/foo",
		"code/specs/contracts/lz77/README.md",
		"code/specs/contracts/lz77/sub/link",
	} {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || !got["rust/warrant-grammar"] {
			t.Errorf("%q selects %v, err=%v", input, got, err)
		}
		matched := false
		for _, glob := range warrantGrammarReaderGlobs {
			matched = matched || globmatch.MatchPath(glob, input)
		}
		if !matched {
			t.Errorf("no exported glob matches %q", input)
		}
	}
	for _, input := range []string{
		"code/specs/contracts-old/foo",
		"code/specs/contract/foo",
		"other/code/specs/contracts/foo",
	} {
		if isWarrantGrammarInput(input) {
			t.Errorf("lookalike %q selected", input)
		}
	}
}
