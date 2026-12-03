package main

import (
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestBoardVMBluetoothControlInputsSelectAndHashExactConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-bluetooth", Language: "rust"},
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "python/warrant-oracle", Language: "python"},
	}
	for _, input := range boardVMBluetoothWriteControlPaths {
		if !isBoardVMBluetoothWriteControlInput(input) {
			t.Fatalf("declared input %q is not selected by its predicate", input)
		}
		if input != "code/packages/rust/Cargo.toml" &&
			input != "code/packages/rust/Cargo.lock" &&
			input != "code/packages/rust/.cargo/config.toml" &&
			input != ".cargo/config.toml" &&
			input != "code/packages/rust/board-vm-bluetooth/BUILD" {
			got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
			want := map[string]bool{"rust/board-vm-bluetooth": true}
			if input == "code/scripts/warrant_negctl.py" {
				want["rust/warrant-grammar"] = true
				want["python/warrant-oracle"] = true
			}
			if err != nil || !reflect.DeepEqual(got, want) {
				t.Fatalf("%s selected %v (err %v), want %v", input, got, err, want)
			}
			if got, err := repositoryInputConsumersForChange([]string{input}, packages, "rust"); err != nil {
				t.Fatalf("rust filter for %s: %v", input, err)
			} else if input == "code/scripts/warrant_negctl.py" {
				want := map[string]bool{
					"rust/board-vm-bluetooth": true,
					"rust/warrant-grammar":    true,
				}
				if !reflect.DeepEqual(got, want) {
					t.Fatalf("rust filter for %s selected %v, want %v", input, got, want)
				}
			} else if !reflect.DeepEqual(got, map[string]bool{"rust/board-vm-bluetooth": true}) {
				t.Fatalf("rust filter for %s selected %v", input, got)
			}
		}
	}
	for _, lookalike := range []string{
		"code/scripts/board_vm_bluetooth_write_controls.pyc",
		"code/scripts/tests/test_board_vm_bluetooth_write_controls.py.bak",
		"code/scripts/board_vm_bluetooth_write_controls_extra.py",
		"code/scripts/sub/board_vm_bluetooth_write_controls.py",
	} {
		if isBoardVMBluetoothWriteControlInput(lookalike) {
			t.Errorf("lookalike input %q selected Bluetooth", lookalike)
		}
	}
	if got := repositoryInputsForPackage("rust/board-vm-bluetooth"); !reflect.DeepEqual(got, boardVMBluetoothWriteControlPaths) {
		t.Fatalf("Bluetooth input hash set = %v, want exact declared paths %v", got, boardVMBluetoothWriteControlPaths)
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
	for _, pkg := range graph.Packages {
		if pkg.Name == "rust/board-vm-bluetooth" {
			want := slices.Clone(boardVMBluetoothWriteControlPaths)
			slices.Sort(want)
			if !reflect.DeepEqual(pkg.RepoInputs, want) {
				t.Fatalf("exported Bluetooth repo_inputs = %v, want %v", pkg.RepoInputs, boardVMBluetoothWriteControlPaths)
			}
			return
		}
	}
	t.Fatal("Kiln graph omitted rust/board-vm-bluetooth")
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
		before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.WriteFile(path, []byte("mutated\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		if before == after {
			t.Errorf("mutating declared input %s did not change the actual Rust package hash", input)
		}
	}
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
