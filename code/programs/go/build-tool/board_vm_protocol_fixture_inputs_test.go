package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestBoardVMProtocolCorpusSelectsRustAndTypeScriptConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "rust/board-vm-ir", Language: "rust"},
		{Name: "go/build-tool", Language: "go"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
		{Name: "java/board-vm-protocol", Language: "java"},
	}
	want := map[string]bool{
		"rust/board-vm-protocol":     true,
		"typescript/board-vm-client": true,
		"java/board-vm-protocol":     true,
	}
	for _, input := range []string{boardVMProtocolVectorsPath, boardVMProtocolReferencePath} {
		selected, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || !reflect.DeepEqual(selected, want) {
			t.Errorf("%s (all) selected %v, err %v; want %v", input, selected, err, want)
		}
		for language, expected := range map[string]map[string]bool{
			"go":         {},
			"python":     {},
			"rust":       {"rust/board-vm-protocol": true},
			"typescript": {"typescript/board-vm-client": true},
			"java":       {"java/board-vm-protocol": true},
		} {
			selected, err := repositoryInputConsumersForChange([]string{input}, packages, language)
			if err != nil || !reflect.DeepEqual(selected, expected) {
				t.Errorf("%s (%s) selected %v, err %v; want %v", input, language, selected, err, expected)
			}
		}
	}

	for _, lookalike := range []string{
		boardVMProtocolVectorsPath + ".bak",
		"code/fixtures/board-vm/protocol/v10/frames.tsv",
		"code/fixtures/board-vm/protocol/v1/README.md",
		"code/fixtures/board-vm/protocol/v1/nested/frames.tsv",
		`code\fixtures\board-vm\protocol\v1\frames.tsv`,
	} {
		if isBoardVMProtocolCorpusInput(lookalike) {
			t.Errorf("source-input predicate accepted lookalike %q", lookalike)
		}
		selected, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", lookalike, selected, err)
		}
	}
	if _, err := repositoryInputConsumersForChange([]string{boardVMProtocolVectorsPath}, packages[1:], "all"); err == nil {
		t.Fatal("fixture-only change without its Rust consumer must fail closed")
	}
	if _, err := repositoryInputConsumersForChange([]string{boardVMProtocolVectorsPath}, packages[:3], "typescript"); err == nil {
		t.Fatal("TypeScript-filtered fixture change without its consumer must fail closed")
	}

	wantInputs := []string{boardVMProtocolVectorsPath, boardVMProtocolReferencePath}
	if got := repositoryInputsForPackage("rust/board-vm-protocol"); !reflect.DeepEqual(got, wantInputs) {
		t.Fatalf("fallback hash inputs = %v; want %v", got, wantInputs)
	}
	exported := repositoryInputsByPackage()["rust/board-vm-protocol"]
	if exported == nil || !reflect.DeepEqual(exported.paths, wantInputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Kiln input export = %#v; want exact fixture and oracle paths", exported)
	}
	wantTypeScriptInputs := append(append([]string(nil), wantInputs...), boardVMResponseExchangesPath, boardVMTypeScriptBaseConfigPath, boardVMTypeScriptInputControlsPath, boardVMTypeScriptInputSupervisorPath)
	if got := repositoryInputsForPackage("typescript/board-vm-client"); !reflect.DeepEqual(got, wantTypeScriptInputs) {
		t.Fatalf("TypeScript fallback hash inputs = %v; want %v", got, wantTypeScriptInputs)
	}
	exported = repositoryInputsByPackage()["typescript/board-vm-client"]
	if exported == nil || !reflect.DeepEqual(exported.paths, wantTypeScriptInputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("TypeScript Kiln input export = %#v; want exact fixture, oracle, controller, and supervisor paths", exported)
	}
}

func TestBoardVMResponseExchangeFixtureSelectsHighLevelClients(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "rust/board-vm-client", Language: "rust"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
		{Name: "go/board-vm-client", Language: "go"},
		{Name: "java/board-vm-protocol", Language: "java"},
	}
	want := map[string]bool{
		"rust/board-vm-client":       true,
		"typescript/board-vm-client": true,
	}
	for language, expected := range map[string]map[string]bool{
		"all":        want,
		"rust":       {"rust/board-vm-client": true},
		"typescript": {"typescript/board-vm-client": true},
		"go":         {},
		"java":       {},
	} {
		selected, err := repositoryInputConsumersForChange([]string{boardVMResponseExchangesPath}, packages, language)
		if err != nil || !reflect.DeepEqual(selected, expected) {
			t.Errorf("%s selected %v, err %v; want %v", language, selected, err, expected)
		}
	}
	for _, lookalike := range []string{
		boardVMResponseExchangesPath + ".bak",
		"code/fixtures/board-vm/protocol/v10/response-exchanges.tsv",
		"code/fixtures/board-vm/protocol/v1/nested/response-exchanges.tsv",
		`code\fixtures\board-vm\protocol\v1\response-exchanges.tsv`,
	} {
		if isBoardVMResponseExchangeInput(lookalike) {
			t.Errorf("response-exchange predicate accepted lookalike %q", lookalike)
		}
		selected, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", lookalike, selected, err)
		}
	}
	if _, err := repositoryInputConsumersForChange([]string{boardVMResponseExchangesPath}, packages[2:], "all"); err == nil {
		t.Fatal("fixture-only change without Rust consumer must fail closed")
	}
	if _, err := repositoryInputConsumersForChange([]string{boardVMResponseExchangesPath}, packages[:2], "typescript"); err == nil {
		t.Fatal("TypeScript-filtered fixture change without TypeScript consumer must fail closed")
	}
	wantRustClientInputs := []string{
		boardVMResponseExchangesPath,
		boardVMClientResetControlsPath,
		boardVMClientResetControlsTestPath,
		boardVMTypeScriptInputSupervisorPath,
		boardVMClientRustCargoConfigPath,
	}
	if got := repositoryInputsForPackage("rust/board-vm-client"); !reflect.DeepEqual(got, wantRustClientInputs) {
		t.Fatalf("Rust client fallback inputs = %v; want %v", got, wantRustClientInputs)
	}
	exported := repositoryInputsByPackage()["rust/board-vm-client"]
	if exported == nil || !reflect.DeepEqual(exported.paths, wantRustClientInputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Rust client exported inputs = %#v; want %v", exported, wantRustClientInputs)
	}
	wantJavaInputs := []string{
		"code/specs/BVM12-java-board-vm-protocol-foundation.md",
		"code/specs/BVM01-board-vm-protocol.md",
		"code/specs/BVM09-board-vm-protocol-conformance-corpus.md",
		boardVMProtocolVectorsPath,
		boardVMProtocolReferencePath,
	}
	if got := repositoryInputsForPackage("java/board-vm-protocol"); !reflect.DeepEqual(got, wantJavaInputs) {
		t.Fatalf("Java codec fallback inputs = %v; want BVM01 inputs only", got)
	}
	exported = repositoryInputsByPackage()["java/board-vm-protocol"]
	if exported == nil || !reflect.DeepEqual(exported.paths, wantJavaInputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Java codec exported inputs = %#v; want BVM01 inputs only", exported)
	}
}

func TestBoardVMTypeScriptInputControlsSelectDeclaredConsumers(t *testing.T) {
	// Independent contract pin: do not derive these from the production routing
	// slice, or removing a declared input could silently shrink this test.
	wantBluetoothInputs := []string{
		".cargo/config.toml",
		"code/packages/rust/.cargo/config.toml",
		"code/packages/rust/Cargo.lock",
		"code/packages/rust/Cargo.toml",
		"code/packages/rust/board-vm-bluetooth/BUILD",
		"code/scripts/board_vm_bluetooth_write_controls.py",
		"code/scripts/tests/test_board_vm_bluetooth_write_controls.py",
		"code/scripts/warrant_negctl.py",
	}
	if got := repositoryInputsForPackage("rust/board-vm-bluetooth"); !reflect.DeepEqual(got, wantBluetoothInputs) {
		t.Fatalf("Bluetooth controller inputs = %v; want independently pinned %v", got, wantBluetoothInputs)
	}
	bluetoothPackageInventory := []discovery.Package{{Name: "rust/board-vm-bluetooth", Language: "rust"}}
	for _, consumer := range repositoryInputConsumers {
		bluetoothPackageInventory = append(bluetoothPackageInventory, discovery.Package{Name: consumer.name, Language: consumer.language})
	}
	for _, input := range wantBluetoothInputs {
		selected, err := repositoryInputConsumersForChange([]string{input}, bluetoothPackageInventory, "all")
		if err != nil || !selected["rust/board-vm-bluetooth"] {
			t.Errorf("independent input %s selected %v, err %v; want Bluetooth consumer", input, selected, err)
		}
	}

	packages := []discovery.Package{
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "rust/board-vm-client", Language: "rust"},
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "rust/board-vm-bluetooth", Language: "rust"},
		{Name: "rust/vos-pool-any", Language: "rust"},
		{Name: "rust/vos-pool-bitmap", Language: "rust"},
		{Name: "rust/vos-sched-any", Language: "rust"},
		{Name: "rust/vos-sched-fp-bitmap", Language: "rust"},
		{Name: "rust/vos-sched-rr", Language: "rust"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
		{Name: "typescript/game-input-frame", Language: "typescript"},
		{Name: "python/warrant-oracle", Language: "python"},
		{Name: "go/build-tool", Language: "go"},
	}
	for _, testCase := range []struct {
		input  string
		all    map[string]bool
		rust   map[string]bool
		python map[string]bool
	}{
		{
			input:  boardVMTypeScriptInputControlsPath,
			all:    map[string]bool{"typescript/board-vm-client": true},
			rust:   map[string]bool{},
			python: map[string]bool{},
		},
		{
			input: boardVMTypeScriptBaseConfigPath,
			all: map[string]bool{
				"typescript/board-vm-client":  true,
				"typescript/game-input-frame": true,
			},
			rust:   map[string]bool{},
			python: map[string]bool{},
		},
		{
			input: boardVMTypeScriptInputSupervisorPath,
			all: map[string]bool{
				"typescript/board-vm-client": true,
				"rust/warrant-grammar":       true,
				"rust/board-vm-bluetooth":    true,
				"rust/board-vm-client":       true,
				"python/warrant-oracle":      true,
				"rust/vos-pool-any":          true,
				"rust/vos-pool-bitmap":       true,
				"rust/vos-sched-any":         true,
				"rust/vos-sched-fp-bitmap":   true,
				"rust/vos-sched-rr":          true,
			},
			rust: map[string]bool{
				"rust/warrant-grammar":     true,
				"rust/board-vm-bluetooth":  true,
				"rust/vos-pool-any":        true,
				"rust/vos-pool-bitmap":     true,
				"rust/vos-sched-any":       true,
				"rust/vos-sched-fp-bitmap": true,
				"rust/vos-sched-rr":        true,
				"rust/board-vm-client":     true,
			},
			python: map[string]bool{"python/warrant-oracle": true},
		},
	} {
		input := testCase.input
		selected, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || !reflect.DeepEqual(selected, testCase.all) {
			t.Errorf("%s (all) selected %v, err %v; want %v", input, selected, err, testCase.all)
		}
		selected, err = repositoryInputConsumersForChange([]string{input}, packages, "typescript")
		wantTypeScript := map[string]bool{"typescript/board-vm-client": true}
		if input == boardVMTypeScriptBaseConfigPath {
			wantTypeScript["typescript/game-input-frame"] = true
		}
		if err != nil || !reflect.DeepEqual(selected, wantTypeScript) {
			t.Errorf("%s (typescript) selected %v, err %v; want %v", input, selected, err, wantTypeScript)
		}
		selected, err = repositoryInputConsumersForChange([]string{input}, packages, "rust")
		if err != nil || !reflect.DeepEqual(selected, testCase.rust) {
			t.Errorf("%s (rust) selected %v, err %v; want %v", input, selected, err, testCase.rust)
		}
		selected, err = repositoryInputConsumersForChange([]string{input}, packages, "python")
		if err != nil || !reflect.DeepEqual(selected, testCase.python) {
			t.Errorf("%s (python) selected %v, err %v; want %v", input, selected, err, testCase.python)
		}
	}
	for _, lookalike := range []string{
		boardVMTypeScriptBaseConfigPath + ".bak",
		boardVMTypeScriptInputControlsPath + ".bak",
		"code/scripts/nested/board_vm_typescript_input_controls.py",
		`code\scripts\board_vm_typescript_input_controls.py`,
	} {
		if isBoardVMTypeScriptInputControl(lookalike) {
			t.Errorf("TypeScript input-control predicate accepted lookalike %q", lookalike)
		}
		selected, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", lookalike, selected, err)
		}
	}
	if _, err := repositoryInputConsumersForChange([]string{boardVMTypeScriptInputControlsPath}, packages[:1], "typescript"); err == nil {
		t.Fatal("TypeScript input-control change without its declared consumer must fail closed")
	}
	if _, err := repositoryInputConsumersForChange([]string{boardVMTypeScriptBaseConfigPath}, packages[:2], "typescript"); err == nil {
		t.Fatal("shared TypeScript config change without its declared consumers must fail closed")
	}
	warrantInputs := repositoryInputsByPackage()["rust/warrant-grammar"]
	foundSupervisor := false
	if warrantInputs != nil {
		for _, input := range warrantInputs.paths {
			if input == boardVMTypeScriptInputSupervisorPath {
				foundSupervisor = true
				break
			}
		}
	}
	if !foundSupervisor {
		t.Fatal("shared supervisor source is missing from the Warrant consumer's exported build inputs")
	}
}

func TestBoardVMBluetoothUniqueScriptRegistrationOmissionIsDetected(t *testing.T) {
	const uniqueScript = "code/scripts/board_vm_bluetooth_write_controls.py"
	// This path is deliberately unique to the BLE controller; unlike Cargo
	// manifests/config, another package's global route cannot mask its removal.
	original := append([]string(nil), boardVMBluetoothWriteControlPaths...)
	defer func() { boardVMBluetoothWriteControlPaths = original }()

	root := canonicalBluetoothTempDir(t)
	packageRoot := filepath.Join(root, "code/packages/rust/board-vm-bluetooth")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "marker"), []byte("package\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, input := range boardVMBluetoothWriteControlPaths {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("baseline input\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{
		Name: "rust/board-vm-bluetooth", Language: "rust", Path: packageRoot,
	}
	baselineHash, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if err != nil {
		t.Fatal(err)
	}
	scriptPath := filepath.Join(root, filepath.FromSlash(uniqueScript))
	if err := os.WriteFile(scriptPath, []byte("controller changed once\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	registeredChangeHash, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if err != nil {
		t.Fatal(err)
	}
	if registeredChangeHash == baselineHash {
		t.Fatal("production hasher omitted the unique external control script")
	}

	// Apply the narrow omission mutant to the production route data. Both the
	// actual selector and production hash dispatcher must now miss this script.
	boardVMBluetoothWriteControlPaths = make([]string, 0, len(original)-1)
	for _, input := range original {
		if input != uniqueScript {
			boardVMBluetoothWriteControlPaths = append(boardVMBluetoothWriteControlPaths, input)
		}
	}
	selected, selectErr := repositoryInputConsumersForChange([]string{uniqueScript}, []discovery.Package{pkg}, "all")
	mutantHash, hashErr := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if selectErr != nil || selected[pkg.Name] {
		// A passing test under the mutant means the selector omission escaped.
		t.Fatalf("omission control not detected by actual selector: selected=%v err=%v", selected, selectErr)
	}
	if hashErr != nil {
		t.Fatal(hashErr)
	}
	if err := os.WriteFile(scriptPath, []byte("controller changed twice\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterOmittedMutationHash, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if err != nil {
		t.Fatal(err)
	}
	if afterOmittedMutationHash != mutantHash {
		t.Fatalf("omission mutant did not remove script from actual hash: before=%s after=%s", mutantHash, afterOmittedMutationHash)
	}
}

func TestBoardVMResetControlsSelectAndHashRustClient(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-client", Language: "rust"},
		{Name: "rust/board-vm-bluetooth", Language: "rust"},
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "rust/fixed-point", Language: "rust"},
		{Name: "rust/game-clock", Language: "rust"},
		{Name: "rust/ca-assurance-report", Language: "rust"},
		{Name: "rust/warrant-ir", Language: "rust"},
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "rust/vos-pool-any", Language: "rust"},
		{Name: "rust/vos-pool-bitmap", Language: "rust"},
		{Name: "rust/vos-sched-any", Language: "rust"},
		{Name: "rust/vos-sched-fp-bitmap", Language: "rust"},
		{Name: "rust/vos-sched-rr", Language: "rust"},
		{Name: "python/warrant-oracle", Language: "python"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
		{Name: "typescript/game-input-frame", Language: "typescript"},
		{Name: "go/build-tool", Language: "go"},
	}
	wantInputs := []string{
		boardVMResponseExchangesPath,
		boardVMClientResetControlsPath,
		boardVMClientResetControlsTestPath,
		boardVMTypeScriptInputSupervisorPath,
		boardVMClientRustCargoConfigPath,
	}
	for _, input := range wantInputs {
		all, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil {
			t.Fatalf("select %s (all): %v", input, err)
		}
		rust, err := repositoryInputConsumersForChange([]string{input}, packages, "rust")
		if err != nil || !rust["rust/board-vm-client"] {
			t.Errorf("%s (rust) selected %v, err %v", input, rust, err)
		}
		if !all["rust/board-vm-client"] {
			t.Errorf("%s did not select rust/board-vm-client: %v", input, all)
		}
		if input != boardVMResponseExchangesPath && input != boardVMTypeScriptInputSupervisorPath && input != boardVMClientRustCargoConfigPath && len(all) != 1 {
			t.Errorf("client-only input %s selected unrelated consumers: %v", input, all)
		}
		if input == boardVMTypeScriptInputSupervisorPath {
			wantAll := map[string]bool{
				"rust/board-vm-client": true, "rust/warrant-grammar": true,
				"rust/board-vm-bluetooth": true,
				"rust/vos-pool-any":       true, "rust/vos-pool-bitmap": true,
				"rust/vos-sched-any": true, "rust/vos-sched-fp-bitmap": true,
				"rust/vos-sched-rr": true, "python/warrant-oracle": true,
				"typescript/board-vm-client": true,
			}
			if !reflect.DeepEqual(all, wantAll) {
				t.Errorf("shared supervisor selected %v; want all direct consumers %v", all, wantAll)
			}
			wantRust := map[string]bool{
				"rust/board-vm-client": true, "rust/warrant-grammar": true,
				"rust/board-vm-bluetooth": true,
				"rust/vos-pool-any":       true, "rust/vos-pool-bitmap": true,
				"rust/vos-sched-any": true, "rust/vos-sched-fp-bitmap": true,
				"rust/vos-sched-rr": true,
			}
			if !reflect.DeepEqual(rust, wantRust) {
				t.Errorf("shared supervisor (rust) selected %v; want %v", rust, wantRust)
			}
		}
		if input == boardVMClientRustCargoConfigPath {
			for _, name := range []string{
				"rust/board-vm-client",
				"rust/board-vm-bluetooth",
				"rust/fixed-point",
				"rust/game-clock",
				"rust/ca-assurance-report",
				"rust/warrant-ir",
				"typescript/game-input-frame",
				"python/warrant-oracle",
			} {
				if !all[name] {
					t.Errorf("shared Rust Cargo config did not select %s: %v", name, all)
				}
			}
			if len(all) != 8 {
				t.Errorf("shared Rust Cargo config selected %d consumers, want eight: %v", len(all), all)
			}
		}
		if input == boardVMClientRustCargoConfigPath {
			wantRust := map[string]bool{
				"rust/board-vm-client":     true,
				"rust/board-vm-bluetooth":  true,
				"rust/fixed-point":         true,
				"rust/game-clock":          true,
				"rust/ca-assurance-report": true,
				"rust/warrant-ir":          true,
			}
			if err != nil || !reflect.DeepEqual(rust, wantRust) {
				t.Errorf("shared Rust Cargo config (rust) selected %v, err %v; want %v", rust, err, wantRust)
			}
		}
		typescript, err := repositoryInputConsumersForChange([]string{input}, packages, "typescript")
		if input != boardVMResponseExchangesPath && input != boardVMTypeScriptInputSupervisorPath && input != boardVMClientRustCargoConfigPath && (err != nil || len(typescript) != 0) {
			t.Errorf("client-only input %s (typescript) selected %v, err %v", input, typescript, err)
		}
		if input == boardVMClientRustCargoConfigPath && (err != nil || len(typescript) != 1 || !typescript["typescript/game-input-frame"]) {
			t.Errorf("shared Rust Cargo config (typescript) selected %v, err %v; want TypeScript game-input-frame", typescript, err)
		}
		python, err := repositoryInputConsumersForChange([]string{input}, packages, "python")
		if input == boardVMClientRustCargoConfigPath && (err != nil || !reflect.DeepEqual(python, map[string]bool{"python/warrant-oracle": true})) {
			t.Errorf("shared Rust Cargo config (python) selected %v, err %v; want only python/warrant-oracle", python, err)
		}
	}
	for _, lookalike := range []string{
		boardVMClientResetControlsPath + ".bak",
		boardVMClientResetControlsTestPath + "c",
		boardVMClientRustCargoConfigPath + ".bak",
		"code/scripts/sub/board_vm_client_reset_controls.py",
	} {
		if isBoardVMClientResetControlInput(lookalike) {
			t.Errorf("RESET control input predicate accepted lookalike %q", lookalike)
		}
		selected, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", lookalike, selected, err)
		}
	}
	if _, err := repositoryInputConsumersForChange([]string{boardVMClientResetControlsPath}, packages[1:], "all"); err == nil {
		t.Fatal("RESET control change without its Rust client consumer must fail closed")
	}
	if got := repositoryInputsForPackage("rust/board-vm-client"); !reflect.DeepEqual(got, wantInputs) {
		t.Fatalf("Rust Board VM client fallback hash inputs = %v; want %v", got, wantInputs)
	}
	exported := repositoryInputsByPackage()["rust/board-vm-client"]
	if exported == nil || !reflect.DeepEqual(exported.paths, wantInputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Rust Board VM client Kiln inputs = %#v; want five exact paths", exported)
	}

	root := t.TempDir()
	allHashInputs := append(append([]string(nil), wantInputs...), repositoryInputsForPackage("rust/board-vm-protocol")...)
	for _, input := range allHashInputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	clientRoot := filepath.Join(root, "code/packages/rust/board-vm-client")
	otherRoot := filepath.Join(root, "code/packages/rust/board-vm-protocol")
	for _, dir := range []string{clientRoot, otherRoot} {
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(dir, "marker"), []byte("source\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	client := discovery.Package{Name: "rust/board-vm-client", Language: "rust", Path: clientRoot}
	other := discovery.Package{Name: "rust/board-vm-protocol", Language: "rust", Path: otherRoot}
	for _, input := range wantInputs {
		clientBefore, err := hasher.HashPackageWithRepositoryInputs(client, root, wantInputs)
		if err != nil {
			t.Fatal(err)
		}
		otherBefore, err := hasher.HashPackageWithRepositoryInputs(other, root, repositoryInputsForPackage(other.Name))
		if err != nil {
			t.Fatal(err)
		}
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		clientAfter, err := hasher.HashPackageWithRepositoryInputs(client, root, wantInputs)
		if err != nil {
			t.Fatal(err)
		}
		otherAfter, err := hasher.HashPackageWithRepositoryInputs(other, root, repositoryInputsForPackage(other.Name))
		if err != nil {
			t.Fatal(err)
		}
		if clientBefore == clientAfter {
			t.Errorf("editing declared RESET input %s did not change the Rust client hash", input)
		}
		if otherBefore != otherAfter {
			t.Errorf("editing RESET client input %s changed the unrelated protocol package hash", input)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
}

func TestBoardVMTypeScriptInputControlChangesOnlyItsConsumerHash(t *testing.T) {
	root := t.TempDir()
	allInputs := append([]string(nil), repositoryInputsForPackage("typescript/board-vm-client")...)
	allInputs = append(allInputs, repositoryInputsForPackage("rust/board-vm-protocol")...)
	allInputs = append(allInputs, boardVMTypeScriptInputSupervisorPath)
	for _, input := range allInputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for _, consumer := range []struct {
		name, language, marker string
	}{
		{"typescript/board-vm-client", "typescript", "// package\n"},
		{"rust/board-vm-protocol", "rust", "// package\n"},
		{"rust/warrant-grammar", "rust", "// package\n"},
	} {
		packageRoot := filepath.Join(root, filepath.FromSlash("code/packages/"+consumer.name))
		if err := os.MkdirAll(packageRoot, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(packageRoot, "marker"), []byte(consumer.marker), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	typescriptPkg := discovery.Package{
		Name: "typescript/board-vm-client", Language: "typescript",
		Path: filepath.Join(root, filepath.FromSlash("code/packages/typescript/board-vm-client")),
	}
	rustPkg := discovery.Package{
		Name: "rust/board-vm-protocol", Language: "rust",
		Path: filepath.Join(root, filepath.FromSlash("code/packages/rust/board-vm-protocol")),
	}
	warrantPkg := discovery.Package{
		Name: "rust/warrant-grammar", Language: "rust",
		Path: filepath.Join(root, filepath.FromSlash("code/packages/rust/warrant-grammar")),
	}
	inputs := repositoryInputsForPackage("typescript/board-vm-client")
	beforeTS, err := hasher.HashPackageWithRepositoryInputs(typescriptPkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	rustInputs := repositoryInputsForPackage("rust/board-vm-protocol")
	beforeRust, err := hasher.HashPackageWithRepositoryInputs(rustPkg, root, rustInputs)
	if err != nil {
		t.Fatal(err)
	}
	warrantInputs := []string{boardVMTypeScriptInputSupervisorPath}
	beforeWarrant, err := hasher.HashPackageWithRepositoryInputs(warrantPkg, root, warrantInputs)
	if err != nil {
		t.Fatal(err)
	}
	controlPath := filepath.Join(root, filepath.FromSlash(boardVMTypeScriptInputControlsPath))
	if err := os.WriteFile(controlPath, []byte("changed\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterTS, err := hasher.HashPackageWithRepositoryInputs(typescriptPkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	afterRust, err := hasher.HashPackageWithRepositoryInputs(rustPkg, root, rustInputs)
	if err != nil {
		t.Fatal(err)
	}
	afterWarrant, err := hasher.HashPackageWithRepositoryInputs(warrantPkg, root, warrantInputs)
	if err != nil {
		t.Fatal(err)
	}
	if beforeTS == afterTS {
		t.Fatal("editing the TypeScript input-control helper did not change its package hash")
	}
	if beforeRust != afterRust {
		t.Fatal("editing the TypeScript-only input-control helper changed the Rust package hash")
	}
	if beforeWarrant != afterWarrant {
		t.Fatal("editing the unrelated TypeScript helper changed the Warrant package hash")
	}
	if err := os.WriteFile(controlPath, []byte("initial\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	supervisorPath := filepath.Join(root, filepath.FromSlash(boardVMTypeScriptInputSupervisorPath))
	if err := os.WriteFile(supervisorPath, []byte("changed supervisor\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterTS, err = hasher.HashPackageWithRepositoryInputs(typescriptPkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	afterRust, err = hasher.HashPackageWithRepositoryInputs(rustPkg, root, rustInputs)
	if err != nil {
		t.Fatal(err)
	}
	afterWarrant, err = hasher.HashPackageWithRepositoryInputs(warrantPkg, root, warrantInputs)
	if err != nil {
		t.Fatal(err)
	}
	if beforeTS == afterTS || beforeWarrant == afterWarrant {
		t.Fatal("editing the shared process-tree supervisor did not change both intended package hashes")
	}
	if beforeRust != afterRust {
		t.Fatal("editing the process-tree supervisor changed the Rust protocol package hash")
	}
	baseConfigPath := filepath.Join(root, filepath.FromSlash(boardVMTypeScriptBaseConfigPath))
	beforeBaseConfigTS, err := hasher.HashPackageWithRepositoryInputs(typescriptPkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(baseConfigPath, []byte("changed TypeScript base config\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterBaseConfigTS, err := hasher.HashPackageWithRepositoryInputs(typescriptPkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if beforeBaseConfigTS == afterBaseConfigTS {
		t.Fatal("editing the shared TypeScript base config did not change the Board VM client package hash")
	}
}

func TestBoardVMProtocolCorpusInputsChangeBothConsumerHashes(t *testing.T) {
	root := t.TempDir()
	inputs := repositoryInputsForPackage("rust/board-vm-protocol")
	for _, input := range inputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for _, consumer := range []struct {
		name, language, marker string
	}{
		{"rust/board-vm-protocol", "rust", "// package\n"},
		{"typescript/board-vm-client", "typescript", "// package\n"},
	} {
		packageRoot := filepath.Join(root, filepath.FromSlash("code/packages/"+consumer.name))
		if err := os.MkdirAll(packageRoot, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(packageRoot, "marker"), []byte(consumer.marker), 0o644); err != nil {
			t.Fatal(err)
		}
		pkg := discovery.Package{Name: consumer.name, Language: consumer.language, Path: packageRoot}
		for _, input := range inputs {
			before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
			if err != nil {
				t.Fatal(err)
			}
			path := filepath.Join(root, filepath.FromSlash(input))
			if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
				t.Fatal(err)
			}
			after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
			if err != nil {
				t.Fatal(err)
			}
			if before == after {
				t.Errorf("editing declared source input %s did not change the %s package hash", input, consumer.name)
			}
			if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
				t.Fatal(err)
			}
		}
	}
}

func TestBoardVMResponseExchangeFixtureChangesBothClientHashesOnly(t *testing.T) {
	root := t.TempDir()
	inputs := append([]string(nil), repositoryInputsForPackage("rust/board-vm-client")...)
	inputs = append(inputs, repositoryInputsForPackage("typescript/board-vm-client")...)
	inputs = append(inputs, repositoryInputsForPackage("rust/board-vm-protocol")...)
	for _, input := range repositoryInputsForPackage("java/board-vm-protocol") {
		if input == boardVMProtocolVectorsPath || input == boardVMProtocolReferencePath {
			continue // Shared with Rust/TypeScript fixture setup above.
		}
		inputs = append(inputs, input)
	}
	for _, input := range inputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	consumers := []struct {
		name, language string
	}{
		{"rust/board-vm-client", "rust"},
		{"typescript/board-vm-client", "typescript"},
		{"rust/board-vm-protocol", "rust"},
		{"java/board-vm-protocol", "java"},
	}
	packages := make([]discovery.Package, 0, len(consumers))
	for _, consumer := range consumers {
		packageRoot := filepath.Join(root, filepath.FromSlash("code/packages/"+consumer.name))
		if err := os.MkdirAll(packageRoot, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(packageRoot, "marker"), []byte("// package\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		packages = append(packages, discovery.Package{Name: consumer.name, Language: consumer.language, Path: packageRoot})
	}
	before := make(map[string]string, len(packages))
	for _, pkg := range packages {
		hash, err := hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(pkg.Name))
		if err != nil {
			t.Fatal(err)
		}
		before[pkg.Name] = hash
	}
	fixture := filepath.Join(root, filepath.FromSlash(boardVMResponseExchangesPath))
	if err := os.WriteFile(fixture, []byte("changed response exchange row\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, pkg := range packages {
		after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(pkg.Name))
		if err != nil {
			t.Fatal(err)
		}
		if pkg.Name == "rust/board-vm-client" || pkg.Name == "typescript/board-vm-client" {
			if before[pkg.Name] == after {
				t.Errorf("editing %s did not change %s package hash", boardVMResponseExchangesPath, pkg.Name)
			}
		} else if before[pkg.Name] != after {
			t.Errorf("editing %s unexpectedly changed nonconsumer %s package hash", boardVMResponseExchangesPath, pkg.Name)
		}
	}
}

func TestBoardVMJavaAndResetRepositoryInputRoutesCoexist(t *testing.T) {
	packages := []discovery.Package{
		{Name: "java/board-vm-protocol", Language: "java"},
		{Name: "rust/board-vm-client", Language: "rust"},
		{Name: "rust/board-vm-bluetooth", Language: "rust"},
		{Name: "rust/fixed-point", Language: "rust"},
		{Name: "rust/game-clock", Language: "rust"},
		{Name: "rust/ca-assurance-report", Language: "rust"},
		{Name: "rust/warrant-ir", Language: "rust"},
		{Name: "python/warrant-oracle", Language: "python"},
		{Name: "typescript/game-input-frame", Language: "typescript"},
	}
	changed := []string{javaBoardVMProtocolInputPaths[0], boardVMClientRustCargoConfigPath}
	wantByLanguage := map[string]map[string]bool{
		"all": {
			"java/board-vm-protocol":      true,
			"rust/board-vm-client":        true,
			"rust/board-vm-bluetooth":     true,
			"rust/fixed-point":            true,
			"rust/game-clock":             true,
			"rust/ca-assurance-report":    true,
			"rust/warrant-ir":             true,
			"python/warrant-oracle":       true,
			"typescript/game-input-frame": true,
		},
		"java": {"java/board-vm-protocol": true},
		"rust": {
			"rust/board-vm-client":     true,
			"rust/board-vm-bluetooth":  true,
			"rust/fixed-point":         true,
			"rust/game-clock":          true,
			"rust/ca-assurance-report": true,
			"rust/warrant-ir":          true,
		},
		"python":     {"python/warrant-oracle": true},
		"typescript": {"typescript/game-input-frame": true},
		"go":         {},
	}
	for language, want := range wantByLanguage {
		got, err := repositoryInputConsumersForChange(changed, packages, language)
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("Java+RESET changes (%s) selected %v, err %v; want %v", language, got, err, want)
		}
	}
	if got, want := repositoryInputsForPackage("java/board-vm-protocol"), javaBoardVMProtocolInputPaths; !reflect.DeepEqual(got, want) {
		t.Errorf("Java package inputs = %v; want %v", got, want)
	}
	if got, want := repositoryInputsForPackage("python/warrant-oracle"), []string{warrantOracleCargoConfig}; !reflect.DeepEqual(got, want) {
		t.Errorf("Warrant oracle fallback inputs = %v; want %v", got, want)
	}
}
