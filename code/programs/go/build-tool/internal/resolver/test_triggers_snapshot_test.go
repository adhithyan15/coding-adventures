package resolver

import (
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

func snapshotPackage(root, rel, name, language string) discovery.Package {
	return discovery.Package{Name: name, Path: filepath.Join(root, filepath.FromSlash(rel)), Language: language}
}

func TestResolveWithTestTriggersAdmitsBeforeGraphAndLanguageNames(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"subject/Cargo.toml":  "[package]\nname = \"subject\"\n[dev-dependencies]\ncompiler = { path = \"../compiler\", features = [\n" + strings.Repeat("\"x\",\n", maxCargoEntryLines+1) + "] }\n",
		"compiler/Cargo.toml": "[package]\nname = \"compiler\"\n",
		"compiler/BUILD":      "",
	})
	packages := []discovery.Package{
		snapshotPackage(root, "subject", "rust/subject", "rust"),
		snapshotPackage(root, "compiler", "rust/compiler", "rust"),
	}
	var reads []string
	read := func(path string) ([]byte, bool, error) {
		reads = append(reads, filepath.Clean(path))
		return readCargoManifestBytes(path)
	}
	_, _, err := resolveWithTestTriggersAgainst(packages, packages, read)
	var manifestErr *CargoManifestError
	if !errors.As(err, &manifestErr) || !strings.Contains(manifestErr.Reason, "more than 256 lines") {
		t.Fatalf("resolution error = %v, want the strict continuation-line refusal", err)
	}
	want := filepath.Join(root, "subject", "Cargo.toml")
	if len(reads) != 1 || reads[0] != filepath.Clean(want) {
		t.Fatalf("Cargo reads before strict refusal = %v, want only %s", reads, want)
	}
}

func TestSelectedCargoRefusalsUseCallerOrder(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"first/Cargo.toml":  "[package]\nname = \"first\"\n[dev-dependencies]\n[[dev-dependencies]]\n",
		"second/Cargo.toml": "[package]\nname = \"second\"\n[dev-dependencies]\nsecond = { workspace = true }\n",
	})
	first := snapshotPackage(root, "first", "rust/first", "rust")
	second := snapshotPackage(root, "second", "rust/second", "rust")
	var reads []string
	read := func(path string) ([]byte, bool, error) {
		reads = append(reads, filepath.Clean(path))
		return readCargoManifestBytes(path)
	}
	_, _, err := resolveWithTestTriggersAgainst([]discovery.Package{second, first}, []discovery.Package{second, first}, read)
	var manifestErr *CargoManifestError
	if !errors.As(err, &manifestErr) || manifestErr.Path != filepath.Join(second.Path, "Cargo.toml") {
		t.Fatalf("selected-root error = %v, want caller-first manifest %s", err, filepath.Join(second.Path, "Cargo.toml"))
	}
	if len(reads) != 1 || reads[0] != filepath.Clean(manifestErr.Path) {
		t.Fatalf("selected Cargo read order = %v, want only caller-first root", reads)
	}
}

func TestResolveWithTestTriggersReusesSnapshotAcrossRolesAndCalls(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"app/Cargo.toml": "[package]\nname = \"app\"\n[dependencies]\nold = { package = \"shared-old\", path = \"../shared\" }\n" +
			"[dev-dependencies]\nshared = { path = \"../shared\" }\n",
		"shared/Cargo.toml": "[package]\nname = \"shared-old\"\n[dependencies]\nleaf = { path = \"../leaf\" }\n",
		"leaf/Cargo.toml":   "[package]\nname = \"leaf\"\n",
	})
	packages := []discovery.Package{
		snapshotPackage(root, "app", "rust/app", "rust"),
		snapshotPackage(root, "shared", "rust/shared", "rust"),
		snapshotPackage(root, "leaf", "rust/leaf", "rust"),
	}
	sharedManifest := filepath.Join(root, "shared", "Cargo.toml")
	var firstReads = make(map[string]int)
	readFirst := func(path string) ([]byte, bool, error) {
		key := filepath.Clean(path)
		firstReads[key]++
		data, found, err := readCargoManifestBytes(path)
		if err == nil && found && key == filepath.Clean(sharedManifest) {
			// Change the file after the guarded read. Every role in this resolver
			// call must still use the captured package name, link and trigger data.
			changed := "[package]\nname = \"shared-new\"\n"
			if writeErr := os.WriteFile(path, []byte(changed), 0o644); writeErr != nil {
				t.Fatalf("mutate shared manifest after capture: %v", writeErr)
			}
		}
		return data, found, err
	}
	graph, triggers, err := resolveWithTestTriggersAgainst(packages, packages, readFirst)
	if err != nil {
		t.Fatalf("first resolution: %v", err)
	}
	if !graph.HasEdge("rust/shared", "rust/app") || !graph.HasEdge("rust/leaf", "rust/shared") {
		t.Fatalf("first graph did not use captured package/link names: %v", graph.Edges())
	}
	if !sameSet(triggers.Dependents("rust/shared"), []string{"rust/app"}) ||
		!sameSet(triggers.Dependents("rust/leaf"), []string{"rust/app"}) {
		t.Fatalf("first trigger projection did not use captured root and closure facts: %v", triggers)
	}
	for _, pkg := range packages {
		manifest := filepath.Clean(filepath.Join(pkg.Path, "Cargo.toml"))
		if firstReads[manifest] != 1 {
			t.Fatalf("first invocation read %s %d times, want exactly once; reads=%v", manifest, firstReads[manifest], firstReads)
		}
	}

	var secondReads = make(map[string]int)
	readSecond := func(path string) ([]byte, bool, error) {
		secondReads[filepath.Clean(path)]++
		return readCargoManifestBytes(path)
	}
	graph, triggers, err = resolveWithTestTriggersAgainst(packages, packages, readSecond)
	if err != nil {
		t.Fatalf("second resolution: %v", err)
	}
	if graph.HasEdge("rust/shared", "rust/app") {
		t.Fatalf("second invocation reused stale Cargo name facts: %v", graph.Edges())
	}
	if !sameSet(triggers.Dependents("rust/shared"), []string{"rust/app"}) || len(triggers.Dependents("rust/leaf")) != 0 {
		t.Fatalf("second trigger projection did not observe the changed manifest: %v", triggers)
	}
	if secondReads[filepath.Clean(sharedManifest)] != 1 {
		t.Fatalf("second invocation read changed manifest %d times, want one", secondReads[filepath.Clean(sharedManifest)])
	}
}

func TestSelectedRootAndClosureKeepDifferentCargoRoles(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"root/Cargo.toml": "[package]\nname = \"root\"\n[dependencies.lib]\npath = \"../lib\"\n",
		"app/Cargo.toml":  "[package]\nname = \"app\"\n[dev-dependencies]\nroot = { path = \"../root\" }\n",
		"lib/Cargo.toml":  "[package]\nname = \"lib\"\n",
	})
	rootPkg := snapshotPackage(root, "root", "rust/root", "rust")
	appPkg := snapshotPackage(root, "app", "rust/app", "rust")
	libPkg := snapshotPackage(root, "lib", "rust/lib", "rust")
	if _, _, err := ResolveWithTestTriggersAgainst([]discovery.Package{rootPkg, libPkg}, []discovery.Package{rootPkg, appPkg, libPkg}); err != nil {
		t.Fatalf("root-screen-accepted link sub-table was refused without closure traversal: %v", err)
	}
	if _, _, err := ResolveWithTestTriggersAgainst([]discovery.Package{rootPkg, appPkg, libPkg}, []discovery.Package{rootPkg, appPkg, libPkg}); err == nil ||
		!strings.Contains(err.Error(), "dependency table in a shape this reader does not model") {
		t.Fatalf("reached closure did not surface the closure-role refusal: %v", err)
	}
}

func TestFilteredRunIgnoresInvalidKnownOnlyTriggerManifest(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"selected/Cargo.toml": "[package]\nname = \"selected\"\n",
		"known/Cargo.toml":    "[package]\nname = \"known\"\n[[dev-dependencies]]\nignored = { path = \"../missing\" }\n",
	})
	selected := snapshotPackage(root, "selected", "rust/selected", "rust")
	known := snapshotPackage(root, "known", "rust/known", "rust")
	var reads []string
	read := func(path string) ([]byte, bool, error) {
		reads = append(reads, filepath.Clean(path))
		return readCargoManifestBytes(path)
	}
	if _, _, err := resolveWithTestTriggersAgainst([]discovery.Package{selected}, []discovery.Package{selected, known}, read); err != nil {
		t.Fatalf("unselected known-only trigger table vetoed filtered run: %v", err)
	}
	for _, path := range reads {
		if path == filepath.Clean(filepath.Join(known.Path, "Cargo.toml")) {
			t.Fatal("filtered run read a known-only package's trigger manifest")
		}
	}
}

func TestCargoSnapshotMissingRootVersusReachedLinkedManifest(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"empty/BUILD":    "",
		"app/Cargo.toml": "[package]\nname = \"app\"\n[dev-dependencies]\nmissing = { path = \"../missing\" }\n",
		"missing/BUILD":  "",
	})
	empty := snapshotPackage(root, "empty", "rust/empty", "rust")
	if _, triggers, err := ResolveWithTestTriggersAgainst([]discovery.Package{empty}, []discovery.Package{empty}); err != nil || len(triggers) != 0 {
		t.Fatalf("missing selected root manifest = triggers %v, error %v; want found=false behavior", triggers, err)
	}
	app := snapshotPackage(root, "app", "rust/app", "rust")
	missing := snapshotPackage(root, "missing", "python/missing", "python")
	_, _, err := ResolveWithTestTriggersAgainst([]discovery.Package{app}, []discovery.Package{app, missing})
	if err == nil || !strings.Contains(err.Error(), "has no Cargo.toml") {
		t.Fatalf("missing reached linked manifest error = %v, want refusal", err)
	}
}

func TestMosaicCollisionPrecedesSelectedCargoRefusal(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"rust/subject/Cargo.toml":      "[package]\nname = \"subject\"\n[dev-dependencies]\nnot-a-key = { workspace = true }\n",
		"mosaic/a/mosaic-package.toml": "[package]\nname = \"duplicate\"\n",
		"mosaic/b/mosaic-package.toml": "[package]\nname = \"duplicate\"\n",
	})
	packages := []discovery.Package{
		snapshotPackage(root, "rust/subject", "rust/subject", "rust"),
		snapshotPackage(root, "mosaic/a", "mosaic/a", "mosaic"),
		snapshotPackage(root, "mosaic/b", "mosaic/b", "mosaic"),
	}
	reads := 0
	read := func(path string) ([]byte, bool, error) {
		reads++
		return readCargoManifestBytes(path)
	}
	_, _, err := resolveWithTestTriggersAgainst(packages, packages, read)
	if err == nil || !strings.Contains(err.Error(), `claims the Mosaic package name "duplicate"`) {
		t.Fatalf("collision+invalid Cargo error = %v, want Mosaic collision first", err)
	}
	if reads != 0 {
		t.Fatalf("Cargo manifests were read %d times before Mosaic collision refusal", reads)
	}
}
