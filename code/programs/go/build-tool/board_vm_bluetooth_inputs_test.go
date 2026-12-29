package main

import (
	"encoding/json"
	"errors"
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
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/plan"
)

// canonicalBluetoothTempDir canonicalizes only this test-owned fixture root.
// The production repository-input boundary intentionally rejects symlinked
// path components; CI temp roots may be aliases on macOS and Windows.
func canonicalBluetoothTempDir(t *testing.T) string {
	t.Helper()
	root, err := filepath.EvalSymlinks(t.TempDir())
	if err != nil {
		t.Fatalf("canonicalize test temp root: %v", err)
	}
	return root
}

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
	root := canonicalBluetoothTempDir(t)
	packagePath := filepath.Join(root, "code", "packages", "rust", "board-vm-bluetooth")
	if err := os.MkdirAll(packagePath, 0o755); err != nil {
		t.Fatal(err)
	}
	for relative, contents := range map[string]string{
		"BUILD":      "echo BLE graph fixture\n",
		"Cargo.toml": "[package]\nname='board-vm-bluetooth'\nversion='0.1.0'\n",
	} {
		if err := os.WriteFile(filepath.Join(packagePath, filepath.FromSlash(relative)), []byte(contents), 0o644); err != nil {
			t.Fatal(err)
		}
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
	wantExport := []string{
		".cargo/config", ".cargo/config.toml",
		"code/packages/rust/.cargo/config", "code/packages/rust/.cargo/config.toml",
		"code/packages/rust/Cargo.lock", "code/packages/rust/Cargo.toml",
		"code/packages/rust/board-vm-bluetooth/BUILD",
		"code/scripts/board_vm_bluetooth_write_controls.py",
		"code/scripts/tests/test_board_vm_bluetooth_write_controls.py",
		"code/scripts/warrant_negctl.py", "rust-toolchain", "rust-toolchain.toml",
	}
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
			for _, input := range boardVMBluetoothWriteControlPaths {
				if strings.HasSuffix(input, "/BUILD") {
					continue
				}
				path := filepath.Join(root, filepath.FromSlash(input))
				if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
					t.Fatal(err)
				}
				if err := os.WriteFile(path, []byte("required graph fixture\n"), 0o644); err != nil {
					t.Fatal(err)
				}
			}
			graphPath := filepath.Join(root, "actual-export.json")
			if err := os.WriteFile(graphPath, exported, 0o644); err != nil {
				t.Fatal(err)
			}
			goPath, err := exec.LookPath("go")
			if err != nil {
				t.Skip("Go executable is unavailable for strict Kiln consumer test")
			}
			_, sourceFile, _, ok := runtime.Caller(0)
			if !ok {
				t.Fatal("locate build-tool test source")
			}
			repositoryRoot := filepath.Clean(filepath.Join(filepath.Dir(sourceFile), "../../../.."))
			kilnRoot := filepath.Join(repositoryRoot, "code", "programs", "go", "kiln")
			command := exec.Command(goPath, "run", "./internal/legacy/testdata/verify_export/main.go", graphPath, root)
			command.Dir = kilnRoot
			output, err := command.CombinedOutput()
			if err != nil {
				t.Fatalf("strict Kiln graph parse/BuildPlan rejected actual exporter bytes: %v\n%s", err, output)
			}
			if len(strings.TrimSpace(string(output))) != 64 {
				t.Fatalf("strict Kiln consumer did not return a package key: %q", output)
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
	repo := canonicalBluetoothTempDir(t)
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
	if err := os.WriteFile(leaf, []byte("[build]\n"), 0o644); err != nil {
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

func TestBoardVMBluetoothOptionalChangesReachEmittedAndReloadedPlans(t *testing.T) {
	git, err := exec.LookPath("git")
	if err != nil {
		t.Skip("git executable is unavailable")
	}
	root := canonicalBluetoothTempDir(t)
	packageRoot := filepath.Join(root, "code", "packages", "rust", "board-vm-bluetooth")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	for relative, contents := range map[string]string{
		"BUILD":      "echo BLE plan fixture\n",
		"Cargo.toml": "[package]\nname='board-vm-bluetooth'\nversion='0.1.0'\n",
		"src/lib.rs": "pub fn plan_fixture() {}\n",
	} {
		path := filepath.Join(packageRoot, filepath.FromSlash(relative))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(contents), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for _, input := range boardVMBluetoothWriteControlPaths {
		if input == "code/packages/rust/board-vm-bluetooth/BUILD" || input == "code/packages/rust/board-vm-bluetooth/Cargo.toml" {
			continue
		}
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		contents := "# mandatory BLE plan input\n"
		if input == "code/packages/rust/Cargo.toml" {
			contents = "[workspace]\nresolver='2'\nmembers=['board-vm-bluetooth']\n"
		} else if input == "code/packages/rust/Cargo.lock" {
			contents = "version = 4\n"
		}
		if err := os.WriteFile(path, []byte(contents), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	runGit := func(args ...string) string {
		t.Helper()
		command := exec.Command(git, args...)
		command.Dir = root
		output, err := command.CombinedOutput()
		if err != nil {
			t.Fatalf("git %v failed: %v\n%s", args, err, output)
		}
		return string(output)
	}
	runGit("init", "-q")
	runGit("config", "user.name", "BLE plan test")
	runGit("config", "user.email", "ble-plan@example.invalid")
	runGit("add", ".")
	runGit("commit", "-qm", "plan baseline")
	base := strings.TrimSpace(runGit("rev-parse", "HEAD"))
	commit := func(message string) {
		t.Helper()
		runGit("add", "-A")
		runGit("commit", "-qm", message)
	}
	planForCurrentDiff := func(wantSelected bool, label string) {
		t.Helper()
		planPath := filepath.Join(root, label+"-plan.json")
		output := runBuildToolPlanProcess(t,
			"-root", root, "-language", "rust", "-diff-base", base,
			"-ci-gates=", "-validate-build-files=false", "-emit-plan", planPath,
		)
		builtPlan, err := plan.Read(planPath, anyFiles)
		if err != nil {
			t.Fatalf("read emitted plan for %s: %v; output=%s", label, err, output)
		}
		selected := slices.Contains(builtPlan.AffectedPackages, "rust/board-vm-bluetooth")
		if selected != wantSelected {
			t.Fatalf("emitted plan selection for %s = %v, want %v; affected=%v output=%s", label, selected, wantSelected, builtPlan.AffectedPackages, output)
		}
		if wantSelected {
			args := []string{
				"-root", root, "-language", "rust", "-plan-file", planPath,
				"-ci-gates=", "-validate-build-files=false", "-dry-run",
			}
			encoded, err := json.Marshal(args)
			if err != nil {
				t.Fatal(err)
			}
			command := exec.Command(os.Args[0], "-test.run=^TestBuildToolPlanProcessHelper$")
			command.Env = append(os.Environ(), planProcessArgsEnv+"="+string(encoded))
			replayBytes, replayErr := command.CombinedOutput()
			replay := string(replayBytes)
			if !strings.Contains(replay, "Loaded plan:") || !strings.Contains(replay, "rust/board-vm-bluetooth") {
				t.Fatalf("reloaded plan omitted BLE affected package for %s: %s", label, replay)
			}
			if label == "directory-child" {
				if replayErr == nil || !strings.Contains(replay, "HASH_PACKAGE_FAILED") {
					t.Fatalf("reloaded directory refusal should be selected then rejected by hashing: err=%v output=%s", replayErr, replay)
				}
			} else if replayErr != nil {
				t.Fatalf("reloaded plan failed for %s: %v\n%s", label, replayErr, replay)
			}
		}
	}

	leaf := filepath.Join(root, filepath.FromSlash(boardVMBluetoothOptionalRefusalPaths[0]))
	if err := os.MkdirAll(filepath.Dir(leaf), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(leaf, nil, 0o644); err != nil {
		t.Fatal(err)
	}
	commit("add optional refusal file")
	planForCurrentDiff(true, "optional-add")
	base = strings.TrimSpace(runGit("rev-parse", "HEAD"))
	if err := os.WriteFile(leaf, []byte("[build]\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	commit("change optional refusal file")
	planForCurrentDiff(true, "optional-change")
	base = strings.TrimSpace(runGit("rev-parse", "HEAD"))
	near := filepath.Join(root, ".cargo", "config.bak")
	if err := os.WriteFile(near, []byte("lookalike\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	commit("add lookalike")
	planForCurrentDiff(false, "near-match")
	base = strings.TrimSpace(runGit("rev-parse", "HEAD"))
	runGit("rm", "-q", filepath.ToSlash(boardVMBluetoothOptionalRefusalPaths[0]))
	commit("delete optional refusal file")
	planForCurrentDiff(true, "optional-delete")
	base = strings.TrimSpace(runGit("rev-parse", "HEAD"))
	directoryChild := filepath.Join(root, "rust-toolchain", "child")
	if err := os.MkdirAll(filepath.Dir(directoryChild), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(directoryChild, []byte("directory input\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	commit("add directory refusal descendant")
	planForCurrentDiff(true, "directory-child")
}

func TestBoardVMBluetoothInputsChangeActualPackageHash(t *testing.T) {
	root := canonicalBluetoothTempDir(t)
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
	root := canonicalBluetoothTempDir(t)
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
			root := canonicalBluetoothTempDir(t)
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

func TestBoardVMBluetoothOptionalPathRequiresItsAncestors(t *testing.T) {
	root := canonicalBluetoothTempDir(t)
	if _, err := snapshotOneBoardVMBluetoothOptionalInput(root, ".cargo/config"); err == nil {
		t.Fatal("missing optional-input ancestor was treated as an absent leaf")
	}
	if err := os.Mkdir(filepath.Join(root, ".cargo"), 0o755); err != nil {
		t.Fatal(err)
	}
	state, err := snapshotOneBoardVMBluetoothOptionalInput(root, ".cargo/config")
	if err != nil {
		t.Fatalf("missing optional leaf with existing ancestors: %v", err)
	}
	if state.present {
		t.Fatal("missing optional leaf was treated as present")
	}
}

func TestBoardVMBluetoothOptionalRootAndPathShapeRefusals(t *testing.T) {
	for _, test := range []struct {
		name string
		root func(t *testing.T) string
	}{
		{name: "missing-root", root: func(t *testing.T) string {
			t.Helper()
			return filepath.Join(canonicalBluetoothTempDir(t), "missing")
		}},
		{name: "file-root", root: func(t *testing.T) string {
			t.Helper()
			path := filepath.Join(canonicalBluetoothTempDir(t), "root-file")
			if err := os.WriteFile(path, []byte("not a directory"), 0o644); err != nil {
				t.Fatal(err)
			}
			return path
		}},
	} {
		t.Run(test.name, func(t *testing.T) {
			root := test.root(t)
			if _, _, _, err := snapshotBoardVMBluetoothOptionalInputs(root); err == nil {
				t.Fatal("invalid optional-input root was accepted")
			}
		})
	}

	root := canonicalBluetoothTempDir(t)
	for _, path := range []string{"", ".", "../outside", ".cargo/../../outside", filepath.Join(root, "absolute")} {
		t.Run("path-"+strings.ReplaceAll(path, "/", "_"), func(t *testing.T) {
			if _, err := snapshotOneBoardVMBluetoothOptionalInput(root, path); err == nil {
				t.Fatalf("invalid optional path %q was accepted", path)
			}
		})
	}
}

func TestBoardVMBluetoothOptionalSnapshotRejectsSymlinkedAncestor(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("symlink creation may require elevated privileges on Windows")
	}
	root := canonicalBluetoothTempDir(t)
	actual := filepath.Join(root, "actual")
	if err := os.Mkdir(actual, 0o755); err != nil {
		t.Fatal(err)
	}
	ensureBoardVMBluetoothFixturePackage(t, actual)
	if _, present, _, err := snapshotBoardVMBluetoothOptionalInputs(actual); err != nil {
		t.Fatalf("canonical real root should admit an optional-input snapshot: %v", err)
	} else if len(present) != 0 {
		t.Fatalf("fixture has unexpected optional refusal inputs: %v", present)
	}
	linked := filepath.Join(root, "linked")
	if err := os.Symlink(actual, linked); err != nil {
		t.Skipf("symlink creation unavailable: %v", err)
	}
	if _, _, _, err := snapshotBoardVMBluetoothOptionalInputs(linked); err == nil {
		t.Fatal("symlinked optional-input root was accepted")
	} else if !strings.Contains(err.Error(), "BLE optional-input root has a symlink ancestor or reparse component") {
		t.Fatalf("linked root refusal = %v; want root-component refusal", err)
	}
}

func TestBoardVMBluetoothOrdinaryRootReplacementWithAbsentOptionalInputsRefuses(t *testing.T) {
	parent := canonicalBluetoothTempDir(t)
	root := filepath.Join(parent, "repo")
	replacement := filepath.Join(parent, "replacement")
	ensureBoardVMBluetoothFixturePackage(t, root)
	ensureBoardVMBluetoothFixturePackage(t, replacement)
	for _, optionalPath := range boardVMBluetoothOptionalRefusalPaths {
		for _, candidate := range []string{root, replacement} {
			path := filepath.Join(candidate, filepath.FromSlash(optionalPath))
			if _, err := os.Lstat(path); !errors.Is(err, os.ErrNotExist) {
				t.Fatalf("fixture unexpectedly has optional input %s under %s: %v", optionalPath, candidate, err)
			}
		}
	}
	packageRoot := filepath.Join(root, "code", "packages", "rust", "board-vm-bluetooth")
	pkg := discovery.Package{Name: "rust/board-vm-bluetooth", Language: "rust", Path: packageRoot}
	statDirectory := func(path string) (os.FileInfo, error) {
		handle, err := os.Open(path)
		if err != nil {
			return nil, err
		}
		info, statErr := handle.Stat()
		closeErr := handle.Close()
		if statErr != nil {
			return nil, statErr
		}
		if closeErr != nil {
			return nil, closeErr
		}
		return info, nil
	}
	originalInfo, err := statDirectory(root)
	if err != nil {
		t.Fatal(err)
	}
	replacementInfo, err := statDirectory(replacement)
	if err != nil {
		t.Fatal(err)
	}
	if os.SameFile(originalInfo, replacementInfo) {
		t.Fatal("root replacement fixture does not use a distinct directory identity")
	}
	swapCompleted := false
	mutatingHash := func(pkg discovery.Package, repoRoot string, inputs []string, limits map[string]int64, contents map[string][]byte) (string, error) {
		value, hashErr := hasher.HashPackageWithRepositoryInputsBoundedAndMemoryFiles(pkg, repoRoot, inputs, limits, contents)
		if hashErr != nil {
			return value, hashErr
		}
		retired := root + ".retired"
		if err := os.Rename(root, retired); err != nil {
			return "", err
		}
		if err := os.Rename(replacement, root); err != nil {
			_ = os.Rename(retired, root)
			return "", err
		}
		swapCompleted = true
		return value, nil
	}
	_, err = hashBoardVMBluetoothWithOptionalRefusals(pkg, root, mutatingHash)
	if !swapCompleted {
		t.Fatalf("ordinary root replacement did not complete: %v", err)
	}
	if err == nil || !strings.Contains(err.Error(), "repository root identity changed") {
		t.Fatalf("same-content ordinary root replacement was not refused by identity: %v", err)
	}
	newInfo, err := statDirectory(root)
	if err != nil {
		t.Fatal(err)
	}
	if os.SameFile(originalInfo, newInfo) {
		t.Fatal("replacement root unexpectedly retained the original filesystem identity")
	}
	if !os.SameFile(replacementInfo, newInfo) {
		t.Fatal("root path does not identify the pre-observed replacement directory")
	}
}

func TestBoardVMBluetoothOptionalMembershipChangeDuringHashRefuses(t *testing.T) {
	root := canonicalBluetoothTempDir(t)
	ensureBoardVMBluetoothFixturePackage(t, root)
	packageRoot := filepath.Join(root, "code", "packages", "rust", "board-vm-bluetooth")
	pkg := discovery.Package{Name: "rust/board-vm-bluetooth", Language: "rust", Path: packageRoot}
	path := filepath.Join(root, filepath.FromSlash(boardVMBluetoothOptionalRefusalPaths[3]))
	mutatingHash := func(pkg discovery.Package, repoRoot string, inputs []string, limits map[string]int64, contents map[string][]byte) (string, error) {
		value, err := hasher.HashPackageWithRepositoryInputsBoundedAndMemoryFiles(pkg, repoRoot, inputs, limits, contents)
		if err == nil {
			err = os.WriteFile(path, []byte("appeared during hash"), 0o644)
		}
		return value, err
	}
	if _, err := hashBoardVMBluetoothWithOptionalRefusals(pkg, root, mutatingHash); err == nil {
		t.Fatal("optional input appearing during package hashing was accepted")
	}
}

func TestBoardVMBluetoothOptionalModeChangeDuringHashRefuses(t *testing.T) {
	root := canonicalBluetoothTempDir(t)
	ensureBoardVMBluetoothFixturePackage(t, root)
	packageRoot := filepath.Join(root, "code", "packages", "rust", "board-vm-bluetooth")
	path := filepath.Join(root, filepath.FromSlash(boardVMBluetoothOptionalRefusalPaths[0]))
	if err := os.WriteFile(path, []byte("unchanged contents\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.Chmod(path, 0o644); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := os.Chmod(path, 0o644); err != nil {
			t.Errorf("restore fixture writability before temp cleanup: %v", err)
		}
	})
	pkg := discovery.Package{Name: "rust/board-vm-bluetooth", Language: "rust", Path: packageRoot}
	mutationObserved := false
	mutatingHash := func(pkg discovery.Package, repoRoot string, inputs []string, limits map[string]int64, contents map[string][]byte) (string, error) {
		value, err := hasher.HashPackageWithRepositoryInputsBoundedAndMemoryFiles(pkg, repoRoot, inputs, limits, contents)
		if err == nil {
			before, statErr := os.Lstat(path)
			if statErr != nil {
				return "", statErr
			}
			err = os.Chmod(path, 0o444)
			if err != nil {
				return value, err
			}
			after, statErr := os.Lstat(path)
			if statErr != nil {
				return "", statErr
			}
			if before.Mode().Perm() == after.Mode().Perm() ||
				before.Mode()&0o222 == 0 || after.Mode()&0o222 != 0 ||
				sameOptionalFileVersion(before, after) {
				t.Fatalf("read-only mutation did not change observed metadata: before=%v after=%v", before.Mode(), after.Mode())
			}
			mutationObserved = true
		}
		return value, err
	}
	_, err := hashBoardVMBluetoothWithOptionalRefusals(pkg, root, mutatingHash)
	if !mutationObserved {
		t.Fatalf("read-only fixture mutation did not occur before hash refusal: %v", err)
	}
	if err == nil || !strings.Contains(err.Error(), "membership or identity changed during package hashing") {
		t.Fatalf("observable read-only metadata change was not refused after hashing: %v", err)
	}
}

func TestBoardVMBluetoothRootReplacementAfterHashRefuses(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("directory symlink replacement is exercised on Unix")
	}
	root := canonicalBluetoothTempDir(t)
	ensureBoardVMBluetoothFixturePackage(t, root)
	packageRoot := filepath.Join(root, "code", "packages", "rust", "board-vm-bluetooth")
	pkg := discovery.Package{Name: "rust/board-vm-bluetooth", Language: "rust", Path: packageRoot}
	swapCompleted := false
	mutatingHash := func(pkg discovery.Package, repoRoot string, inputs []string, limits map[string]int64, contents map[string][]byte) (string, error) {
		value, err := hasher.HashPackageWithRepositoryInputsBoundedAndMemoryFiles(pkg, repoRoot, inputs, limits, contents)
		if err != nil {
			return value, err
		}
		moved := root + ".moved"
		if err := os.Rename(root, moved); err != nil {
			return "", err
		}
		if err := os.Symlink(moved, root); err != nil {
			_ = os.Rename(moved, root)
			return "", err
		}
		swapCompleted = true
		return value, nil
	}
	_, err := hashBoardVMBluetoothWithOptionalRefusals(pkg, root, mutatingHash)
	if !swapCompleted {
		t.Fatalf("root replacement setup did not complete: %v", err)
	}
	if err == nil || !strings.Contains(err.Error(), "symlink ancestor") {
		t.Fatal("repository root replacement after hashing was accepted")
	}
}

func TestBoardVMBluetoothHashErrorIsPropagated(t *testing.T) {
	root := canonicalBluetoothTempDir(t)
	ensureBoardVMBluetoothFixturePackage(t, root)
	pkg := discovery.Package{
		Name: "rust/board-vm-bluetooth", Language: "rust",
		Path: filepath.Join(root, "code", "packages", "rust", "board-vm-bluetooth"),
	}
	wantErr := errors.New("fixture hash failure")
	hashFailure := func(discovery.Package, string, []string, map[string]int64, map[string][]byte) (string, error) {
		return "", wantErr
	}
	if _, err := hashBoardVMBluetoothWithOptionalRefusals(pkg, root, hashFailure); !errors.Is(err, wantErr) {
		t.Fatalf("hash error = %v, want propagated %v", err, wantErr)
	}
}

func TestBoardVMBluetoothOptionalHashUsesAdmittedBytesDuringSwapAndRestore(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("atomic same-path replacement behavior is exercised on Unix")
	}
	root := canonicalBluetoothTempDir(t)
	ensureBoardVMBluetoothFixturePackage(t, root)
	optionalPath := boardVMBluetoothOptionalRefusalPaths[0]
	path := filepath.Join(root, filepath.FromSlash(optionalPath))
	if err := os.WriteFile(path, []byte("admitted A\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	packageRoot := filepath.Join(root, "code", "packages", "rust", "board-vm-bluetooth")
	pkg := discovery.Package{Name: "rust/board-vm-bluetooth", Language: "rust", Path: packageRoot}
	actualHash := func(pkg discovery.Package, repoRoot string, inputs []string, limits map[string]int64, contents map[string][]byte) (string, error) {
		return hasher.HashPackageWithRepositoryInputsBoundedAndMemoryFiles(pkg, repoRoot, inputs, limits, contents)
	}
	want, err := hashBoardVMBluetoothWithOptionalRefusals(pkg, root, actualHash)
	if err != nil {
		t.Fatal(err)
	}
	mutatingHash := func(pkg discovery.Package, repoRoot string, inputs []string, limits map[string]int64, contents map[string][]byte) (string, error) {
		admitted := filepath.Join(filepath.Dir(path), "config.admitted")
		if err := os.Rename(path, admitted); err != nil {
			return "", err
		}
		if err := os.WriteFile(path, []byte("replacement B\n"), 0o644); err != nil {
			_ = os.Rename(admitted, path)
			return "", err
		}
		value, hashErr := actualHash(pkg, repoRoot, inputs, limits, contents)
		_ = os.Remove(path)
		restoreErr := os.Rename(admitted, path)
		if hashErr != nil {
			return "", hashErr
		}
		if restoreErr != nil {
			return "", restoreErr
		}
		return value, nil
	}
	got, err := hashBoardVMBluetoothWithOptionalRefusals(pkg, root, mutatingHash)
	if err != nil {
		t.Fatalf("hashing immutable admitted bytes should remain bound to A after restoring A: %v", err)
	}
	if got != want {
		t.Fatalf("hash during A→B→A path swap = %s, want admitted A hash %s", got, want)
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
