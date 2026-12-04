package main

import (
	"encoding/json"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"runtime"
	"slices"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestBoardVMBluetoothControlInputsSelectAndHashExactConsumers(t *testing.T) {
	allInputs := append(append([]string{}, boardVMBluetoothWriteControlRoutePaths...),
		".cargo/config/child", "code/packages/rust/.cargo/config/child",
		"rust-toolchain/child", "rust-toolchain.toml/child")
	for _, input := range allInputs {
		if !isBoardVMBluetoothWriteControlInput(input) {
			t.Fatalf("declared input %q is not selected by its predicate", input)
		}
		packages := matchingRepositoryInputPackages(input)
		if !hasPackage(packages, "rust/board-vm-bluetooth", "rust") {
			t.Fatalf("test inventory omitted BLE consumer for %s", input)
		}
		selected, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || !selected["rust/board-vm-bluetooth"] {
			t.Fatalf("all-language selector omitted BLE for %s: selected=%v err=%v", input, selected, err)
		}
		rustSelected, err := repositoryInputConsumersForChange([]string{input}, packages, "rust")
		if err != nil || !rustSelected["rust/board-vm-bluetooth"] {
			t.Fatalf("Rust selector omitted BLE for %s: selected=%v err=%v", input, rustSelected, err)
		}
		isOptional := false
		for _, optionalPath := range boardVMBluetoothOptionalRefusalPaths {
			if input == optionalPath || strings.HasPrefix(input, optionalPath+"/") {
				isOptional = true
				break
			}
		}
		if isOptional {
			typescriptSelected, err := repositoryInputConsumersForChange([]string{input}, packages, "typescript")
			if err != nil || len(typescriptSelected) != 0 {
				t.Fatalf("TypeScript selector included BLE for %s: selected=%v err=%v", input, typescriptSelected, err)
			}
		}
	}
	for _, lookalike := range []string{
		"code/scripts/board_vm_bluetooth_write_controls.pyc",
		"code/scripts/tests/test_board_vm_bluetooth_write_controls.py.bak",
		"code/scripts/board_vm_bluetooth_write_controls_extra.py",
		"code/scripts/sub/board_vm_bluetooth_write_controls.py",
		"rust-toolchain.toml.bak",
		"rust-toolchain-other/child",
	} {
		if isBoardVMBluetoothWriteControlInput(lookalike) {
			t.Errorf("lookalike input %q selected Bluetooth", lookalike)
		}
	}
	if got := repositoryInputsForPackage("rust/board-vm-bluetooth"); !reflect.DeepEqual(got, boardVMBluetoothWriteControlPaths) {
		t.Fatalf("Bluetooth input hash set = %v, want exact declared paths %v", got, boardVMBluetoothWriteControlPaths)
	}
	if got := repositoryInputsByPackage()["rust/board-vm-bluetooth"]; got == nil || !reflect.DeepEqual(got.paths, boardVMBluetoothWriteControlRoutePaths) {
		t.Fatalf("Bluetooth route export = %v, want %v", got, boardVMBluetoothWriteControlRoutePaths)
	}
	root := t.TempDir()
	packagePath := filepath.Join(root, "code", "packages", "rust", "board-vm-bluetooth")
	if err := os.MkdirAll(packagePath, 0o755); err != nil {
		t.Fatal(err)
	}
	graph, err := buildKilnLegacyGraph([]discovery.Package{{
		Name: "rust/board-vm-bluetooth", Language: "rust", Path: packagePath,
	}}, root)
	if err != nil {
		t.Fatal(err)
	}
	exported, err := json.Marshal(graph)
	if err != nil {
		t.Fatal(err)
	}
	var wire struct {
		Packages []struct {
			Name       string   `json:"name"`
			RepoInputs []string `json:"repo_inputs"`
		} `json:"packages"`
	}
	if err := json.Unmarshal(exported, &wire); err != nil {
		t.Fatalf("parse actual Kiln graph export: %v", err)
	}
	var exportedBluetooth []string
	for _, pkg := range wire.Packages {
		if pkg.Name == "rust/board-vm-bluetooth" {
			exportedBluetooth = pkg.RepoInputs
		}
	}
	wantExport := slices.Clone(boardVMBluetoothWriteControlRoutePaths)
	slices.Sort(wantExport)
	if !reflect.DeepEqual(exportedBluetooth, wantExport) {
		t.Fatalf("serialized Bluetooth repo_inputs = %v, want %v", exportedBluetooth, wantExport)
	}
	for _, pkg := range graph.Packages {
		if pkg.Name == "rust/board-vm-bluetooth" {
			want := slices.Clone(boardVMBluetoothWriteControlRoutePaths)
			slices.Sort(want)
			if !reflect.DeepEqual(pkg.RepoInputs, want) {
				t.Fatalf("exported Bluetooth repo_inputs = %v, want %v", pkg.RepoInputs, boardVMBluetoothWriteControlRoutePaths)
			}
			return
		}
	}
	t.Fatal("Kiln graph omitted rust/board-vm-bluetooth")
}

func TestBoardVMBluetoothOptionalPathsSelectCommittedAddsChangesAndDeletes(t *testing.T) {
	git, err := exec.LookPath("git")
	if err != nil {
		t.Skip("git executable is unavailable")
	}
	repo := t.TempDir()
	runGit := func(args ...string) string {
		t.Helper()
		command := exec.Command(git, args...)
		command.Dir = repo
		output, err := command.CombinedOutput()
		if err != nil {
			t.Fatalf("git %v failed: %v\n%s", args, err, output)
		}
		return string(output)
	}
	runGit("init", "-q")
	runGit("config", "user.name", "BLE input test")
	runGit("config", "user.email", "ble-input@example.invalid")
	seed := filepath.Join(repo, "seed.txt")
	if err := os.WriteFile(seed, []byte("seed\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	runGit("add", "seed.txt")
	runGit("commit", "-qm", "seed")
	base := strings.TrimSpace(runGit("rev-parse", "HEAD"))
	packages := []discovery.Package{{Name: "rust/board-vm-bluetooth", Language: "rust"}}
	assertBLESelected := func() {
		t.Helper()
		head := strings.TrimSpace(runGit("rev-parse", "HEAD"))
		changedText := runGit("diff", "--name-only", "--diff-filter=ACDMRT", base, head)
		changed := strings.Fields(changedText)
		consumers, err := repositoryInputConsumersForChange(changed, packages, "all")
		if err != nil || !consumers["rust/board-vm-bluetooth"] {
			t.Fatalf("committed optional input changes %v did not select BLE: consumers=%v err=%v predicate=%v matching=%v", changed, consumers, err, isBoardVMBluetoothWriteControlInput(strings.TrimSpace(changedText)), matchingRepositoryInputPackages(strings.TrimSpace(changedText)))
		}
	}
	leaf := filepath.Join(repo, filepath.FromSlash(boardVMBluetoothOptionalRefusalPaths[0]))
	if err := os.MkdirAll(filepath.Dir(leaf), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(leaf, nil, 0o644); err != nil {
		t.Fatal(err)
	}
	runGit("add", filepath.ToSlash(boardVMBluetoothOptionalRefusalPaths[0]))
	runGit("commit", "-qm", "add refusal input")
	assertBLESelected()
	base = strings.TrimSpace(runGit("rev-parse", "HEAD"))
	if err := os.WriteFile(leaf, []byte("changed\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	runGit("add", filepath.ToSlash(boardVMBluetoothOptionalRefusalPaths[0]))
	runGit("commit", "-qm", "change refusal input")
	assertBLESelected()
	base = strings.TrimSpace(runGit("rev-parse", "HEAD"))
	runGit("rm", "-q", filepath.ToSlash(boardVMBluetoothOptionalRefusalPaths[0]))
	runGit("commit", "-qm", "remove refusal input")
	assertBLESelected()
	base = strings.TrimSpace(runGit("rev-parse", "HEAD"))
	directoryChild := filepath.Join(repo, "rust-toolchain", "child")
	if err := os.MkdirAll(filepath.Dir(directoryChild), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(directoryChild, []byte("unsupported directory shape\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	runGit("add", "rust-toolchain/child")
	runGit("commit", "-qm", "add refusal directory child")
	assertBLESelected()
	base = strings.TrimSpace(runGit("rev-parse", "HEAD"))
	runGit("rm", "-q", "rust-toolchain/child")
	runGit("commit", "-qm", "remove refusal directory child")
	assertBLESelected()
}

func TestBoardVMBluetoothInputsChangeActualPackageHash(t *testing.T) {
	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "rust", "board-vm-bluetooth")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "marker.rs"), []byte("// package\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	inputs := repositoryInputsForPackage("rust/board-vm-bluetooth")
	for _, input := range inputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "rust/board-vm-bluetooth", Language: "rust", Path: packageRoot}
	for _, input := range inputs {
		before, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatal(err)
		}
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.WriteFile(path, []byte("mutated\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatal(err)
		}
		if before == after {
			t.Errorf("mutating declared input %s did not change the actual Rust package hash", input)
		}
	}
}

func TestBoardVMBluetoothOptionalRefusalFilesChangeAndRestoreActualHash(t *testing.T) {
	root := t.TempDir()
	ensureBoardVMBluetoothFixturePackage(t, root)
	packageRoot := filepath.Join(root, "code", "packages", "rust", "board-vm-bluetooth")
	pkg := discovery.Package{Name: "rust/board-vm-bluetooth", Language: "rust", Path: packageRoot}
	if got := repositoryInputsForPackage(pkg.Name); !reflect.DeepEqual(got, boardVMBluetoothWriteControlPaths) {
		t.Fatalf("rootless required inputs = %v, want %v", got, boardVMBluetoothWriteControlPaths)
	}
	for _, input := range boardVMBluetoothOptionalRefusalPaths {
		path := filepath.Join(root, filepath.FromSlash(input))
		absentHash, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatalf("absent optional path %s: %v", input, err)
		}
		if err := os.WriteFile(path, nil, 0o644); err != nil {
			t.Fatal(err)
		}
		emptyHash, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatalf("empty optional path %s: %v", input, err)
		}
		if emptyHash == absentHash {
			t.Errorf("empty optional path %s did not change the package hash", input)
		}
		if err := os.WriteFile(path, []byte("selected refusal input\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		populatedHash, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatalf("populated optional path %s: %v", input, err)
		}
		if populatedHash == emptyHash {
			t.Errorf("changing optional path %s did not change the package hash", input)
		}
		if err := os.Remove(path); err != nil {
			t.Fatal(err)
		}
		restoredHash, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatalf("removed optional path %s: %v", input, err)
		}
		if restoredHash != absentHash {
			t.Errorf("removing optional path %s did not restore the absent-input hash", input)
		}
	}
}

func TestBoardVMBluetoothOptionalInputTypeAndSymlinkRefusals(t *testing.T) {
	for _, kind := range []string{"directory", "symlink", "oversized"} {
		t.Run(kind, func(t *testing.T) {
			root := t.TempDir()
			ensureBoardVMBluetoothFixturePackage(t, root)
			path := filepath.Join(root, filepath.FromSlash(boardVMBluetoothOptionalRefusalPaths[3]))
			switch kind {
			case "directory":
				if err := os.Mkdir(path, 0o755); err != nil {
					t.Fatal(err)
				}
				if err := os.WriteFile(filepath.Join(path, "child"), []byte("tracked child"), 0o644); err != nil {
					t.Fatal(err)
				}
			case "symlink":
				target := filepath.Join(root, "target")
				if err := os.WriteFile(target, []byte("target"), 0o644); err != nil {
					t.Fatal(err)
				}
				if err := os.Symlink(target, path); err != nil {
					t.Skipf("symlink creation unavailable: %v", err)
				}
			case "oversized":
				if err := os.WriteFile(path, make([]byte, boardVMBluetoothOptionalInputLimit+1), 0o644); err != nil {
					t.Fatal(err)
				}
			}
			pkg := discovery.Package{Name: "rust/board-vm-bluetooth", Language: "rust",
				Path: filepath.Join(root, "code", "packages", "rust", "board-vm-bluetooth")}
			if _, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage); err == nil {
				t.Fatalf("%s optional refusal input was accepted", kind)
			}
		})
	}
}

func TestBoardVMBluetoothOptionalSnapshotRejectsSymlinkedAncestor(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("symlink creation may require elevated privileges on Windows")
	}
	root := t.TempDir()
	actual := filepath.Join(root, "actual")
	if err := os.Mkdir(actual, 0o755); err != nil {
		t.Fatal(err)
	}
	linked := filepath.Join(root, "linked")
	if err := os.Symlink(actual, linked); err != nil {
		t.Skipf("symlink creation unavailable: %v", err)
	}
	if _, _, err := snapshotBoardVMBluetoothOptionalInputs(linked); err == nil {
		t.Fatal("symlinked optional-input root was accepted")
	}
}

func TestBoardVMBluetoothOptionalMembershipChangeDuringHashRefuses(t *testing.T) {
	root := t.TempDir()
	ensureBoardVMBluetoothFixturePackage(t, root)
	packageRoot := filepath.Join(root, "code", "packages", "rust", "board-vm-bluetooth")
	pkg := discovery.Package{Name: "rust/board-vm-bluetooth", Language: "rust", Path: packageRoot}
	path := filepath.Join(root, filepath.FromSlash(boardVMBluetoothOptionalRefusalPaths[3]))
	mutatingHash := func(pkg discovery.Package, repoRoot string, inputs []string, limits map[string]int64) (string, error) {
		value, err := hasher.HashPackageWithRepositoryInputsBounded(pkg, repoRoot, inputs, limits)
		if err == nil {
			err = os.WriteFile(path, []byte("appeared during hash"), 0o644)
		}
		return value, err
	}
	if _, err := hashBoardVMBluetoothWithOptionalRefusals(pkg, root, mutatingHash); err == nil {
		t.Fatal("optional input appearing during package hashing was accepted")
	}
}

func matchingRepositoryInputPackages(input string) []discovery.Package {
	packages := make([]discovery.Package, 0)
	seen := map[string]bool{}
	for _, consumer := range repositoryInputConsumers {
		if consumer.matches(input) && !seen[consumer.name] {
			seen[consumer.name] = true
			packages = append(packages, discovery.Package{Name: consumer.name, Language: consumer.language})
		}
	}
	return packages
}

func hasPackage(packages []discovery.Package, name, language string) bool {
	for _, pkg := range packages {
		if pkg.Name == name && pkg.Language == language {
			return true
		}
	}
	return false
}

func ensureBoardVMBluetoothFixturePackage(t *testing.T, root string) {
	t.Helper()
	packageRoot := filepath.Join(root, "code", "packages", "rust", "board-vm-bluetooth")
	for _, entry := range []struct{ path, contents string }{
		{"Cargo.toml", "[package]\nname = \"board-vm-bluetooth\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"},
		{"BUILD", "echo board-vm-bluetooth-input-fixture\n"},
		{"src/lib.rs", "pub fn fixture() {}\n"},
	} {
		path := filepath.Join(packageRoot, filepath.FromSlash(entry.path))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(entry.contents), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for _, input := range boardVMBluetoothWriteControlPaths {
		path := filepath.Join(root, filepath.FromSlash(input))
		if _, err := os.Stat(path); err == nil {
			continue
		} else if !os.IsNotExist(err) {
			t.Fatal(err)
		}
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("board-vm-bluetooth input fixture\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
}
