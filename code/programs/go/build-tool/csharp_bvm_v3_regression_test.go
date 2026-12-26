package main

import (
	"fmt"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func writeCSharpFixtureFile(t *testing.T, root, relative string, contents []byte) {
	t.Helper()
	path := filepath.Join(root, filepath.FromSlash(relative))
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, contents, 0o644); err != nil {
		t.Fatal(err)
	}
}

func csharpInventoryPaths(files []hasher.BoundedRepositoryFile) map[string]bool {
	paths := make(map[string]bool, len(files))
	for _, file := range files {
		paths[file.Path] = true
	}
	return paths
}

func TestCSharpSourceInventoryAcceptsLiteralBoundariesAndExcludesHiddenRoots(t *testing.T) {
	root := t.TempDir()
	accepted := []string{
		"code/packages/csharp/test-bootstrap/Safe.cs",
		"code/packages/csharp/test-bootstrap/.cs",
		"code/packages/csharp/test-bootstrap/.hidden.cS",
		"code/packages/csharp/test-bootstrap/src/Prefix.Cs",
		"code/packages/csharp/test-bootstrap/src/Suffix.CS",
		"code/packages/csharp/test-bootstrap/src/tests/NestedTests.cs",
		"code/packages/csharp/test-bootstrap/src/cli/NestedCli.cs",
		"code/packages/csharp/test-bootstrap/src/bin/NestedBin.cs",
		"code/packages/csharp/test-bootstrap/src/obj/NestedObj.cs",
	}
	deep := "code/packages/csharp/test-bootstrap"
	for i := 0; i < 33; i++ {
		deep += "/d" + string(rune('a'+i%26))
	}
	accepted = append(accepted, deep+"/Deep.cs")
	for _, path := range accepted {
		writeCSharpFixtureFile(t, root, path, []byte("class C {}\n"))
	}
	for _, excluded := range []string{
		"code/packages/csharp/test-bootstrap/tests/RootTests.cs",
		"code/packages/csharp/test-bootstrap/CLI/RootCli.cs",
		"code/packages/csharp/test-bootstrap/BIN/RootBin.cs",
		"code/packages/csharp/test-bootstrap/OBJ/RootObj.cs",
		"code/packages/csharp/test-bootstrap/.hidden/Hidden.cs",
		"code/packages/csharp/test-bootstrap/src/.nested/HiddenNested.cs",
		"code/packages/csharp/test-bootstrap/src/Nope.cs.bak",
	} {
		writeCSharpFixtureFile(t, root, excluded, []byte("class excluded {}\n"))
	}
	files, err := discoverCSharpBoardVMSourceFiles(root)
	if err != nil {
		t.Fatal(err)
	}
	got := csharpInventoryPaths(files)
	for _, path := range accepted {
		if !got[path] {
			t.Errorf("accepted C# source %q was omitted", path)
		}
	}
	for _, path := range []string{
		"code/packages/csharp/test-bootstrap/tests/RootTests.cs",
		"code/packages/csharp/test-bootstrap/CLI/RootCli.cs",
		"code/packages/csharp/test-bootstrap/BIN/RootBin.cs",
		"code/packages/csharp/test-bootstrap/OBJ/RootObj.cs",
		"code/packages/csharp/test-bootstrap/.hidden/Hidden.cs",
		"code/packages/csharp/test-bootstrap/src/.nested/HiddenNested.cs",
		"code/packages/csharp/test-bootstrap/src/Nope.cs.bak",
	} {
		if got[path] {
			t.Errorf("excluded C# source %q was inventoried", path)
		}
	}
	for i := 1; i < len(files); i++ {
		if files[i-1].Path >= files[i].Path {
			t.Fatalf("C# inventory is not strictly sorted at %q/%q", files[i-1].Path, files[i].Path)
		}
	}
	if len(files) != len(accepted) {
		t.Fatalf("C# inventory length = %d, want exact accepted literal count %d", len(files), len(accepted))
	}
}

func TestCSharpSourceInventoryRejectsSymlinkAndPinsIndependentBounds(t *testing.T) {
	root := t.TempDir()
	writeCSharpFixtureFile(t, root, "code/packages/csharp/test-bootstrap/Real.cs", []byte("class C {}\n"))
	link := filepath.Join(root, "code/packages/csharp/test-bootstrap/link.cs")
	if err := os.Symlink(filepath.Join(root, "code/packages/csharp/test-bootstrap/Real.cs"), link); err != nil {
		t.Skipf("symlink unavailable: %v", err)
	}
	if _, err := discoverCSharpBoardVMSourceFiles(root); err == nil {
		t.Fatal("symlink input must fail closed")
	}
	if csharpSourceInventoryPage != 256 || csharpSourceInventoryEntries != 100_000 ||
		csharpSourceInventoryPathBytes != 4096 || csharpSourceInventoryPathTotal != 32*1024*1024 {
		t.Fatal("C# inventory bounds drifted from the accepted contract")
	}
}

func TestCSharpPackageHashChangesOnlyForAcceptedSourceAndRestores(t *testing.T) {
	const globalJSONPath = "code/packages/csharp/board-vm-protocol/global.json"
	root := t.TempDir()
	for _, path := range csharpBoardVMProtocolStaticInputPaths() {
		writeCSharpFixtureFile(t, root, path, []byte("authority\n"))
	}
	writeCSharpFixtureFile(t, root, "code/packages/csharp/board-vm-protocol/marker", []byte("package\n"))
	writeCSharpFixtureFile(t, root, "code/packages/csharp/test-bootstrap/CodingAdventures.TestBootstrap.csproj", []byte("<Project />\n"))
	writeCSharpFixtureFile(t, root, "code/packages/csharp/test-bootstrap/src/Accepted.cs", []byte("one\n"))
	writeCSharpFixtureFile(t, root, "code/packages/csharp/test-bootstrap/tests/Excluded.cs", []byte("one\n"))
	const initialGlobalJSON = `{
  "sdk": {
    "version": "10.0.404",
    "rollForward": "disable",
    "allowPrerelease": false
  }
}
`
	writeCSharpFixtureFile(t, root, globalJSONPath, []byte(initialGlobalJSON))
	pkg := discovery.Package{Name: "csharp/board-vm-protocol", Language: "csharp", Path: filepath.Join(root, "code/packages/csharp/board-vm-protocol")}
	hash := func() string {
		t.Helper()
		value, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatal(err)
		}
		return value
	}
	initial := hash()
	writeCSharpFixtureFile(t, root, "code/packages/csharp/test-bootstrap/src/Accepted.cs", []byte("two\n"))
	if changed := hash(); changed == initial {
		t.Fatal("accepted C# source mutation did not change package hash")
	}
	writeCSharpFixtureFile(t, root, "code/packages/csharp/test-bootstrap/src/Accepted.cs", []byte("one\n"))
	if restored := hash(); restored != initial {
		t.Fatalf("restoring accepted source changed hash: got %q want %q", restored, initial)
	}
	mutatedGlobalJSON := []byte(strings.Replace(initialGlobalJSON, "10.0.404", "10.0.403", 1))
	writeCSharpFixtureFile(t, root, globalJSONPath, mutatedGlobalJSON)
	if globalChanged := hash(); globalChanged == initial {
		t.Fatal("global.json mutation did not change package hash")
	}
	writeCSharpFixtureFile(t, root, globalJSONPath, []byte(initialGlobalJSON))
	if globalRestored := hash(); globalRestored != initial {
		t.Fatalf("restoring global.json changed hash: got %q want %q", globalRestored, initial)
	}
	writeCSharpFixtureFile(t, root, "code/packages/csharp/test-bootstrap/tests/Excluded.cs", []byte("two\n"))
	if excluded := hash(); excluded != initial {
		t.Fatalf("excluded root source changed package hash: got %q want %q", excluded, initial)
	}
}

func TestCSharpSharedBVMInputsPreserveJavaRustTypeScriptAndKilnRoutes(t *testing.T) {
	packages := []discovery.Package{
		{Name: "csharp/board-vm-protocol", Language: "csharp"},
		{Name: "java/board-vm-protocol", Language: "java"},
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
		{Name: "go/programs/kiln", Language: "go"},
		{Name: "go/programs/build-tool", Language: "go"},
	}
	for changed, want := range map[string]map[string]bool{
		boardVMCSharpBVM01Path: {"csharp/board-vm-protocol": true, "java/board-vm-protocol": true},
		boardVMCSharpBVM09Path: {"csharp/board-vm-protocol": true, "java/board-vm-protocol": true},
		boardVMProtocolVectorsPath: {
			"csharp/board-vm-protocol": true, "java/board-vm-protocol": true,
			"rust/board-vm-protocol": true, "typescript/board-vm-client": true,
		},
		boardVMProtocolReferencePath: {
			"csharp/board-vm-protocol": true, "java/board-vm-protocol": true,
			"rust/board-vm-protocol": true, "typescript/board-vm-client": true,
		},
		boardVMCSharpWorkflowPath: {
			"csharp/board-vm-protocol": true, "go/programs/kiln": true, "go/programs/build-tool": true,
		},
	} {
		got, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("%s selected %v, err %v; want %v", changed, got, err, want)
		}
	}
	if got := repositoryInputsForPackage("go/board-vm-client"); got != nil {
		t.Fatalf("absent Go Board VM consumer was registered with inputs %v", got)
	}
	withoutCSharp := []discovery.Package{
		{Name: "java/board-vm-protocol", Language: "java"},
		{Name: "unknown/products", Language: "unknown"},
	}
	if _, err := repositoryInputConsumersForChange([]string{boardVMCSharpBVM13Path}, withoutCSharp, "all"); err == nil || !strings.Contains(err.Error(), "csharp/board-vm-protocol") {
		t.Fatalf("BVM13 without C# consumer did not name missing C# consumer: %v", err)
	}
	withoutCSharpWithKiln := []discovery.Package{
		{Name: "java/board-vm-protocol", Language: "java"},
		{Name: "go/programs/kiln", Language: "go"},
		{Name: "go/programs/build-tool", Language: "go"},
	}
	if _, err := repositoryInputConsumersForChange([]string{boardVMCSharpWorkflowPath}, withoutCSharpWithKiln, "all"); err == nil || !strings.Contains(err.Error(), "csharp/board-vm-protocol") {
		t.Fatalf("workflow without C# consumer did not name missing C# consumer: %v", err)
	}
}

func TestCSharpRepositoryInputHashCaseTableRestores(t *testing.T) {
	root := t.TempDir()
	expectedStatic := []string{
		"code/specs/BVM13-csharp-board-vm-protocol-foundation.md",
		"code/specs/BVM01-board-vm-protocol.md",
		"code/specs/BVM09-board-vm-protocol-conformance-corpus.md",
		"code/packages/csharp/test-bootstrap/CodingAdventures.TestBootstrap.csproj",
		"code/scripts/board_vm_csharp_sdk_selector.py",
		"code/scripts/tests/test_board_vm_csharp_sdk_selector.py",
		".github/workflows/ci.yml",
		"code/fixtures/board-vm/protocol/v1/frames.tsv",
		"code/fixtures/board-vm/protocol/v1/reference.py",
	}
	if !reflect.DeepEqual(csharpBoardVMProtocolStaticInputPaths(), expectedStatic) {
		t.Fatalf("static C# input authority changed: got %v, want %v", csharpBoardVMProtocolStaticInputPaths(), expectedStatic)
	}
	originals := make(map[string][]byte, len(expectedStatic))
	for i, path := range expectedStatic {
		originals[path] = []byte(fmt.Sprintf("authority-%02d\n", i))
		writeCSharpFixtureFile(t, root, path, originals[path])
	}
	packageSource := "code/packages/csharp/board-vm-protocol/BoardVmCodec.cs"
	writeCSharpFixtureFile(t, root, packageSource, []byte("// baseline production source\n"))
	writeCSharpFixtureFile(t, root, "code/packages/csharp/board-vm-protocol/global.json", []byte("{\"sdk\":{\"version\":\"10.0.404\"}}\n"))
	pkg := discovery.Package{
		Name:     "csharp/board-vm-protocol",
		Language: "csharp",
		Path:     filepath.Join(root, "code/packages/csharp/board-vm-protocol"),
	}
	hash := func() string {
		t.Helper()
		value, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatal(err)
		}
		return value
	}
	baseline := hash()
	for i, path := range expectedStatic {
		changed := append(append([]byte(nil), originals[path]...), []byte(fmt.Sprintf("changed-%02d\n", i))...)
		writeCSharpFixtureFile(t, root, path, changed)
		got, err := repositoryInputConsumersForChange([]string{path}, []discovery.Package{pkg}, "csharp")
		if err != nil || !reflect.DeepEqual(got, map[string]bool{"csharp/board-vm-protocol": true}) {
			t.Fatalf("exact authority %q consumers = %v, err %v", path, got, err)
		}
		if after := hash(); after == baseline {
			t.Fatalf("exact authority mutation %q did not change package hash", path)
		}
		writeCSharpFixtureFile(t, root, path, originals[path])
		if restored := hash(); restored != baseline {
			t.Fatalf("restoring exact authority %q changed hash: got %q want %q", path, restored, baseline)
		}
	}

	nearMisses := []string{
		"code/specs/BVM13-csharp-board-vm-protocol-foundation.md.bak",
		"code/specs/BVM01-board-vm-protocol.md.bak",
		"code/specs/BVM09-board-vm-protocol-conformance-corpus.md.bak",
		"code/packages/csharp/test-bootstrap/CodingAdventures.TestBootstrap.csproj.bak",
		"code/scripts/board_vm_csharp_sdk_selector.py.bak",
		"code/scripts/tests/test_board_vm_csharp_sdk_selector.py.bak",
		".github/workflows/ci.yml.bak",
		"code/fixtures/board-vm/protocol/v1/frames.tsv.bak",
		"code/fixtures/board-vm/protocol/v1/reference.py.bak",
		"code/packages/csharp/test-bootstrap/tests/Excluded.cs",
		"code/packages/csharp/test-bootstrap/cli/Excluded.cs",
		"code/packages/csharp/test-bootstrap/BIN/Excluded.CS",
		"code/packages/csharp/test-bootstrap/obj/Excluded.cs",
		"code/packages/csharp/test-bootstrap/.hidden/Excluded.cs",
		"code/packages/csharp/test-bootstrap/src/.nested/Excluded.cs",
		"code/packages/csharp/test-bootstrap/L0/Runner.cs.bak",
		"code/packages/csharp/test-bootstrap/L0\\Runner.cs",
	}
	for _, path := range nearMisses {
		if got, err := repositoryInputConsumersForChange([]string{path}, []discovery.Package{pkg}, "csharp"); err != nil || len(got) != 0 {
			t.Fatalf("near-miss %q selected consumers %v, err %v", path, got, err)
		}
		// A backslash is a literal filename byte on Linux but a path
		// separator on Windows. Keep its contract check at the classifier
		// boundary instead of creating a host-dependent filesystem path.
		if strings.Contains(path, `\`) {
			continue
		}
		writeCSharpFixtureFile(t, root, path, []byte("near-miss\n"))
		if after := hash(); after != baseline {
			t.Fatalf("near-miss %q changed package hash: got %q want %q", path, after, baseline)
		}
		if err := os.Remove(filepath.Join(root, filepath.FromSlash(path))); err != nil {
			t.Fatalf("remove near-miss %q: %v", path, err)
		}
	}
	if after := hash(); after != baseline {
		t.Fatalf("removing near-miss files changed package hash: got %q want %q", after, baseline)
	}

	acceptedDynamic := "code/packages/csharp/test-bootstrap/L0/Dynamic.cs"
	if got, err := repositoryInputConsumersForChange([]string{acceptedDynamic}, []discovery.Package{pkg}, "csharp"); err != nil || !reflect.DeepEqual(got, map[string]bool{"csharp/board-vm-protocol": true}) {
		t.Fatalf("accepted dynamic C# source consumers = %v, err %v", got, err)
	}
	writeCSharpFixtureFile(t, root, acceptedDynamic, []byte("// dynamic add\n"))
	added := hash()
	if added == baseline {
		t.Fatal("adding an accepted dynamic source did not change package hash")
	}
	writeCSharpFixtureFile(t, root, acceptedDynamic, []byte("// dynamic edit\n"))
	if edited := hash(); edited == added || edited == baseline {
		t.Fatalf("editing accepted dynamic source produced hash %q; add=%q baseline=%q", edited, added, baseline)
	}
	if err := os.Remove(filepath.Join(root, filepath.FromSlash(acceptedDynamic))); err != nil {
		t.Fatalf("remove accepted dynamic source: %v", err)
	}
	if deleted := hash(); deleted != baseline {
		t.Fatalf("deleting accepted dynamic source did not restore hash: got %q want %q", deleted, baseline)
	}

	writeCSharpFixtureFile(t, root, packageSource, []byte("// changed production source\n"))
	if changed := hash(); changed == baseline {
		t.Fatal("editing BoardVmCodec.cs did not change package hash")
	}
	writeCSharpFixtureFile(t, root, packageSource, []byte("// baseline production source\n"))
	if restored := hash(); restored != baseline {
		t.Fatalf("restoring BoardVmCodec.cs changed hash: got %q want %q", restored, baseline)
	}
}
