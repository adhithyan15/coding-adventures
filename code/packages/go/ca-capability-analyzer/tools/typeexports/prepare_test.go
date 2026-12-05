package typeexports

import (
	"bytes"
	"encoding/json"
	"fmt"
	"go/build"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
)

func TestPrepareWritesFreshClosedBundle(t *testing.T) {
	root := physicalTestDir(t)
	writePrepareFixture(t, root, "go.mod", "module example.com/code/packages/go/empty-fixture\n\ngo 1.23\n")
	writePrepareFixture(t, root, "plain.go", "package fixture\nconst Value = 1\n")
	parent := privateTestDir(t)
	goenv := filepath.Join(physicalTestDir(t), "ambient-go.env")
	writePrepareFixture(t, filepath.Dir(goenv), filepath.Base(goenv), "GOOS=windows\nGOARCH=386\nGOFLAGS=-tags=ambient\n")
	t.Setenv("GOENV", goenv)
	t.Setenv("GOFLAGS", "-tags=ambient")
	output := filepath.Join(parent, "exports")
	if err := Prepare(root, output, pinnedGo(), nil); err != nil {
		t.Fatalf("prepare empty closure: %v", err)
	}
	manifestBytes, err := os.ReadFile(filepath.Join(output, "manifest.json"))
	if err != nil {
		t.Fatal(err)
	}
	var manifest bundleManifest
	if err := json.Unmarshal(manifestBytes, &manifest); err != nil {
		t.Fatal(err)
	}
	if manifest.SelfImport != manifest.Module || manifest.Package != "go/empty-fixture" || len(manifest.DirectRoots) != 0 || len(manifest.ImportClosure) != 0 || manifest.DirectRoots == nil || manifest.ImportClosure == nil {
		t.Fatalf("unexpected empty-closure manifest: %+v", manifest)
	}
	if manifest.Context.GOOS != runtime.GOOS || manifest.Context.GOARCH != runtime.GOARCH || manifest.Context.GoEnv != "off" || manifest.Context.GoFlags != "" || manifest.Context.CGOEnabled {
		t.Fatalf("ambient Go configuration leaked into bundle: %+v", manifest.Context)
	}
	if err := Prepare(root, output, pinnedGo(), nil); err == nil || !strings.Contains(err.Error(), "already exists") {
		t.Fatalf("preexisting bundle output was accepted: %v", err)
	}
}

func TestPrepareExportsTransitiveStandardLibraryClosure(t *testing.T) {
	root := physicalTestDir(t)
	writePrepareFixture(t, root, "go.mod", "module example.com/code/packages/go/net-fixture\n\ngo 1.23\n")
	writePrepareFixture(t, root, "client.go", "package fixture\nimport \"net\"\nvar _ net.Conn\n")
	output := filepath.Join(privateTestDir(t), "exports")
	if err := Prepare(root, output, pinnedGo(), nil); err != nil {
		t.Fatalf("prepare standard net closure: %v", err)
	}
	data, err := os.ReadFile(filepath.Join(output, "manifest.json"))
	if err != nil {
		t.Fatal(err)
	}
	var manifest bundleManifest
	if err := json.Unmarshal(data, &manifest); err != nil {
		t.Fatal(err)
	}
	if len(manifest.DirectRoots) != 1 || manifest.DirectRoots[0] != "net" || len(manifest.ImportClosure) < 10 || len(manifest.Archives) < 10 {
		t.Fatalf("expected the complete standard-library net closure, got roots=%v closure=%d archives=%d", manifest.DirectRoots, len(manifest.ImportClosure), len(manifest.Archives))
	}
	for _, path := range manifest.ImportClosure {
		if path != "unsafe" && !fileExists(filepath.Join(output, filepath.FromSlash(manifestArchivePath(manifest, path)))) {
			t.Fatalf("archive missing for closure import %q", path)
		}
	}
}

func TestPrepareRejectsNonstandardImportsAndInvalidContexts(t *testing.T) {
	root := physicalTestDir(t)
	writePrepareFixture(t, root, "go.mod", "module example.com/code/packages/go/foreign-fixture\n\ngo 1.23\n")
	writePrepareFixture(t, root, "client.go", "package fixture\nimport _ \"example.com/foreign/pkg\"\n")
	if err := Prepare(root, filepath.Join(privateTestDir(t), "exports"), pinnedGo(), nil); err == nil || !strings.Contains(err.Error(), "non-standard or noncanonical") {
		t.Fatalf("nonstandard target import accepted: %v", err)
	}
	if err := Prepare(root, filepath.Join(privateTestDir(t), "exports"), "relative/go", nil); err == nil || !strings.Contains(err.Error(), "absolute") {
		t.Fatalf("relative toolchain path accepted: %v", err)
	}
	if _, err := canonicalBuildTags([]string{"", "tag"}); err == nil {
		t.Fatal("empty build tag accepted")
	}
}

func TestStandardRootAdmissionRejectsArgumentShapedAndNonstandardPaths(t *testing.T) {
	allowed := map[string]bool{"net": true, "net/http": true, "unsafe": true}
	for _, root := range []string{"--help", "./local", "example.com/x", "net/...", "net\\http", "net//http"} {
		if err := validateStandardRoots([]string{root}, allowed); err == nil {
			t.Fatalf("untrusted root %q passed standard-library admission", root)
		}
	}
	if err := validateStandardRoots([]string{"net", "net/http", "unsafe"}, allowed); err != nil {
		t.Fatalf("canonical allowlisted roots refused: %v", err)
	}
	tooMany := make([]string, maxDirectImportRoots+1)
	if err := validateStandardRoots(tooMany, allowed); err == nil || !strings.Contains(err.Error(), "too many") {
		t.Fatalf("oversized import root count was accepted: %v", err)
	}
	roots := make([]string, 2049)
	largeAllowed := make(map[string]bool, len(roots))
	for i := range roots {
		roots[i] = strings.Repeat("a", 500) + fmt.Sprintf("%012d", i)
		largeAllowed[roots[i]] = true
	}
	if err := validateStandardRoots(roots, largeAllowed); err == nil || !strings.Contains(err.Error(), "byte limit") {
		t.Fatalf("oversized import root byte total was accepted: %v", err)
	}
}

func TestScanPackageSelfImportRequiresConventionalExternalTest(t *testing.T) {
	root := physicalTestDir(t)
	writePrepareFixture(t, root, "go.mod", "module example.com/code/packages/go/self-fixture\n\ngo 1.23\n")
	writePrepareFixture(t, root, "client.go", "package fixture\nconst Value = 1\n")
	writePrepareFixture(t, root, "client_test.go", "package fixture\nimport _ \"example.com/code/packages/go/self-fixture\"\n")
	if _, err := scanPackage(root, nil, runtime.GOOS, runtime.GOARCH); err == nil || !strings.Contains(err.Error(), "only permitted in a conventional external test") {
		t.Fatalf("internal test self-import should be refused, got %v", err)
	}
}

func TestScanPackageSelectsOnlyActiveStandardImports(t *testing.T) {
	root := physicalTestDir(t)
	module := "example.com/code/packages/go/scan-fixture"
	writePrepareFixture(t, root, "go.mod", "module "+module+"\n\ngo 1.23\n")
	writePrepareFixture(t, root, "client.go", "package fixture\nimport \"net\"\nvar _ net.Conn\n")
	writePrepareFixture(t, root, "external_test.go", "package fixture_test\nimport fixture \""+module+"\"\nvar _ = fixture.Value\n")
	writePrepareFixture(t, root, "tagged.go", "//go:build analysisfixture\n\npackage fixture\nimport \"fmt\"\nvar _ = fmt.Sprint\n")
	withoutTag, err := scanPackage(root, nil, runtime.GOOS, runtime.GOARCH)
	if err != nil {
		t.Fatal(err)
	}
	if len(withoutTag.roots) != 1 || withoutTag.roots[0] != "net" {
		t.Fatalf("exact self import or inactive tagged import entered the standard roots: %+v", withoutTag.roots)
	}
	withTag, err := scanPackage(root, []string{"analysisfixture"}, runtime.GOOS, runtime.GOARCH)
	if err != nil {
		t.Fatal(err)
	}
	if len(withTag.roots) != 2 || withTag.roots[0] != "fmt" || withTag.roots[1] != "net" {
		t.Fatalf("active tagged standard import missing from roots: %+v", withTag.roots)
	}
	if _, err := scanPackage(root, []string{"analysisfixture", "analysisfixture"}, runtime.GOOS, runtime.GOARCH); err == nil {
		t.Fatal("duplicate build tags should not produce a noncanonical bundle context")
	}
}

func TestParseModuleAndIdentityRejectMalformedIdentity(t *testing.T) {
	module, version, err := parseModule("module example.com/code/packages/go/demo\n\ngo 1.23\n")
	if err != nil || module != "example.com/code/packages/go/demo" || version != "go1.23" {
		t.Fatalf("valid module parse: %q %q %v", module, version, err)
	}
	for _, input := range []string{
		"module example.com/code/packages/go/demo\nmodule other\ngo 1.23\n",
		"module example.com/code/packages/go/demo extra\ngo 1.23\n",
		"module \"example.com/code/packages/go/demo\ngo 1.23\n",
		"\"module\" example.com/code/packages/go/demo\ngo 1.23\n",
		"module `example.com/code/packages/go/demo`\ngo 1.23\n",
		"module\u00a0example.com/code/packages/go/demo\ngo 1.23\n",
		"module example.com/code/packages/go/demo\nmodule malformed extra\ngo 1.23\n",
		"module example.com/code/packages/go/demo\ngo 1.23\ngo 1.24\n",
		"module example.com/code/packages/go/demo\ngo 1.026\n",
		"module example.com/code/packages/go/demo\ngo 1.26.00\n",
		"module example.com/code/packages/go/demo\ngo \"1.26\"\n",
		"module example.com/code/packages/go/demo\ngo 2.0\n",
		"module example.com/code/packages/go/demo\ngo 1.27\n",
		"module example.com/code/packages/go/demo\n",
	} {
		if _, _, err := parseModule(input); err == nil {
			t.Fatalf("malformed module accepted: %q", input)
		}
	}
	if got := packageIdentityFromModule(module); got != "go/demo" {
		t.Fatalf("package identity = %q", got)
	}
	if got := packageIdentityFromModule("example.com/other/demo"); got != "" {
		t.Fatalf("foreign module received monorepo identity %q", got)
	}
	module, version, err = parseModule("module example.com/code/packages/go/demo// valid inline comment\ngo 1.23 // valid inline comment\n")
	if err != nil || module != "example.com/code/packages/go/demo" || version != "go1.23" {
		t.Fatalf("valid commented directives parsed as %q %q: %v", module, version, err)
	}
	module, version, err = parseModule("module example.com/code/packages/go/demo\ngo 1.26rc1\n")
	if err != nil || module != "example.com/code/packages/go/demo" || version != "go1.26rc1" {
		t.Fatalf("valid Go release candidate parsed as %q %q: %v", module, version, err)
	}
}

func TestScanPackageUsesStrictModuleIdentitySnapshot(t *testing.T) {
	root := physicalTestDir(t)
	writePrepareFixture(t, root, "source.go", "package fixture\n")
	for _, module := range []string{
		"module example.com/code/packages/go/strict-fixture extra\ngo 1.23\n",
		"module \"example.com/code/packages/go/strict-fixture\ngo 1.23\n",
		"\"module\" example.com/code/packages/go/strict-fixture\ngo 1.23\n",
		"module `example.com/code/packages/go/strict-fixture`\ngo 1.23\n",
		"module\u00a0example.com/code/packages/go/strict-fixture\ngo 1.23\n",
		"module example.com/code/packages/go/strict-fixture\nmodule malformed extra\ngo 1.23\n",
		"module example.com/code/packages/go/strict-fixture\ngo 1.026\n",
		"module example.com/code/packages/go/strict-fixture\ngo 1.26.00\n",
		"module example.com/code/packages/go/strict-fixture\ngo \"1.26\"\n",
		"module example.com/code/packages/go/strict-fixture\ngo 2.0\n",
		"module example.com/code/packages/go/strict-fixture\ngo 1.27\n",
	} {
		writePrepareFixture(t, root, "go.mod", module)
		if _, err := scanPackage(root, nil, runtime.GOOS, runtime.GOARCH); err == nil {
			t.Errorf("producer admitted malformed module identity %q", module)
		}
	}
	writePrepareFixture(t, root, "go.mod", "module example.com/code/packages/go/strict-fixture// valid comment\ngo 1.23 // valid comment\n")
	if _, err := scanPackage(root, nil, runtime.GOOS, runtime.GOARCH); err != nil {
		t.Fatalf("producer rejected valid commented module directives: %v", err)
	}
	writePrepareFixture(t, root, "go.mod", "module example.com/code/packages/go/strict-fixture\ngo 1.26rc1\n")
	if _, err := scanPackage(root, nil, runtime.GOOS, runtime.GOARCH); err != nil {
		t.Fatalf("producer rejected valid Go release candidate directive: %v", err)
	}
}

func TestBoundedInputsAndHashPresence(t *testing.T) {
	root := physicalTestDir(t)
	file := filepath.Join(root, "source.go")
	writePrepareFixture(t, root, "source.go", "package fixture\n")
	if _, err := readBoundedRegular(file, 64); err != nil {
		t.Fatal(err)
	}
	if _, err := readBoundedRegular(file, 2); err == nil {
		t.Fatal("oversized source accepted")
	}
	if runtime.GOOS != "windows" {
		outside := filepath.Join(physicalTestDir(t), "outside.go")
		writePrepareFixture(t, filepath.Dir(outside), filepath.Base(outside), "package fixture\n")
		link := filepath.Join(root, "link.go")
		if err := os.Symlink(outside, link); err != nil {
			t.Fatal(err)
		}
		if _, err := readBoundedRegular(link, 64); err == nil {
			t.Fatal("symlink source accepted")
		}
	}
	absent, err := hashInputs([]string{file}, nil)
	if err != nil {
		t.Fatal(err)
	}
	writePrepareFixture(t, root, "required_test_capabilities.json", "")
	present, err := hashInputs([]string{file}, []string{filepath.Join(root, "required_test_capabilities.json")})
	if err != nil {
		t.Fatal(err)
	}
	if absent == present {
		t.Fatal("absent and present-empty metadata must have distinct digests")
	}
}

func TestSnapshotHashDoesNotRereadChangedPaths(t *testing.T) {
	root := physicalTestDir(t)
	path := filepath.Join(root, "client.go")
	writePrepareFixture(t, root, "client.go", "package fixture\nconst Value = 1\n")
	original := []byte("package fixture\nconst Value = 1\n")
	before, err := hashInputSnapshots(map[string][]byte{"src/client.go": original}, map[string][]byte{"meta/go.mod": []byte("module example.com/code/packages/go/snapshot\ngo 1.23\n")})
	if err != nil {
		t.Fatal(err)
	}
	writePrepareFixture(t, root, "client.go", "package fixture\nconst Value = 2\n")
	fromChangedPath, err := hashInputs([]string{path}, nil)
	if err != nil {
		t.Fatal(err)
	}
	fromSnapshot, err := hashInputSnapshots(map[string][]byte{"src/client.go": original}, map[string][]byte{"meta/go.mod": []byte("module example.com/code/packages/go/snapshot\ngo 1.23\n")})
	if err != nil {
		t.Fatal(err)
	}
	if before != fromSnapshot || before == fromChangedPath {
		t.Fatalf("hash did not bind the exact parsed snapshot: before=%s snapshot=%s changed-path=%s", before, fromSnapshot, fromChangedPath)
	}
}

func TestBuildMatcherUsesTheBoundedSourceSnapshot(t *testing.T) {
	root := physicalTestDir(t)
	path := filepath.Join(root, "tagged.go")
	writePrepareFixture(t, root, "tagged.go", "//go:build other\n\npackage fixture\n")
	snapshot := []byte("//go:build snapshot\n\npackage fixture\n")
	context := build.Default
	context.BuildTags = []string{"snapshot"}
	matched, err := matchFileSnapshot(context, root, "tagged.go", path, snapshot)
	if err != nil {
		t.Fatal(err)
	}
	if !matched {
		t.Fatal("build selection did not use the same source snapshot as the parser")
	}
}

func TestScanPackageRejectsOversizedDirectoryInventoryBeforeWalking(t *testing.T) {
	root := physicalTestDir(t)
	writePrepareFixture(t, root, "go.mod", "module example.com/code/packages/go/inventory-fixture\n\ngo 1.23\n")
	for i := 0; i <= maxSourceInventoryEntries; i++ {
		if err := os.Mkdir(filepath.Join(root, fmt.Sprintf("entry-%05d", i)), 0o700); err != nil {
			t.Fatal(err)
		}
	}
	if _, err := scanPackage(root, nil, runtime.GOOS, runtime.GOARCH); err == nil || !strings.Contains(err.Error(), "directory exceeds inventory limit") {
		t.Fatalf("oversized source directory inventory was accepted: %v", err)
	}
}

func TestEnvironmentAndArchitectureHelpers(t *testing.T) {
	for arch, feature := range map[string]string{"amd64": "v1", "arm64": "v8.0", "arm": "7", "386": "sse2", "mips": "softfloat", "mips64": "hardfloat", "other": "default"} {
		if got := defaultArchFeature(arch); got != feature {
			t.Fatalf("default feature for %s is %s, want %s", arch, got, feature)
		}
	}
	for arch, want := range map[string]string{"amd64": "GOAMD64=v1", "arm64": "GOARM64=v8.0", "arm": "GOARM=7", "386": "GO386=sse2", "mips": "GOMIPS=softfloat", "mips64": "GOMIPS64=hardfloat"} {
		if got := architectureFeatureEnv(arch, defaultArchFeature(arch)); len(got) != 1 || got[0] != want {
			t.Fatalf("feature environment for %s: %v", arch, got)
		}
	}
	env := strings.Join(closedGoEnvironment(pinnedGo(), runtime.GOROOT(), "/private", "/private/tools", "/private/cache", "/private/modcache", "/private/gopath", []string{"GOOS=linux", "GOARCH=amd64", "CGO_ENABLED=0"}), "\n")
	for _, expected := range []string{"GOENV=off", "GOFLAGS=", "GOTOOLCHAIN=local", "GOPROXY=off", "GOSUMDB=off", "CGO_ENABLED=0"} {
		if !strings.Contains(env, expected) {
			t.Fatalf("closed producer environment missing %q: %s", expected, env)
		}
	}
}

func TestAmbientSelectorsCannotChangeProducerContext(t *testing.T) {
	t.Setenv("GOOS", runtime.GOOS)
	t.Setenv("GOARCH", runtime.GOARCH)
	if err := validateAmbientBuildContext(runtime.GOOS, runtime.GOARCH, defaultArchFeature(runtime.GOARCH)); err != nil {
		t.Fatalf("actual host context was rejected: %v", err)
	}
	differentGOOS := "windows"
	if runtime.GOOS == "windows" {
		differentGOOS = "linux"
	}
	differentGOARCH := "386"
	if runtime.GOARCH == "386" {
		differentGOARCH = "amd64"
	}
	overrides := []struct{ key, value string }{{"GOOS", differentGOOS}, {"GOARCH", differentGOARCH}, {"GOEXPERIMENT", "none"}}
	if key, value, ok := architectureSelector(); ok {
		overrides = append(overrides, struct{ key, value string }{key, value})
	}
	for _, override := range overrides {
		t.Run(override.key, func(t *testing.T) {
			t.Setenv(override.key, override.value)
			if err := validateAmbientBuildContext(runtime.GOOS, runtime.GOARCH, defaultArchFeature(runtime.GOARCH)); err == nil {
				t.Fatalf("conflicting ambient %s was accepted", override.key)
			}
		})
	}
}

func TestWindowsToolchainExecutableNames(t *testing.T) {
	for _, test := range []struct{ goos, name, want string }{
		{"windows", "go", "go.exe"},
		{"windows", "compile", "compile.exe"},
		{"linux", "go", "go"},
		{"darwin", "asm", "asm"},
	} {
		if got := executableNameForOS(test.name, test.goos); got != test.want {
			t.Fatalf("%s executable name for %s = %q, want %q", test.goos, test.name, got, test.want)
		}
	}
}

func TestCanonicalToolTagsBindArchitectureFeature(t *testing.T) {
	got := canonicalToolTags([]string{"goexperiment.x", "amd64.v2", "other-tag"}, "amd64", "v1")
	want := []string{"amd64.v1", "goexperiment.x", "other-tag"}
	if strings.Join(got, ",") != strings.Join(want, ",") {
		t.Fatalf("canonical tool tags = %v, want %v", got, want)
	}
}

func manifestArchivePath(manifest bundleManifest, importPath string) string {
	for _, entry := range manifest.Archives {
		if entry.ImportPath == importPath {
			return entry.Path
		}
	}
	return ""
}

func fileExists(path string) bool {
	if path == "" {
		return false
	}
	_, err := os.Stat(path)
	return err == nil
}

func TestLimitedWriterAndPackageSourceInventory(t *testing.T) {
	var output bytes.Buffer
	writer := &limitedWriter{writer: &output, limit: 4}
	if n, err := writer.Write([]byte("1234")); n != 4 || err != nil {
		t.Fatalf("bounded write = %d, %v", n, err)
	}
	if _, err := writer.Write([]byte("5")); err == nil {
		t.Fatal("output beyond limit was accepted")
	}
	pkg := listedPackage{Dir: "/tmp/pkg", GoFiles: []string{"b.go", "a.go"}, CgoFiles: []string{"a.go"}}
	paths := packageSourceFiles(pkg)
	if len(paths) != 2 || paths[0] != filepath.Join("/tmp/pkg", "a.go") || paths[1] != filepath.Join("/tmp/pkg", "b.go") {
		t.Fatalf("source inventory is not sorted and unique: %v", paths)
	}
	if err := requireRegularDirectory(filepath.Join(physicalTestDir(t), "missing")); err == nil {
		t.Fatal("missing package directory accepted")
	}
}

func writePrepareFixture(t *testing.T, dir, name, content string) {
	t.Helper()
	if err := os.WriteFile(filepath.Join(dir, name), []byte(content), 0o600); err != nil {
		t.Fatal(err)
	}
}

func pinnedGo() string {
	name := "go"
	if runtime.GOOS == "windows" {
		name += ".exe"
	}
	return filepath.Join(runtime.GOROOT(), "bin", name)
}

func privateTestDir(t *testing.T) string {
	t.Helper()
	dir := physicalTestDir(t)
	if runtime.GOOS != "windows" {
		if err := os.Chmod(dir, 0o700); err != nil {
			t.Fatal(err)
		}
	}
	info, err := os.Stat(dir)
	if err != nil || runtime.GOOS != "windows" && info.Mode().Perm() != 0o700 || runtime.GOOS == "windows" && !windowsPrivateParent(dir) {
		t.Fatalf("test bundle parent is not private: mode=%v err=%v", info.Mode().Perm(), err)
	}
	return dir
}

func TestPrepareParentUnderUmask022InFreshProcess(t *testing.T) {
	if os.Getenv("BVM_UMASK022_CHILD") == "1" {
		if runtime.GOOS == "windows" {
			t.Skip("Windows parent privacy is enforced with ACLs, not a Unix umask")
		}
		restore := setTestUmask022()
		defer restore()
		root := physicalTestDir(t)
		writePrepareFixture(t, root, "go.mod", "module example.com/code/packages/go/umask-fixture\n\ngo 1.23\n")
		writePrepareFixture(t, root, "plain.go", "package fixture\nconst Value = 1\n")
		parent := filepath.Join(physicalTestDir(t), "umask-parent")
		if err := os.Mkdir(parent, 0o777); err != nil {
			t.Fatal(err)
		}
		info, err := os.Stat(parent)
		if err != nil || info.Mode().Perm() != 0o755 {
			t.Fatalf("umask 022 directory mode = %v, err=%v; want 0755", info.Mode().Perm(), err)
		}
		if err := Prepare(root, filepath.Join(parent, "exports"), pinnedGo(), nil); err == nil || !strings.Contains(err.Error(), "parent directory must be private") {
			t.Fatalf("non-private default-umask parent was accepted: %v", err)
		}
		if err := Prepare(root, filepath.Join(privateTestDir(t), "exports"), pinnedGo(), nil); err != nil {
			t.Fatalf("explicitly private test parent was refused: %v", err)
		}
		return
	}
	cmd := exec.Command(os.Args[0], "-test.run=^TestPrepareParentUnderUmask022InFreshProcess$")
	cmd.Env = append(os.Environ(), "BVM_UMASK022_CHILD=1")
	output, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("fresh umask-022 child failed: %v\n%s", err, output)
	}
}
