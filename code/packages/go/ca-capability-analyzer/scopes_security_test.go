package main

import (
	"bytes"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
	"time"
)

type fakeFileInfo struct {
	name  string
	mode  os.FileMode
	attrs uint32
}

func (f fakeFileInfo) Name() string       { return f.name }
func (f fakeFileInfo) Size() int64        { return 0 }
func (f fakeFileInfo) Mode() os.FileMode  { return f.mode }
func (f fakeFileInfo) ModTime() time.Time { return time.Time{} }
func (f fakeFileInfo) IsDir() bool        { return f.mode.IsDir() }
func (f fakeFileInfo) Sys() any           { return &struct{ FileAttributes uint32 }{FileAttributes: f.attrs} }

func TestWindowsReparsePointMetadataIsFailClosedAndPortable(t *testing.T) {
	if hasWindowsReparsePoint(nil) {
		t.Fatal("nil metadata cannot prove a reparse point")
	}
	if hasWindowsReparsePoint(fakeFileInfo{name: "plain"}) {
		t.Fatal("ordinary file metadata was treated as a reparse point")
	}
	if !hasWindowsReparsePoint(fakeFileInfo{name: "junction", attrs: 0x400}) {
		t.Fatal("Windows reparse-point attribute was not recognized")
	}
	if hasWindowsReparsePoint(fakeFileInfo{name: "other-attribute", attrs: 0x20}) {
		t.Fatal("unrelated Windows file attribute was treated as a reparse point")
	}
}

func TestScopeManifestMatchesExactSchemaKeysEnumsAndScalarLengths(t *testing.T) {
	valid := `{"version":1,"package":"go/strict-fixture","capabilities":[],"justification":"A long enough justification."}`
	invalid := []struct {
		name string
		json string
	}{
		{"case-folded root property", `{"Version":1,"package":"go/strict-fixture","capabilities":[],"justification":"A long enough justification."}`},
		{"case-folded nested property", `{"version":1,"package":"go/strict-fixture","capabilities":[{"Category":"fs","action":"read","target":"x","justification":"A long enough reason."}],"justification":"A long enough justification."}`},
		{"unknown root property", `{"version":1,"package":"go/strict-fixture","capabilities":[],"justification":"A long enough justification.","extra":true}`},
		{"null schema", `{"$schema":null,"version":1,"package":"go/strict-fixture","capabilities":[],"justification":"A long enough justification."}`},
		{"short unicode justification", `{"version":1,"package":"go/strict-fixture","capabilities":[],"justification":"ééééééééé"}`},
		{"empty target", `{"version":1,"package":"go/strict-fixture","capabilities":[{"category":"fs","action":"read","target":"","justification":"A long enough reason."}],"justification":"A long enough justification."}`},
		{"case-folded exception language", `{"version":1,"package":"go/strict-fixture","capabilities":[],"justification":"A long enough justification.","banned_construct_exceptions":[{"construct":"plugin.Open","language":"GO","justification":"A long enough reason."}]}`},
	}
	for _, test := range invalid {
		t.Run(test.name, func(t *testing.T) {
			root := physicalTestDir(t)
			writeFixture(t, root, "required_capabilities.json", test.json)
			if _, err := loadStrictScopeManifest(root, "required_capabilities.json", "go/strict-fixture", false); err == nil {
				t.Fatal("schema-invalid manifest was accepted")
			}
		})
	}
	root := physicalTestDir(t)
	writeFixture(t, root, "required_capabilities.json", valid)
	if _, err := loadStrictScopeManifest(root, "required_capabilities.json", "go/strict-fixture", false); err != nil {
		t.Fatalf("valid schema manifest refused: %v", err)
	}
}

func TestScopeManifestRejectsInvalidUTF8BeforeJSONDecoding(t *testing.T) {
	root := physicalTestDir(t)
	data := append([]byte(`{"version":1,"package":"go/utf8-fixture","capabilities":[],"justification":"A long enough justification`), 0xff)
	data = append(data, []byte(`"}`)...)
	if err := os.WriteFile(filepath.Join(root, "required_capabilities.json"), data, 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := loadStrictScopeManifest(root, "required_capabilities.json", "go/utf8-fixture", false); err == nil || !strings.Contains(err.Error(), "UTF-8") {
		t.Fatalf("invalid UTF-8 manifest was accepted or misreported: %v", err)
	}
}

func TestStableRegularFileRejectsMissingDirectoryAndOversizeInputs(t *testing.T) {
	root := physicalTestDir(t)
	regular := filepath.Join(root, "input")
	if err := os.WriteFile(regular, []byte("bounded"), 0o600); err != nil {
		t.Fatal(err)
	}
	if got, err := readStableRegularFile(regular, 16); err != nil || string(got) != "bounded" {
		t.Fatalf("regular bounded input = %q, %v", got, err)
	}
	if _, err := readStableRegularFile(regular, 3); err == nil {
		t.Fatal("oversize regular input was accepted")
	}
	if _, err := readStableRegularFile(root, 16); err == nil {
		t.Fatal("directory input was accepted as a regular file")
	}
	if _, err := readStableRegularFile(filepath.Join(root, "missing"), 16); err == nil {
		t.Fatal("missing input was accepted")
	}
}

func TestSafeBundlePathRejectsTraversalAndLinkParents(t *testing.T) {
	root := physicalTestDir(t)
	if err := os.Mkdir(filepath.Join(root, "pkg"), 0o700); err != nil {
		t.Fatal(err)
	}
	got, err := safeBundlePath(root, "pkg/compile.a")
	if err != nil || got != filepath.Join(root, "pkg", "compile.a") {
		t.Fatalf("canonical archive path = %q, %v", got, err)
	}
	for _, bad := range []string{"../outside", "pkg/../outside", "pkg\\compile.a", "pkg//compile.a", "."} {
		if _, err := safeBundlePath(root, bad); err == nil {
			t.Errorf("unsafe archive path %q was accepted", bad)
		}
	}
	link := filepath.Join(root, "linked")
	if err := os.Symlink(filepath.Join(root, "pkg"), link); err != nil {
		t.Skipf("directory symlinks unavailable: %v", err)
	}
	if _, err := safeBundlePath(root, "linked/compile.a"); err == nil {
		t.Fatal("archive path through a symlink parent was accepted")
	}
}

func TestPackageIdentityRequiresCanonicalModuleAndSingleGoVersion(t *testing.T) {
	root := physicalTestDir(t)
	valid := "module example.com/code/packages/go/identity-fixture\n\ngo 1.23\n"
	if err := os.WriteFile(filepath.Join(root, "go.mod"), []byte(valid), 0o600); err != nil {
		t.Fatal(err)
	}
	identity, module, err := packageIdentity(root)
	if err != nil || identity != "go/identity-fixture" || module != "example.com/code/packages/go/identity-fixture" {
		t.Fatalf("valid module identity = %q %q %v", identity, module, err)
	}
	for _, invalid := range []string{
		"go 1.23\n",
		"module example.com/code/packages/go/a\nmodule example.com/code/packages/go/b\ngo 1.23\n",
		"module example.com/code/packages/go/identity-fixture extra\ngo 1.23\n",
		"module \"example.com/code/packages/go/identity-fixture\ngo 1.23\n",
		"\"module\" example.com/code/packages/go/identity-fixture\ngo 1.23\n",
		"module `example.com/code/packages/go/identity-fixture`\ngo 1.23\n",
		"module\u00a0example.com/code/packages/go/identity-fixture\ngo 1.23\n",
		"module example.com/code/packages/go/identity-fixture\nmodule malformed extra\ngo 1.23\n",
		"require (\nmodule example.com/code/packages/go/identity-fixture\n)\ngo 1.23\n",
		"module example.com/foreign/package\ngo 1.23\n",
		"module example.com/code/packages/package\ngo 1.23\n",
		"module example.com/code/packages/go/package\ngo 1.23\ngo 1.24\n",
		"module example.com/code/packages/go/identity-fixture\ngo 1.23 extra\n",
		"module example.com/code/packages/go/identity-fixture\ngo 1.026\n",
		"module example.com/code/packages/go/identity-fixture\ngo 1.26.00\n",
		"module example.com/code/packages/go/identity-fixture\ngo \"1.26\"\n",
		"module example.com/code/packages/go/identity-fixture\ngo 2.0\n",
		"module example.com/code/packages/go/identity-fixture\ngo 1.27\n",
		"module example.com/code/packages/go/package\n",
	} {
		if err := os.WriteFile(filepath.Join(root, "go.mod"), []byte(invalid), 0o600); err != nil {
			t.Fatal(err)
		}
		if _, _, err := packageIdentity(root); err == nil {
			t.Errorf("invalid module identity/version was accepted: %q", invalid)
		}
	}
	valid = "module example.com/code/packages/go/identity-fixture// accepted inline comment\ngo 1.23 // accepted inline comment\n"
	if err := os.WriteFile(filepath.Join(root, "go.mod"), []byte(valid), 0o600); err != nil {
		t.Fatal(err)
	}
	if identity, module, err := packageIdentity(root); err != nil || identity != "go/identity-fixture" || module != "example.com/code/packages/go/identity-fixture" {
		t.Fatalf("valid commented module identity = %q %q %v", identity, module, err)
	}
	valid = "module example.com/code/packages/go/identity-fixture\ngo 1.26rc1\n"
	if err := os.WriteFile(filepath.Join(root, "go.mod"), []byte(valid), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := goVersionFromModule(filepath.Join(root, "go.mod")); err != nil {
		t.Fatalf("valid Go release candidate directive rejected: %v", err)
	}
}

func TestMalformedBuildConstraintFailsOnlyItsOwningScope(t *testing.T) {
	root := physicalTestDir(t)
	writeFixture(t, root, "go.mod", "module example.com/code/packages/go/build-constraint-fixture\n\ngo 1.23\n")
	writeFixture(t, root, "client.go", "package fixture\nconst value = 1\n")
	writeFixture(t, root, "client_test.go", "//go:build (\n\npackage fixture\n")
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/build-constraint-fixture","capabilities":[],"justification":"The production package is pure computation."}`)
	result, err := AnalyzeScopes(root)
	if err != nil {
		t.Fatal(err)
	}
	if !result.Production.Passed() || result.Tests.Passed() || len(result.Tests.ParseErrors) != 1 {
		t.Fatalf("malformed test build constraint must fail closed in the test scope: production=%+v tests=%+v", result.Production, result.Tests)
	}
}

func TestMismatchedTestPackageNamesFailWithoutNetworkImports(t *testing.T) {
	for _, packageName := range []string{"stranger", "stranger_test"} {
		t.Run(packageName, func(t *testing.T) {
			root := physicalTestDir(t)
			writeFixture(t, root, "go.mod", "module example.com/code/packages/go/package-name-fixture\n\ngo 1.23\n")
			writeFixture(t, root, "client.go", "package fixture\nconst value = 1\n")
			writeFixture(t, root, "client_test.go", "package "+packageName+"\nconst testValue = 2\n")
			writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/package-name-fixture","capabilities":[],"justification":"The production package is pure computation."}`)
			result, err := AnalyzeScopes(root)
			if err != nil {
				t.Fatal(err)
			}
			if !result.Production.Passed() || result.Tests.Passed() || !containsSubstring(result.Tests.ParseErrors, "test package name") {
				t.Fatalf("foreign test package %q must fail in the tests scope even without net imports: production=%+v tests=%+v", packageName, result.Production, result.Tests)
			}
		})
	}
}

func TestTargetSelfImportRequiresConventionalExternalTestsEvenWithoutNet(t *testing.T) {
	module := "example.com/code/packages/go/self-import-fixture"
	for _, test := range []struct {
		name, file, source string
		wantError          bool
	}{
		{"production", "client.go", "package fixture\nimport _ \"" + module + "\"\n", true},
		{"internal test", "client_test.go", "package fixture\nimport _ \"" + module + "\"\n", true},
		{"external test", "external_test.go", "package fixture_test\nimport fixture \"" + module + "\"\nvar _ = fixture.Value\n", false},
	} {
		t.Run(test.name, func(t *testing.T) {
			root := physicalTestDir(t)
			writeFixture(t, root, "go.mod", "module "+module+"\n\ngo 1.23\n")
			writeFixture(t, root, "client.go", "package fixture\nconst Value = 1\n")
			writeFixture(t, root, test.file, test.source)
			writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/self-import-fixture","capabilities":[],"justification":"The production package is pure."}`)
			result, err := AnalyzeScopes(root)
			if err != nil {
				t.Fatal(err)
			}
			gotError := containsSubstring(result.Production.ParseErrors, "self-import") || containsSubstring(result.Tests.ParseErrors, "self-import")
			if gotError != test.wantError {
				t.Fatalf("self-import error = %v, want %v: production=%+v tests=%+v", gotError, test.wantError, result.Production, result.Tests)
			}
		})
	}
}

func TestAmbientBuildContextConflictFailsInFreshCLIProcess(t *testing.T) {
	if os.Getenv("BVM_AMBIENT_CONTEXT_CHILD") == "1" {
		root := physicalTestDir(t)
		writeFixture(t, root, "go.mod", "module example.com/code/packages/go/ambient-context\n\ngo 1.23\n")
		writeFixture(t, root, "client.go", "package fixture\nconst value = 1\n")
		writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/ambient-context","capabilities":[],"justification":"This package is pure computation."}`)
		var stdout, stderr bytes.Buffer
		code := runWithTypeExports(root, "", false, &stdout, &stderr)
		if os.Getenv("BVM_EXPECT_AMBIENT_SUCCESS") == "1" {
			if code != 0 {
				t.Fatalf("CLI rejected actual host build context: code=%d stdout=%q stderr=%q", code, stdout.String(), stderr.String())
			}
		} else if code == 0 || !strings.Contains(stderr.String(), "ambient") {
			t.Fatalf("CLI did not fail closed under conflicting process build context: code=%d stdout=%q stderr=%q", code, stdout.String(), stderr.String())
		}
		return
	}
	differentGOOS := "windows"
	if runtime.GOOS == "windows" {
		differentGOOS = "linux"
	}
	differentGOARCH := "386"
	if runtime.GOARCH == "386" {
		differentGOARCH = "amd64"
	}
	overrides := []string{"GOOS=" + differentGOOS, "GOARCH=" + differentGOARCH, "GOEXPERIMENT=none"}
	if selector, ok := conflictingArchitectureSelector(); ok {
		overrides = append(overrides, selector)
	}
	for _, override := range overrides {
		t.Run(override, func(t *testing.T) {
			cmd := exec.Command(os.Args[0], "-test.run=^TestAmbientBuildContextConflictFailsInFreshCLIProcess$")
			cmd.Env = append(filteredTestEnvironment(os.Environ()), "BVM_AMBIENT_CONTEXT_CHILD=1", override)
			output, err := cmd.CombinedOutput()
			if err != nil {
				t.Fatalf("fresh analyzer process failed unexpectedly for %s: %v\n%s", override, err, output)
			}
		})
	}
	t.Run("actual-host-context", func(t *testing.T) {
		cmd := exec.Command(os.Args[0], "-test.run=^TestAmbientBuildContextConflictFailsInFreshCLIProcess$")
		cmd.Env = append(filteredTestEnvironment(os.Environ()), "BVM_AMBIENT_CONTEXT_CHILD=1", "BVM_EXPECT_AMBIENT_SUCCESS=1", "GOOS="+runtime.GOOS, "GOARCH="+runtime.GOARCH)
		output, err := cmd.CombinedOutput()
		if err != nil {
			t.Fatalf("fresh analyzer process rejected host context: %v\n%s", err, output)
		}
	})
}

func filteredTestEnvironment(environment []string) []string {
	blocked := map[string]bool{"GOOS": true, "GOARCH": true, "GOAMD64": true, "GOARM64": true, "GOARM": true, "GO386": true, "GOMIPS": true, "GOMIPS64": true, "GOEXPERIMENT": true, "BVM_AMBIENT_CONTEXT_CHILD": true, "BVM_EXPECT_AMBIENT_SUCCESS": true}
	result := make([]string, 0, len(environment))
	for _, entry := range environment {
		key, _, _ := strings.Cut(entry, "=")
		if !blocked[key] {
			result = append(result, entry)
		}
	}
	return result
}

func TestProductionSourceFilesMustUseOnePackageName(t *testing.T) {
	root := physicalTestDir(t)
	writeFixture(t, root, "go.mod", "module example.com/code/packages/go/production-package-fixture\n\ngo 1.23\n")
	writeFixture(t, root, "client.go", "package fixture\nconst value = 1\n")
	writeFixture(t, root, "other.go", "package other\nconst otherValue = 2\n")
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/production-package-fixture","capabilities":[],"justification":"The production package is pure computation."}`)
	result, err := AnalyzeScopes(root)
	if err != nil {
		t.Fatal(err)
	}
	if result.Production.Passed() || !containsSubstring(result.Production.ParseErrors, "differs from production package") {
		t.Fatalf("mixed production package names must fail closed: %+v", result.Production)
	}
}

func TestTestsWithoutProductionSourceFailClosed(t *testing.T) {
	root := physicalTestDir(t)
	writeFixture(t, root, "go.mod", "module example.com/code/packages/go/test-only-fixture\n\ngo 1.23\n")
	writeFixture(t, root, "only_test.go", "package fixture\nconst testValue = 2\n")
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/test-only-fixture","capabilities":[],"justification":"No production package source exists."}`)
	result, err := AnalyzeScopes(root)
	if err != nil {
		t.Fatal(err)
	}
	if result.Tests.Passed() || !containsSubstring(result.Tests.ParseErrors, "without production Go source") {
		t.Fatalf("tests without a production package must fail closed: %+v", result.Tests)
	}
}

func TestSourceDirectoryInventoryLimitIsEnforcedBeforeWalking(t *testing.T) {
	root := physicalTestDir(t)
	writeFixture(t, root, "go.mod", "module example.com/code/packages/go/directory-limit-fixture\n\ngo 1.23\n")
	for i := 0; i < maxSourceDirectoryEntries; i++ {
		path := filepath.Join(root, fmt.Sprintf("entry-%05d", i))
		if err := os.Mkdir(path, 0o700); err != nil {
			t.Fatal(err)
		}
	}
	if _, err := AnalyzeScopes(root); err == nil || !containsSubstring([]string{err.Error()}, "directory exceeds source inventory limit") {
		t.Fatalf("oversized package directory was not rejected: %v", err)
	}
}

func TestSourceAdmissionRejectsLinksAndOversizeFiles(t *testing.T) {
	root := physicalTestDir(t)
	writeFixture(t, root, "go.mod", "module example.com/code/packages/go/source-admission-fixture\n\ngo 1.23\n")
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/source-admission-fixture","capabilities":[],"justification":"The package is pure computation."}`)
	writeFixture(t, root, "target.go", "package fixture\nconst value = 1\n")
	oversize := filepath.Join(root, "oversize.go")
	file, err := os.Create(oversize)
	if err != nil {
		t.Fatal(err)
	}
	if err := file.Truncate(maxTypeExportFileBytes + 1); err != nil {
		_ = file.Close()
		t.Fatal(err)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
	result, err := AnalyzeScopes(root)
	if err != nil {
		t.Fatal(err)
	}
	if result.Production.Passed() || !containsSubstring(result.Production.ParseErrors, "oversize.go: source exceeds byte limit") {
		t.Fatalf("oversize source must fail closed before parsing: %+v", result.Production)
	}
	if err := os.Remove(oversize); err != nil {
		t.Fatal(err)
	}
	linked := filepath.Join(root, "linked.go")
	if err := os.Symlink(filepath.Join(root, "target.go"), linked); err != nil {
		t.Skipf("file symlinks unavailable: %v", err)
	}
	result, err = AnalyzeScopes(root)
	if err != nil {
		t.Fatal(err)
	}
	if result.Production.Passed() || !containsSubstring(result.Production.ParseErrors, "linked.go: source is not a regular file") {
		t.Fatalf("source symlink must fail closed: %+v", result.Production)
	}
	if err := os.Remove(linked); err != nil {
		t.Fatal(err)
	}
}
