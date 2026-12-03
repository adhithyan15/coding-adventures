package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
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
			if !reflect.DeepEqual(pkg.RepoInputs, boardVMBluetoothWriteControlPaths) {
				t.Fatalf("exported Bluetooth repo_inputs = %v, want %v", pkg.RepoInputs, boardVMBluetoothWriteControlPaths)
			}
			return
		}
	}
	t.Fatal("Kiln graph omitted rust/board-vm-bluetooth")
}
