package resolver

import (
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/validator"
)

func snapshotPackage(root, rel, name, language string) discovery.Package {
	return discovery.Package{Name: name, Path: filepath.Join(root, filepath.FromSlash(rel)), Language: language}
}

// makeCanonicalSnapshotFixture canonicalizes only the trusted t.TempDir root
// used to create resolver fixtures. Individual package paths and deliberate
// symlink aliases remain untouched so logical-path behavior stays covered.
func makeCanonicalSnapshotFixture(t *testing.T, tree map[string]string) string {
	t.Helper()
	root := makeFixture(t, tree)
	canonical, err := filepath.EvalSymlinks(root)
	if err != nil {
		t.Fatalf("canonicalize trusted snapshot fixture root: %v", err)
	}
	return canonical
}

func TestResolveWithTestTriggersAdmitsBeforeGraphAndLanguageNames(t *testing.T) {
	root := makeCanonicalSnapshotFixture(t, map[string]string{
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
		return diskManifests().readCargoManifestBytes(path)
	}
	_, _, err := diskManifests().resolve(packages, packages, read)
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
	root := makeCanonicalSnapshotFixture(t, map[string]string{
		"first/Cargo.toml":  "[package]\nname = \"first\"\n[dev-dependencies]\n[[dev-dependencies]]\n",
		"second/Cargo.toml": "[package]\nname = \"second\"\n[dev-dependencies]\nsecond = { workspace = true }\n",
	})
	first := snapshotPackage(root, "first", "rust/first", "rust")
	second := snapshotPackage(root, "second", "rust/second", "rust")
	var reads []string
	read := func(path string) ([]byte, bool, error) {
		reads = append(reads, filepath.Clean(path))
		return diskManifests().readCargoManifestBytes(path)
	}
	_, _, err := diskManifests().resolve([]discovery.Package{second, first}, []discovery.Package{second, first}, read)
	var manifestErr *CargoManifestError
	if !errors.As(err, &manifestErr) || manifestErr.Path != filepath.Join(second.Path, "Cargo.toml") {
		t.Fatalf("selected-root error = %v, want caller-first manifest %s", err, filepath.Join(second.Path, "Cargo.toml"))
	}
	if len(reads) != 1 || reads[0] != filepath.Clean(manifestErr.Path) {
		t.Fatalf("selected Cargo read order = %v, want only caller-first root", reads)
	}
}

func TestResolveWithTestTriggersReusesSnapshotAcrossRolesAndCalls(t *testing.T) {
	root := makeCanonicalSnapshotFixture(t, map[string]string{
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
	mutationCalls := 0
	readFirst := func(path string) ([]byte, bool, error) {
		key := filepath.Clean(path)
		firstReads[key]++
		data, found, err := diskManifests().readCargoManifestBytes(path)
		if err == nil && found && key == filepath.Clean(sharedManifest) {
			mutationCalls++
			// Change the file after the guarded read. Every role in this resolver
			// call must still use the captured package name, link and trigger data.
			changed := "[package]\nname = \"shared-new\"\n"
			if writeErr := os.WriteFile(path, []byte(changed), 0o644); writeErr != nil {
				t.Fatalf("mutate shared manifest after capture: %v", writeErr)
			}
		}
		return data, found, err
	}
	graph, triggers, err := diskManifests().resolve(packages, packages, readFirst)
	if mutationCalls != 1 {
		t.Fatalf("post-capture mutation callback ran %d times, want exactly once", mutationCalls)
	}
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
		return diskManifests().readCargoManifestBytes(path)
	}
	graph, triggers, err = diskManifests().resolve(packages, packages, readSecond)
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
	root := makeCanonicalSnapshotFixture(t, map[string]string{
		"root/Cargo.toml": "[package]\nname = \"root\"\n[dependencies.lib]\npath = \"../lib\"\n",
		"app/Cargo.toml":  "[package]\nname = \"app\"\n[dev-dependencies]\nroot = { path = \"../root\" }\n",
		"lib/Cargo.toml":  "[package]\nname = \"lib\"\n",
	})
	rootPkg := snapshotPackage(root, "root", "rust/root", "rust")
	appPkg := snapshotPackage(root, "app", "rust/app", "rust")
	libPkg := snapshotPackage(root, "lib", "rust/lib", "rust")
	if _, _, err := ResolveWithTestTriggersAgainst(testRoot, validator.DiskFiles(testRoot), []discovery.Package{rootPkg, libPkg}, []discovery.Package{rootPkg, appPkg, libPkg}); err != nil {
		t.Fatalf("root-screen-accepted link sub-table was refused without closure traversal: %v", err)
	}
	if _, _, err := ResolveWithTestTriggersAgainst(testRoot, validator.DiskFiles(testRoot), []discovery.Package{rootPkg, appPkg, libPkg}, []discovery.Package{rootPkg, appPkg, libPkg}); err == nil ||
		!strings.Contains(err.Error(), "dependency table in a shape this reader does not model") {
		t.Fatalf("reached closure did not surface the closure-role refusal: %v", err)
	}
}

func TestFilteredRunIgnoresInvalidKnownOnlyTriggerManifest(t *testing.T) {
	root := makeCanonicalSnapshotFixture(t, map[string]string{
		"selected/Cargo.toml": "[package]\nname = \"selected\"\n",
		"known/Cargo.toml":    "[package]\nname = \"known\"\n[[dev-dependencies]]\nignored = { path = \"../missing\" }\n",
	})
	selected := snapshotPackage(root, "selected", "rust/selected", "rust")
	known := snapshotPackage(root, "known", "rust/known", "rust")
	var reads []string
	read := func(path string) ([]byte, bool, error) {
		reads = append(reads, filepath.Clean(path))
		return diskManifests().readCargoManifestBytes(path)
	}
	if _, _, err := diskManifests().resolve([]discovery.Package{selected}, []discovery.Package{selected, known}, read); err != nil {
		t.Fatalf("unselected known-only trigger table vetoed filtered run: %v", err)
	}
	selectedManifest := filepath.Clean(filepath.Join(selected.Path, "Cargo.toml"))
	selectedReads := 0
	for _, path := range reads {
		if filepath.Clean(path) == selectedManifest {
			selectedReads++
		}
		if path == filepath.Clean(filepath.Join(known.Path, "Cargo.toml")) {
			t.Fatal("filtered run read a known-only package's trigger manifest")
		}
	}
	if selectedReads != 1 {
		t.Fatalf("filtered run read selected package manifest %d times, want exactly once; reads=%v", selectedReads, reads)
	}
}

func TestCargoSnapshotMissingRootVersusReachedLinkedManifest(t *testing.T) {
	root := makeCanonicalSnapshotFixture(t, map[string]string{
		"empty/BUILD":    "",
		"app/Cargo.toml": "[package]\nname = \"app\"\n[dev-dependencies]\nmissing = { path = \"../missing\" }\n",
		"missing/BUILD":  "",
	})
	empty := snapshotPackage(root, "empty", "rust/empty", "rust")
	if _, triggers, err := ResolveWithTestTriggersAgainst(testRoot, validator.DiskFiles(testRoot), []discovery.Package{empty}, []discovery.Package{empty}); err != nil || len(triggers) != 0 {
		t.Fatalf("missing selected root manifest = triggers %v, error %v; want found=false behavior", triggers, err)
	}
	app := snapshotPackage(root, "app", "rust/app", "rust")
	missing := snapshotPackage(root, "missing", "python/missing", "python")
	_, _, err := ResolveWithTestTriggersAgainst(testRoot, validator.DiskFiles(testRoot), []discovery.Package{app}, []discovery.Package{app, missing})
	if err == nil || !strings.Contains(err.Error(), "has no Cargo.toml") {
		t.Fatalf("missing reached linked manifest error = %v, want refusal", err)
	}
}

func TestMosaicCollisionPrecedesSelectedCargoRefusal(t *testing.T) {
	root := makeCanonicalSnapshotFixture(t, map[string]string{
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
		return diskManifests().readCargoManifestBytes(path)
	}
	_, _, err := diskManifests().resolve(packages, packages, read)
	if err == nil || !strings.Contains(err.Error(), `claims the Mosaic package name "duplicate"`) {
		t.Fatalf("collision+invalid Cargo error = %v, want Mosaic collision first", err)
	}
	if reads != 0 {
		t.Fatalf("Cargo manifests were read %d times before Mosaic collision refusal", reads)
	}
}

func TestOnePhysicalManifestKeepsEachSelectedLanguageRole(t *testing.T) {
	for _, order := range [][]string{{"rust", "mosaic"}, {"mosaic", "rust"}} {
		name := strings.Join(order, "-then-")
		t.Run(name, func(t *testing.T) {
			root := makeCanonicalSnapshotFixture(t, map[string]string{
				".git/HEAD":                  "ref: refs/heads/main\n",
				"shared/Cargo.toml":          "[package]\nname = \"shared\"\n[dependencies]\nlib = { path = \"../lib\" }\n",
				"lib/Cargo.toml":             "[package]\nname = \"lib\"\n",
				"mosaic/BUILD":               "",
				"mosaic/mosaic-package.toml": "[package]\nname = \"shared-mosaic\"\n",
			})
			sharedPath := filepath.Join(root, "shared")
			rust := discovery.Package{Name: "rust/shared", Path: sharedPath, Language: "rust"}
			mosaic := discovery.Package{Name: "mosaic/shared", Path: sharedPath, Language: "mosaic"}
			lib := snapshotPackage(root, "lib", "rust/lib", "rust")
			byLanguage := map[string]discovery.Package{"rust": rust, "mosaic": mosaic}
			packages := []discovery.Package{byLanguage[order[0]], byLanguage[order[1]], lib}
			counts := make(map[string]int)
			read := func(path string) ([]byte, bool, error) {
				counts[filepath.Clean(path)]++
				return diskManifests().readCargoManifestBytes(path)
			}
			graph, triggers, err := diskManifests().resolve(packages, packages, read)
			if err != nil {
				t.Fatalf("resolution: %v", err)
			}
			if !graph.HasEdge("rust/lib", "rust/shared") {
				t.Fatalf("Rust graph did not use the Rust role: %v", graph.Edges())
			}
			if got := triggers.Dependents("rust/lib"); !sameSet(got, []string{"mosaic/shared"}) {
				t.Fatalf("Mosaic trigger projection = %v, want only mosaic/shared", got)
			}
			manifest := filepath.Clean(filepath.Join(sharedPath, "Cargo.toml"))
			if counts[manifest] != 1 {
				t.Fatalf("shared selected Cargo manifest read %d times, want one; reads=%v", counts[manifest], counts)
			}
		})
	}
}

func TestOnePhysicalManifestDefersSecondaryRoleRefusalInCallerOrder(t *testing.T) {
	for _, order := range [][]string{{"rust", "mosaic"}, {"mosaic", "rust"}} {
		name := strings.Join(order, "-then-")
		t.Run(name, func(t *testing.T) {
			root := makeCanonicalSnapshotFixture(t, map[string]string{
				".git/HEAD":         "ref: refs/heads/main\n",
				"shared/Cargo.toml": "[package]\nname = \"shared\"\n[dependencies.lib]\npath = \"../lib\"\n",
				"lib/Cargo.toml":    "[package]\nname = \"lib\"\n",
			})
			shared := filepath.Join(root, "shared")
			byLanguage := map[string]discovery.Package{
				"rust":   {Name: "rust/shared", Path: shared, Language: "rust"},
				"mosaic": {Name: "mosaic/shared", Path: shared, Language: "mosaic"},
			}
			packages := []discovery.Package{byLanguage[order[0]], byLanguage[order[1]]}
			var reads []string
			read := func(path string) ([]byte, bool, error) {
				reads = append(reads, filepath.Clean(path))
				return diskManifests().readCargoManifestBytes(path)
			}
			_, _, err := diskManifests().resolve(packages, packages, read)
			var manifestErr *CargoManifestError
			if !errors.As(err, &manifestErr) || manifestErr.Path != filepath.Join(shared, "Cargo.toml") ||
				!strings.Contains(manifestErr.Reason, "shape this reader does not model") {
				t.Fatalf("secondary role refusal = %v", err)
			}
			if len(reads) != 1 || reads[0] != filepath.Clean(filepath.Join(shared, "Cargo.toml")) {
				t.Fatalf("same-path role reads = %v, want one captured manifest", reads)
			}
		})
	}
}

func TestSecondaryRoleRefusalDoesNotPreemptInterleavedSelectedRoot(t *testing.T) {
	root := makeCanonicalSnapshotFixture(t, map[string]string{
		".git/HEAD":         "ref: refs/heads/main\n",
		"shared/Cargo.toml": "[package]\nname = \"shared\"\n[dependencies.lib]\npath = \"../lib\"\n",
		"bad/Cargo.toml":    "[package]\nname = \"bad\"\n[dev-dependencies]\nlib = { path = \"../lib\", features = [\n" + strings.Repeat("\"x\",\n", maxCargoEntryLines+1) + "] }\n",
		"lib/Cargo.toml":    "[package]\nname = \"lib\"\n",
	})
	sharedPath := filepath.Join(root, "shared")
	sharedRust := discovery.Package{Name: "rust/shared", Path: sharedPath, Language: "rust"}
	sharedMosaic := discovery.Package{Name: "mosaic/shared", Path: sharedPath, Language: "mosaic"}
	badRust := snapshotPackage(root, "bad", "rust/bad", "rust")

	tests := []struct {
		name        string
		packages    []discovery.Package
		wantPath    string
		wantReason  string
		wantBadRead int
	}{
		{
			name:        "interleaved Rust role reaches bad selected root before Mosaic role",
			packages:    []discovery.Package{sharedRust, badRust, sharedMosaic},
			wantPath:    filepath.Join(badRust.Path, "Cargo.toml"),
			wantReason:  "more than 256 lines",
			wantBadRead: 1,
		},
		{
			name:        "Mosaic role refusal wins before later bad selected root",
			packages:    []discovery.Package{sharedMosaic, badRust, sharedRust},
			wantPath:    filepath.Join(sharedPath, "Cargo.toml"),
			wantReason:  "shape this reader does not model",
			wantBadRead: 0,
		},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			counts := make(map[string]int)
			read := func(path string) ([]byte, bool, error) {
				counts[filepath.Clean(path)]++
				return diskManifests().readCargoManifestBytes(path)
			}
			_, _, err := diskManifests().resolve(test.packages, test.packages, read)
			var manifestErr *CargoManifestError
			if !errors.As(err, &manifestErr) || manifestErr.Path != test.wantPath || !strings.Contains(manifestErr.Reason, test.wantReason) {
				t.Fatalf("selected-root refusal = %v; want path %q and reason containing %q", err, test.wantPath, test.wantReason)
			}
			sharedManifest := filepath.Clean(filepath.Join(sharedPath, "Cargo.toml"))
			badManifest := filepath.Clean(filepath.Join(badRust.Path, "Cargo.toml"))
			if counts[sharedManifest] != 1 || counts[badManifest] != test.wantBadRead {
				t.Fatalf("manifest reads = %v; want shared=1, bad=%d", counts, test.wantBadRead)
			}
		})
	}
}

func TestAliasRetargetCannotRekeyCapturedCargoFacts(t *testing.T) {
	root := makeCanonicalSnapshotFixture(t, map[string]string{
		".git/HEAD":         "ref: refs/heads/main\n",
		"real-a/Cargo.toml": "[package]\nname = \"shared-a\"\n[dev-dependencies]\nleaf = { path = \"../leaf-a\" }\n",
		"real-b/Cargo.toml": "[package]\nname = \"shared-b\"\n[dependencies]\nleaf = { path = \"../leaf-b\" }\n",
		"app/Cargo.toml":    "[package]\nname = \"app\"\n[dev-dependencies]\nshared = { path = \"../alias\" }\n",
		"leaf-a/Cargo.toml": "[package]\nname = \"leaf-a\"\n",
		"leaf-b/Cargo.toml": "[package]\nname = \"leaf-b\"\n",
	})
	alias := filepath.Join(root, "alias")
	realA := filepath.Join(root, "real-a")
	realB := filepath.Join(root, "real-b")
	if err := os.Symlink(realA, alias); err != nil {
		t.Skipf("create directory alias for identity regression: %v", err)
	}
	selectedAlias := discovery.Package{Name: "rust/shared", Path: alias, Language: "rust"}
	app := snapshotPackage(root, "app", "rust/app", "rust")
	leafA := snapshotPackage(root, "leaf-a", "rust/leaf-a", "rust")
	leafB := snapshotPackage(root, "leaf-b", "rust/leaf-b", "rust")
	packages := []discovery.Package{app, selectedAlias, leafB}
	known := []discovery.Package{app, selectedAlias, leafA, leafB}
	counts := make(map[string]int)
	retargeted := false
	read := func(path string) ([]byte, bool, error) {
		key := filepath.Clean(path)
		counts[key]++
		data, found, err := diskManifests().readCargoManifestBytes(path)
		if err == nil && found && key == filepath.Join(realA, "Cargo.toml") && !retargeted {
			if removeErr := os.Remove(alias); removeErr != nil {
				t.Fatalf("remove alias after snapshot capture: %v", removeErr)
			}
			if symlinkErr := os.Symlink(realB, alias); symlinkErr != nil {
				t.Fatalf("retarget alias after snapshot capture: %v", symlinkErr)
			}
			retargeted = true
		}
		return data, found, err
	}
	snapshots := diskManifests().newCargoManifestSnapshots(read)
	prepareErr := snapshots.prepareSelected(packages)
	if !retargeted || counts[filepath.Join(realA, "Cargo.toml")] != 1 {
		t.Fatalf("selected alias retarget injection did not fire exactly once before checking preparation: retargeted=%t reads=%v", retargeted, counts)
	}
	if prepareErr != nil {
		t.Fatalf("prepare selected snapshots: %v", prepareErr)
	}
	_, err := resolveTestTriggersWithSnapshots(packages, known, snapshots)
	var manifestErr *CargoManifestError
	if !errors.As(err, &manifestErr) || manifestErr.Path != filepath.Join(alias, "Cargo.toml") ||
		!strings.Contains(manifestErr.Reason, "directory changed") || strings.Contains(manifestErr.Reason, "not admitted") {
		t.Fatalf("retargeted selected manifest error = %v, want explicit directory-drift refusal", err)
	}
	if counts[filepath.Join(realA, "Cargo.toml")] != 1 || counts[filepath.Join(realB, "Cargo.toml")] != 1 ||
		counts[filepath.Join(root, "leaf-a", "Cargo.toml")] != 0 {
		t.Fatalf("physical manifest read counts = %v, want one read of A and B, and no A/leaf traversal", counts)
	}
}

func TestClosureRefusesAliasRetargetDuringCanonicalRead(t *testing.T) {
	root := makeCanonicalSnapshotFixture(t, map[string]string{
		".git/HEAD":         "ref: refs/heads/main\n",
		"real-a/Cargo.toml": "[package]\nname = \"shared-a\"\n[dependencies.leaf]\npath = \"../leaf-a\"\n",
		"real-b/Cargo.toml": "[package]\nname = \"shared-b\"\n",
		"app/Cargo.toml":    "[package]\nname = \"app\"\n[dev-dependencies]\nshared = { path = \"../alias\" }\n",
		"leaf-a/Cargo.toml": "[package]\nname = \"leaf-a\"\n",
	})
	alias := filepath.Join(root, "alias")
	realA := filepath.Join(root, "real-a")
	realB := filepath.Join(root, "real-b")
	if err := os.Symlink(realA, alias); err != nil {
		t.Skipf("create directory alias for closure identity regression: %v", err)
	}
	app := snapshotPackage(root, "app", "rust/app", "rust")
	selectedAlias := discovery.Package{Name: "rust/shared", Path: alias, Language: "rust"}
	leafA := snapshotPackage(root, "leaf-a", "rust/leaf-a", "rust")
	packages := []discovery.Package{app}
	known := []discovery.Package{app, selectedAlias, leafA}
	counts := make(map[string]int)
	retargeted := false
	read := func(path string) ([]byte, bool, error) {
		key := filepath.Clean(path)
		counts[key]++
		data, found, err := diskManifests().readCargoManifestBytes(path)
		if err == nil && found && key == filepath.Join(realA, "Cargo.toml") && !retargeted {
			if removeErr := os.Remove(alias); removeErr != nil {
				t.Fatalf("remove alias after closure capture: %v", removeErr)
			}
			if symlinkErr := os.Symlink(realB, alias); symlinkErr != nil {
				t.Fatalf("retarget alias after closure capture: %v", symlinkErr)
			}
			retargeted = true
		}
		return data, found, err
	}
	snapshots := diskManifests().newCargoManifestSnapshots(read)
	if err := snapshots.prepareSelected(packages); err != nil {
		t.Fatalf("prepare selected snapshots: %v", err)
	}
	_, err := resolveTestTriggersWithSnapshots(packages, known, snapshots)
	if !retargeted || counts[filepath.Join(realA, "Cargo.toml")] != 1 || counts[filepath.Join(realB, "Cargo.toml")] != 0 {
		t.Fatalf("closure alias retarget injection did not fire exactly once before result evaluation: retargeted=%t reads=%v", retargeted, counts)
	}
	var manifestErr *CargoManifestError
	if !errors.As(err, &manifestErr) || manifestErr.Path != filepath.Join(alias, "Cargo.toml") ||
		!strings.Contains(manifestErr.Reason, "directory changed") {
		t.Fatalf("closure retarget result = %v, want alias-attributed directory-drift refusal", err)
	}
}

func TestSelectedManifestWithUnresolvedDirectoryAndFoundBytesRefuses(t *testing.T) {
	root := makeCanonicalSnapshotFixture(t, map[string]string{".git/HEAD": "ref: refs/heads/main\n"})
	pkg := discovery.Package{Name: "rust/missing", Path: filepath.Join(root, "missing"), Language: "rust"}
	snapshots := diskManifests().newCargoManifestSnapshots(func(path string) ([]byte, bool, error) {
		if path != filepath.Join(pkg.Path, "Cargo.toml") {
			t.Fatalf("reader path = %q; want logical missing path", path)
		}
		return []byte("[package]\nname = \"missing\"\n"), true, nil
	})
	err := snapshots.prepareSelected([]discovery.Package{pkg})
	var manifestErr *CargoManifestError
	if !errors.As(err, &manifestErr) || manifestErr.Path != filepath.Join(pkg.Path, "Cargo.toml") ||
		!strings.Contains(manifestErr.Reason, "identity could not be established") {
		t.Fatalf("found bytes without resolved directory = %v, want fail-closed identity refusal", err)
	}
}

func TestStrictRootRefusalPrecedesIdentityAndLenientProjections(t *testing.T) {
	root := makeCanonicalSnapshotFixture(t, map[string]string{
		"subject/Cargo.toml": "[package]\nname = \"subject\"\n[dev-dependencies]\ncompiler = { path = \"../compiler\", features = [\n" +
			strings.Repeat("\"x\",\n", maxCargoEntryLines+1) + "] }\n",
	})
	pkg := snapshotPackage(root, "subject", "rust/subject", "rust")
	nameCalls, linkCalls := 0, 0
	snapshots := diskManifests().newCargoManifestSnapshots(nil)
	snapshots.packageNameProjection = func(string) string {
		nameCalls++
		return "subject"
	}
	snapshots.linkNameProjection = func(string) ([]string, error) {
		linkCalls++
		return nil, nil
	}
	err := snapshots.prepareSelected([]discovery.Package{pkg})
	if err == nil || !strings.Contains(err.Error(), "more than 256 lines") {
		t.Fatalf("strict root refusal = %v, want continuation-line cap", err)
	}
	if nameCalls != 0 || linkCalls != 0 {
		t.Fatalf("identity/link projections ran before strict admission: name=%d links=%d", nameCalls, linkCalls)
	}
}

func TestDeferredClosureErrorRetainsOnlyBoundedDiagnostic(t *testing.T) {
	longKey := strings.Repeat("x", 128<<10)
	root := makeCanonicalSnapshotFixture(t, map[string]string{
		"source/Cargo.toml": "[package]\nname = \"source\"\n[dependencies." + longKey + "]\n",
		"app/Cargo.toml":    "[package]\nname = \"app\"\n[dev-dependencies]\nsource = { path = \"../source\" }\n",
	})
	source := snapshotPackage(root, "source", "rust/source", "rust")
	app := snapshotPackage(root, "app", "rust/app", "rust")
	_, _, err := ResolveWithTestTriggersAgainst(testRoot, validator.DiskFiles(testRoot), []discovery.Package{source, app}, []discovery.Package{source, app})
	var manifestErr *CargoManifestError
	if !errors.As(err, &manifestErr) || manifestErr.Path != filepath.Join(source.Path, "Cargo.toml") {
		t.Fatalf("deferred closure error = %v, want source manifest refusal", err)
	}
	if len(manifestErr.Reason) > maxCargoRetainedErrorReasonBytes ||
		!strings.Contains(manifestErr.Reason, "details truncated") ||
		!strings.Contains(manifestErr.Reason, "shape this reader does not model") {
		t.Fatalf("deferred closure diagnostic has no bounded size or reason: len=%d %q", len(manifestErr.Reason), manifestErr.Reason)
	}
}
