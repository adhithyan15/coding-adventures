package main

import (
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"

	directedgraph "github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestBoardVMProtocolDeclaresWarrantProviderOnEveryBuildFront(t *testing.T) {
	root := toolchainFixtureRepoRoot(t)
	pkgDir := filepath.Join(root, "code", "packages", "rust", "board-vm-protocol")
	for _, name := range []string{"BUILD", "BUILD_windows"} {
		data, err := os.ReadFile(filepath.Join(pkgDir, name))
		if err != nil {
			t.Fatal(err)
		}
		content := string(data)
		if !strings.Contains(content, "build-tool: deps=rust/warrant-grammar") {
			t.Errorf("%s omits the build-tool edge to rust/warrant-grammar", name)
		}
		if !strings.Contains(content, "needs-toolchain: python") {
			t.Errorf("%s lost the Python toolchain requirement", name)
		}
	}

	packages, _, _ := repositoryTriggerSnapshotFor(t)
	for _, goos := range []string{"linux", "darwin", "windows"} {
		view, err := platformGraphResolver(packages)(goos, packages)
		if err != nil {
			t.Fatalf("resolve %s graph: %v", goos, err)
		}
		graph, ok := view.Graph.(*directedgraph.Graph)
		if !ok {
			t.Fatalf("%s resolver returned %T, want concrete dependency graph", goos, view.Graph)
		}
		if graph.HasCycle() {
			t.Errorf("%s package graph contains a cycle", goos)
		}
		predecessors, err := graph.Predecessors("rust/board-vm-protocol")
		if err != nil || !slices.Contains(predecessors, "rust/warrant-grammar") {
			t.Errorf("%s protocol predecessors = %v, err %v; want warrant provider", goos, predecessors, err)
		}
		providerRoot, err := changedPackageRootsForPlatformAndLanguage(
			[]string{"code/packages/rust/warrant-grammar/src/lib.rs"}, packages, root, goos, "all")
		if err != nil || !providerRoot["rust/warrant-grammar"] {
			t.Errorf("%s provider source roots = %v, err %v", goos, providerRoot, err)
		}
		closure := affectedForGraph(graph, providerRoot, nil, false)
		if !closure["rust/board-vm-protocol"] {
			t.Errorf("%s provider source change did not select protocol through graph: %v", goos, closure)
		}
	}
}

func TestWarrantGrammarProviderTreeHashFlowsThroughProtocolHashDeps(t *testing.T) {
	root, err := filepath.Abs(toolchainFixtureRepoRoot(t))
	if err != nil {
		t.Fatal(err)
	}
	packages, graph, _ := repositoryTriggerSnapshotFor(t)
	if graph.HasCycle() {
		t.Fatal("resolved repository graph contains a cycle")
	}
	providerPackage, protocolPackage := findPackage(t, packages, "rust/warrant-grammar"), findPackage(t, packages, "rust/board-vm-protocol")
	if !reflect.DeepEqual(warrantGrammarTreePaths, []string{
		"code/grammars/warrant",
		"code/specs/fixtures/warrant-syntax-v1",
		"code/specs/fixtures/warrant-profile-algorithm-v1",
		"code/specs/fixtures/warrant-vectors-synthetic-v1",
	}) {
		t.Fatalf("provider tree set = %v", warrantGrammarTreePaths)
	}
	if got := repositoryInputTreesForPackage("rust/warrant-grammar"); !reflect.DeepEqual(got, warrantGrammarTreePaths) {
		t.Fatalf("provider tree registration = %v", got)
	}
	providerRow := rowForRepositoryInputConsumer(t, "rust/warrant-grammar")
	if !reflect.DeepEqual(providerRow.paths, warrantGrammarPaths) || !reflect.DeepEqual(providerRow.treePaths, warrantGrammarTreePaths) {
		t.Fatalf("provider row paths=%v treePaths=%v", providerRow.paths, providerRow.treePaths)
	}
	providerExport := repositoryInputsByPackage()["rust/warrant-grammar"]
	if providerExport == nil || !reflect.DeepEqual(providerExport.paths, warrantGrammarPaths) || providerExport.unknown {
		t.Fatalf("provider exported inputs = %#v", providerExport)
	}
	for _, input := range []string{
		"code/grammars/warrant/warrant.grammar",
		"code/specs/fixtures/warrant-syntax-v1/nested/addition.tfv",
	} {
		if !isWarrantGrammarInput(input) {
			t.Errorf("provider predicate rejected tree member %q", input)
		}
		selected, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || !selected["rust/warrant-grammar"] {
			t.Errorf("provider member %q selected %v, err %v", input, selected, err)
		}
	}

	tempRepo := t.TempDir()
	for _, input := range repositoryFileInputsExcludingTrees(warrantGrammarPaths, warrantGrammarTreePaths) {
		copyRepositoryInput(t, root, tempRepo, input)
	}
	for _, tree := range warrantGrammarTreePaths {
		copyRepositoryInput(t, root, tempRepo, tree)
	}
	providerBefore, err := hashPackageWithRepositoryInputs(providerPackage, tempRepo, hasher.HashPackage)
	if err != nil {
		t.Fatalf("hash provider before tree edit: %v", err)
	}
	grammarPath := filepath.Join(tempRepo, filepath.FromSlash("code/grammars/warrant/warrant.grammar"))
	original, err := os.ReadFile(grammarPath)
	if err != nil {
		t.Fatal(err)
	}
	changed := append(append([]byte(nil), original...), []byte("\n// provider hash regression marker\n")...)
	if err := os.WriteFile(grammarPath, changed, 0o644); err != nil {
		t.Fatal(err)
	}
	providerAfter, err := hashPackageWithRepositoryInputs(providerPackage, tempRepo, hasher.HashPackage)
	if err != nil {
		t.Fatalf("hash provider after tree edit: %v", err)
	}
	if providerBefore == providerAfter {
		t.Fatal("nested Warrant grammar edit did not change the actual provider package hash")
	}

	depsBefore, err := hasher.HashDeps(protocolPackage.Name, graph, packageHashesForGraph(graph, providerPackage.Name, providerBefore))
	if err != nil {
		t.Fatalf("protocol HashDeps with original provider: %v", err)
	}
	depsAfter, err := hasher.HashDeps(protocolPackage.Name, graph, packageHashesForGraph(graph, providerPackage.Name, providerAfter))
	if err != nil {
		t.Fatalf("protocol HashDeps with updated provider: %v", err)
	}
	if depsBefore == depsAfter {
		t.Fatal("actual provider source-tree hash change did not change protocol HashDeps")
	}
}

func TestBoardVMProtocolCRCTreeIsDirectRecursiveHashInput(t *testing.T) {
	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "rust", "board-vm-protocol")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "marker.rs"), []byte("// package\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, input := range repositoryFileInputsExcludingTrees(boardVMProtocolEvidencePaths, boardVMProtocolEvidenceTreePaths) {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("direct input\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	tree := filepath.Join(root, filepath.FromSlash(boardVMCRC16FixtureTree))
	if err := os.MkdirAll(filepath.Join(tree, "nested"), 0o755); err != nil {
		t.Fatal(err)
	}
	member := filepath.Join(tree, "nested", "table.tfv")
	if err := os.WriteFile(member, []byte("table v1\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	pkg := discovery.Package{Name: "rust/board-vm-protocol", Language: "rust", Path: packageRoot}
	before, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(member, []byte("table v2\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterEdit, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if err != nil || before == afterEdit {
		t.Fatalf("editing nested CRC tree member hash: before=%s after=%s err=%v", before, afterEdit, err)
	}
	if err := os.WriteFile(filepath.Join(tree, "nested", "added.tfv"), []byte("new table\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterAdd, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if err != nil || afterEdit == afterAdd {
		t.Fatalf("adding nested CRC tree member hash: edit=%s add=%s err=%v", afterEdit, afterAdd, err)
	}

	lookalike := filepath.Join(root, "code", "specs", "fixtures", "board-vm-crc16-v1x", "nested", "table.tfv")
	if err := os.MkdirAll(filepath.Dir(lookalike), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(lookalike, []byte("outside\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	beforeLookalike, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(lookalike, []byte("outside changed\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterLookalike, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if err != nil || beforeLookalike != afterLookalike {
		t.Fatalf("lookalike path changed hash: before=%s after=%s err=%v", beforeLookalike, afterLookalike, err)
	}
}

func findPackage(t *testing.T, packages []discovery.Package, name string) discovery.Package {
	t.Helper()
	for _, pkg := range packages {
		if pkg.Name == name {
			return pkg
		}
	}
	t.Fatalf("package %q missing from discovery", name)
	return discovery.Package{}
}

func rowForRepositoryInputConsumer(t *testing.T, name string) repositoryInputConsumer {
	t.Helper()
	for _, row := range repositoryInputConsumers {
		if row.name == name {
			return row
		}
	}
	t.Fatalf("repository input consumer %q not registered", name)
	return repositoryInputConsumer{}
}

func packageHashesForGraph(graph *directedgraph.Graph, provider, providerHash string) map[string]string {
	hashes := make(map[string]string, len(graph.Nodes()))
	for _, name := range graph.Nodes() {
		hashes[name] = "source:" + name
	}
	hashes[provider] = providerHash
	return hashes
}

func copyRepositoryInput(t *testing.T, sourceRoot, destinationRoot, input string) {
	t.Helper()
	source := filepath.Join(sourceRoot, filepath.FromSlash(input))
	destination := filepath.Join(destinationRoot, filepath.FromSlash(input))
	info, err := os.Lstat(source)
	if err != nil {
		t.Fatalf("stat registered input %s: %v", input, err)
	}
	if info.Mode()&os.ModeSymlink != 0 {
		t.Fatalf("registered input %s unexpectedly contains a symlink", input)
	}
	if info.IsDir() {
		if err := os.MkdirAll(destination, 0o755); err != nil {
			t.Fatal(err)
		}
		err := filepath.WalkDir(source, func(path string, entry os.DirEntry, walkErr error) error {
			if walkErr != nil {
				return walkErr
			}
			rel, err := filepath.Rel(source, path)
			if err != nil {
				return err
			}
			target := filepath.Join(destination, rel)
			entryInfo, err := entry.Info()
			if err != nil {
				return err
			}
			if entryInfo.Mode()&os.ModeSymlink != 0 {
				return os.ErrInvalid
			}
			if entry.IsDir() {
				return os.MkdirAll(target, 0o755)
			}
			if !entryInfo.Mode().IsRegular() {
				return os.ErrInvalid
			}
			data, err := os.ReadFile(path)
			if err != nil {
				return err
			}
			return os.WriteFile(target, data, entryInfo.Mode().Perm())
		})
		if err != nil {
			t.Fatalf("copy registered tree %s: %v", input, err)
		}
		return
	}
	if !info.Mode().IsRegular() {
		t.Fatalf("registered input %s is not a regular file", input)
	}
	if err := os.MkdirAll(filepath.Dir(destination), 0o755); err != nil {
		t.Fatal(err)
	}
	data, err := os.ReadFile(source)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(destination, data, info.Mode().Perm()); err != nil {
		t.Fatal(err)
	}
}
