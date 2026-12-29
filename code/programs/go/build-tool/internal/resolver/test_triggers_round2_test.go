package resolver

// Regression tests for the round-2 security review of the Cargo trigger
// reader. Every test here failed against the round-1 reader (9bbf7fe0eee).

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/validator"
)

// gitMarker makes the fixture root a repository root, so the reader finds
// code/BUILD-EXEMPTIONS beside it.
var gitMarker = map[string]string{".git/HEAD": "ref: refs/heads/main\n"}

func withFiles(base map[string]string, more map[string]string) map[string]string {
	merged := map[string]string{}
	for k, v := range base {
		merged[k] = v
	}
	for k, v := range more {
		merged[k] = v
	}
	return merged
}

// wantSubjectTriggersWith is wantSubjectTriggers with extra fixture files.
func wantSubjectTriggersWith(t *testing.T, subjectCargo string, extra map[string]string, want ...string) {
	t.Helper()
	_, triggers, err := ResolveWithTestTriggers(devDepWorldWith(t, subjectCargo, extra))
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	var got []string
	for dep, dependents := range triggers {
		for _, dependent := range dependents {
			if dependent == "rust/subject" {
				got = append(got, dep)
			}
		}
	}
	if !sameSet(got, want) {
		t.Fatalf("rust/subject is triggered by %v, want %v", got, want)
	}
}

func wantRefusedWith(t *testing.T, subjectCargo string, extra map[string]string) {
	t.Helper()
	_, _, err := ResolveWithTestTriggers(devDepWorldWith(t, subjectCargo, extra))
	if err == nil {
		t.Fatal("want an error, got none")
	}
	if _, ok := err.(*CargoManifestError); !ok {
		t.Fatalf("want *CargoManifestError, got %T: %v", err, err)
	}
}

const devDepOn = plainSubject + "\n[dev-dependencies]\n"

// Finding A: a crate that is not a discovered package root is not a dead
// end — its own [dependencies] are linked into the dependent's tests.
func TestSecurityRound2HelperInsideTheDependentIsFollowed(t *testing.T) {
	wantSubjectTriggersWith(t, devDepOn+`h = { path = "helper" }`+"\n", map[string]string{
		"code/packages/rust/subject/helper/Cargo.toml": "[package]\nname = \"h\"\n\n[dependencies]\ncompiler = { path = \"../../compiler\" }\n",
	}, "rust/compiler", "rust/emit")
}

func TestSecurityRound2HelperInsideAnotherPackageIsFollowed(t *testing.T) {
	wantSubjectTriggersWith(t, devDepOn+`inner = { path = "../emit/inner" }`+"\n", map[string]string{
		"code/packages/rust/emit/inner/Cargo.toml": "[package]\nname = \"inner\"\n\n[build-dependencies]\nhelper-crate = { path = \"../../helper\" }\n",
	}, "rust/emit", "rust/helper")
}

func TestSecurityRound2ListedOrphanIsFollowed(t *testing.T) {
	wantSubjectTriggersWith(t, devDepOn+`orphan = { path = "../orphan" }`+"\n", withFiles(gitMarker, map[string]string{
		"code/BUILD-EXEMPTIONS": "EXCLUDED code/packages/rust/orphan  # test\n",
		"code/packages/rust/orphan/Cargo.toml": "[package]\nname = \"orphan\"\n\n" +
			"[target.'cfg(unix)'.dependencies]\ncompiler = { path = \"../compiler\" }\n\n" +
			// An orphan's own dev-dependencies are not linked into the
			// dependent's tests, so they are not followed.
			"[dev-dependencies]\nhelper-crate = { path = \"../helper\" }\n",
	}), "rust/compiler", "rust/emit")
}

func TestSecurityRound2UnlistedOrphansAreRefused(t *testing.T) {
	crate := "[package]\nname = \"x\"\n\n[dependencies]\ncompiler = { path = \"%s\" }\n"
	for name, tc := range map[string]struct{ dir, back string }{
		"vendor directory": {"code/packages/rust/vendor/launder", "../../compiler"},
		"outside code":     {"elsewhere/launder", "../../code/packages/rust/compiler"},
		"unlisted orphan":  {"code/packages/rust/orphan", "../compiler"},
		"listed by a typo": {"code/packages/rust/orphan2", "../compiler"},
	} {
		t.Run(name, func(t *testing.T) {
			rel, _ := filepath.Rel("code/packages/rust/subject", tc.dir)
			wantRefusedWith(t, devDepOn+fmt.Sprintf("x = { path = %q }\n", filepath.ToSlash(rel)), withFiles(gitMarker, map[string]string{
				"code/BUILD-EXEMPTIONS": "PENDING code/packages/rust/orphan22  # not an exact match\n",
				tc.dir + "/Cargo.toml":  fmt.Sprintf(crate, tc.back),
			}))
		})
	}
}

func TestSecurityRound2OrphanCyclesAreRefusedAndDepthIsCapped(t *testing.T) {
	// Round 3: a cycle among [dependencies] is refused (Cargo rejects it too),
	// so that a cached closure can never be one the cycle cut short.
	wantRefusedWith(t, devDepOn+`a = { path = "../orphan-a" }`+"\n", withFiles(gitMarker, map[string]string{
		"code/BUILD-EXEMPTIONS":                  "PENDING code/packages/rust/orphan-a  # t\nPENDING code/packages/rust/orphan-b  # t\n",
		"code/packages/rust/orphan-a/Cargo.toml": "[package]\nname = \"a\"\n[dependencies]\nb = { path = \"../orphan-b\" }\n",
		"code/packages/rust/orphan-b/Cargo.toml": "[package]\nname = \"b\"\n[dependencies]\na = { path = \"../orphan-a\" }\ncompiler = { path = \"../compiler\" }\n",
	}))

	// A chain longer than the cap is refused rather than truncated.
	files := withFiles(gitMarker, nil)
	var ledger strings.Builder
	for i := 0; i <= maxCargoPathDepth+1; i++ {
		dir := fmt.Sprintf("code/packages/rust/chain-%02d", i)
		ledger.WriteString("PENDING " + dir + "  # t\n")
		files[dir+"/Cargo.toml"] = fmt.Sprintf("[package]\nname = \"c%d\"\n[dependencies]\nnext = { path = \"../chain-%02d\" }\n", i, i+1)
	}
	files["code/BUILD-EXEMPTIONS"] = ledger.String()
	wantRefusedWith(t, devDepOn+`c = { path = "../chain-00" }`+"\n", files)
}

// Finding B: a symlinked directory resolves to its real package, and a path
// that names a package with the wrong letter case is refused.
func TestSecurityRound2SymlinkedDirectoryResolvesToItsTarget(t *testing.T) {
	packages := devDepWorld(t, devDepOn+`compiler = { path = "../compiler-link" }`+"\n")
	link := filepath.Join(filepath.Dir(packages[1].Path), "compiler-link")
	if err := os.Symlink(packages[1].Path, link); err != nil {
		t.Skipf("symlinks unavailable: %v", err)
	}
	_, triggers, err := ResolveWithTestTriggers(packages)
	if err != nil {
		t.Fatal(err)
	}
	if got := triggers.Dependents("rust/compiler"); !sameSet(got, []string{"mosaic/pkg-a", "rust/subject"}) {
		t.Fatalf("rust/compiler dependents = %v", got)
	}
}

func TestSecurityRound2CaseMismatchedPathIsRefused(t *testing.T) {
	packages := devDepWorld(t, devDepOn+`compiler = { path = "../Compiler" }`+"\n")
	_, _, err := ResolveWithTestTriggers(packages)
	if err == nil {
		t.Fatal("want an exact-spelling error, got none")
	}
	if !strings.Contains(err.Error(), `path dependency "../Compiler" does not use the directory's exact spelling`) {
		t.Fatalf("wrong error: %v", err)
	}
}

func TestSecurityRound2NormalizationMismatchedPathIsRefused(t *testing.T) {
	const (
		precomposed = "caf\u00e9"
		decomposed  = "cafe\u0301"
	)
	packages := devDepWorldWith(t,
		devDepOn+fmt.Sprintf("nested = { path = %q }\n", "../compiler/"+decomposed),
		map[string]string{
			"code/packages/rust/compiler/" + precomposed + "/Cargo.toml": "[package]\nname = \"nested\"\n",
		},
	)

	// APFS commonly resolves the decomposed spelling to the precomposed
	// entry. Ext4 commonly does not. Both hosts must reject the manifest:
	// the former as a non-exact alias and the latter as a missing path.
	alias := filepath.Join(packages[1].Path, decomposed)
	_, aliasErr := os.Lstat(alias)
	_, _, err := ResolveWithTestTriggers(packages)
	if err == nil {
		t.Fatal("want an exact-spelling or missing-path error, got none")
	}
	if aliasErr == nil {
		if !strings.Contains(err.Error(), `does not use the directory's exact spelling`) {
			t.Fatalf("filesystem resolves the normalization alias, but resolver returned: %v", err)
		}
		return
	}
	if !os.IsNotExist(aliasErr) {
		t.Fatalf("cannot probe the normalization alias: %v", aliasErr)
	}
	if !strings.Contains(err.Error(), `does not exist`) {
		t.Fatalf("normalization-sensitive filesystem should report the missing path: %v", err)
	}
}

func TestHasExactPathSpellingFailsClosedOnFilesystemErrors(t *testing.T) {
	root := t.TempDir()

	// A genuinely missing component remains true here so follow can report
	// realDirectory's more useful "does not exist" diagnostic.
	if !hasExactPathSpelling(root, "missing") {
		t.Fatal("a missing component should be diagnosed by realDirectory")
	}

	// ReadDir errors are deterministic when the supposed directory is a file.
	notDirectory := filepath.Join(root, "not-a-directory")
	if err := os.WriteFile(notDirectory, []byte("x"), 0600); err != nil {
		t.Fatal(err)
	}
	if hasExactPathSpelling(notDirectory, "child") {
		t.Fatal("a directory-enumeration error must fail closed")
	}

	// An embedded NUL reaches the no-exact-entry Lstat branch but is not a
	// missing path on any Go host. The invalid-name error must fail closed
	// rather than being handed to realDirectory as an ordinary miss.
	if hasExactPathSpelling(root, "invalid\x00component") {
		t.Fatal("a component-stat error must fail closed")
	}

	// Permission bits do not make a directory unreadable on every host
	// (notably Windows and privileged Unix runs). When they do, pin the same
	// fail-closed result for the real unreadable-directory case.
	locked := filepath.Join(root, "locked")
	if err := os.Mkdir(locked, 0700); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = os.Chmod(locked, 0700) })
	if err := os.Chmod(locked, 0); err != nil {
		t.Fatal(err)
	}
	if _, err := os.ReadDir(locked); err != nil && hasExactPathSpelling(locked, "child") {
		t.Fatal("an unreadable directory must fail closed")
	}
}

// Finding C: [patch.<source>] path entries are triggers; every other
// spelling of patch, and [replace], is refused.
func TestSecurityRound2PatchTablesAreTriggers(t *testing.T) {
	for _, header := range []string{`[patch.crates-io]`, `["patch"."crates-io"]`, `[patch.'https://github.com/x/y']`} {
		t.Run(header, func(t *testing.T) {
			wantSubjectTriggers(t, devDepOn+"zz = \"1\"\n\n"+header+"\nzz = { path = \"../compiler\" }\n", "rust/compiler", "rust/emit")
		})
	}
	for name, cargo := range map[string]string{
		"patch sub-table":      "[patch.crates-io.zz]\npath = \"../compiler\"\n" + plainSubject,
		"bare patch table":     "[patch]\ncrates-io = { zz = { path = \"../compiler\" } }\n" + plainSubject,
		"dotted root key":      "patch.crates-io.zz = { path = \"../compiler\" }\n" + plainSubject,
		"inline root key":      "patch = { crates-io = { zz = { path = \"../compiler\" } } }\n" + plainSubject,
		"replace table":        plainSubject + "\n[replace]\n\"zz:1.0.0\" = { path = \"../compiler\" }\n",
		"replace inline":       "replace = { \"zz:1.0.0\" = { path = \"../compiler\" } }\n" + plainSubject,
		"replace quoted table": plainSubject + "\n[\"replace\"]\n\"zz:1.0.0\" = { path = \"../compiler\" }\n",
	} {
		t.Run(name, func(t *testing.T) { wantRefused(t, cargo) })
	}
}

// Finding C: a Cargo configuration file that can redirect dependencies
// (`paths`, `[patch]`) anywhere from the package up to the repository root
// is refused; one that only sets a linker passes.
func TestSecurityRound2CargoConfigOverridesAreRefused(t *testing.T) {
	for name, files := range map[string]map[string]string{
		"paths in the package":          {"code/packages/rust/subject/.cargo/config.toml": "paths = [\"../compiler\"]\n"},
		"patch in an ancestor (legacy)": {"code/.cargo/config": "[patch.crates-io]\nzz = { path = \"packages/rust/compiler\" }\n"},
		"patch at the repository root":  {".cargo/config.toml": "[\"patch\".crates-io]\nzz = { path = \"x\" }\n"},
		"dotted patch key":              {"code/packages/.cargo/config.toml": "patch.crates-io.zz = { path = \"x\" }\n"},
		"undecodable config":            {"code/packages/.cargo/config.toml": "[pat\\u0063h]\n"},
	} {
		t.Run(name, func(t *testing.T) {
			wantRefusedWith(t, devDepOn+"zz = \"1\"\n", withFiles(gitMarker, files))
		})
	}
	// The repository's real configs only pick a Windows linker.
	wantSubjectTriggersWith(t, devDepOn+`compiler = { path = "../compiler" }`+"\n", withFiles(gitMarker, map[string]string{
		".cargo/config.toml":                    "[target.x86_64-pc-windows-msvc]\nlinker = \"rust-lld\"\n",
		"code/packages/rust/.cargo/config.toml": "# comment mentioning patch and paths\n[target.x86_64-pc-windows-msvc]\nlinker = \"rust-lld\"\n",
	}), "rust/compiler", "rust/emit")
}

// Finding D: continuation lines are joined once, and one entry is capped.
func TestSecurityRound2LongContinuedEntriesAreRefusedQuickly(t *testing.T) {
	if maxCargoEntryLines != 256 || maxCargoEntryBytes != 65536 {
		t.Fatalf("continued-entry bounds changed: lines=%d bytes=%d", maxCargoEntryLines, maxCargoEntryBytes)
	}
	var body strings.Builder
	body.WriteString(devDepOn + "compiler = { path = \"../compiler\", features = [\n")
	for body.Len() < maxCargoManifestBytes-64 {
		body.WriteString("\"a\",\n")
	}
	body.WriteString("] }\n")
	fixtureStarted := time.Now()
	packages := devDepWorldWith(t, body.String(), gitMarker)
	fixtureElapsed := time.Since(fixtureStarted)
	start := time.Now()
	_, _, err := ResolveWithTestTriggers(packages)
	elapsed := time.Since(start)
	t.Logf("1 MiB fixture setup=%v; full resolution=%v", fixtureElapsed, elapsed)
	wantLongEntryCapRefusal(t, err, filepath.Join(packages[len(packages)-1].Path, "Cargo.toml"))
	if elapsed > time.Second {
		t.Fatalf("full resolution of the 1 MiB continued entry took %v", elapsed)
	}
}

func continuedFeatureEntry(features []string) string {
	var body strings.Builder
	body.WriteString(devDepOn + "compiler = { path = \"../compiler\", features = [\n")
	for _, feature := range features {
		body.WriteString(feature + "\n")
	}
	body.WriteString("] }\n")
	return body.String()
}

func featureStringLine(length int) string {
	if length < 4 {
		panic("feature line must fit a quoted string and comma")
	}
	return "\"" + strings.Repeat("a", length-3) + "\","
}

func pendingFeatureBytes(features []string) int {
	start := "compiler = { path = \"../compiler\", features = ["
	close := "] }"
	count := len(start) + len(close) + 1
	for _, feature := range features {
		count += len(feature) + 1
	}
	return count
}

func wantContinuedEntryCapRefusal(t *testing.T, cargo string) {
	t.Helper()
	packages := devDepWorldWith(t, cargo, gitMarker)
	_, _, err := ResolveWithTestTriggers(packages)
	wantLongEntryCapRefusal(t, err, filepath.Join(packages[len(packages)-1].Path, "Cargo.toml"))
}

func TestSecurityRound2ContinuedEntryExactLineAndByteBoundaries(t *testing.T) {
	if maxCargoEntryLines != 256 || maxCargoEntryBytes != 65536 {
		t.Fatalf("continued-entry bounds changed: lines=%d bytes=%d", maxCargoEntryLines, maxCargoEntryBytes)
	}
	// The start and closing lines count, so 254 feature rows reach exactly 256
	// entry lines. The accepted package edge proves the row was fully parsed.
	exactLines := make([]string, 256-2)
	for index := range exactLines {
		exactLines[index] = featureStringLine(4)
	}
	wantSubjectTriggersWith(t, continuedFeatureEntry(exactLines), gitMarker, "rust/compiler", "rust/emit")

	tooManyLines := append(append([]string(nil), exactLines...), featureStringLine(4))
	wantContinuedEntryCapRefusal(t, continuedFeatureEntry(tooManyLines))

	// Three valid string rows reach exactly 65,536 accumulated entry bytes,
	// staying well below the separate 256-line cap.
	byteRows := make([]string, 3)
	remaining := 65536 - pendingFeatureBytes(nil)
	for index := range byteRows {
		contribution := remaining / (len(byteRows) - index)
		byteRows[index] = featureStringLine(contribution - 1)
		remaining -= contribution
	}
	if remaining != 0 || pendingFeatureBytes(byteRows) != 65536 {
		t.Fatalf("constructed feature entry bytes=%d, want 65536 (remainder %d)", pendingFeatureBytes(byteRows), remaining)
	}
	wantSubjectTriggersWith(t, continuedFeatureEntry(byteRows), gitMarker, "rust/compiler", "rust/emit")

	overByte := append([]string(nil), byteRows...)
	last := overByte[len(overByte)-1]
	overByte[len(overByte)-1] = "\"" + strings.Repeat("a", len(last)-2) + "\","
	if got := pendingFeatureBytes(overByte); got != 65537 {
		t.Fatalf("over-cap feature entry bytes=%d, want 65537", got)
	}
	// The distinct malformed suffix must not supersede the earlier cap refusal.
	wantContinuedEntryCapRefusal(t, continuedFeatureEntry(overByte)+"not a table\n")
}

func wantLongEntryCapRefusal(t *testing.T, err error, wantManifestPath string) {
	t.Helper()
	var manifestErr *CargoManifestError
	if !errors.As(err, &manifestErr) {
		t.Fatalf("want *CargoManifestError for the continued-entry cap, got %v", err)
	}
	if manifestErr.Path != wantManifestPath {
		t.Fatalf("cap refusal names %q, want subject manifest %q", manifestErr.Path, wantManifestPath)
	}
	wantReason := fmt.Sprintf(
		"line 6: one dependency entry spans more than %d lines or %d bytes",
		maxCargoEntryLines,
		maxCargoEntryBytes,
	)
	if manifestErr.Reason != wantReason {
		t.Fatalf("continued-entry refusal reason = %q, want %q", manifestErr.Reason, wantReason)
	}
}

// A -language run resolves path entries against every discovered package:
// with only the filtered list, a path into a filtered-out package would look
// like an unlisted crate and stop the plan.
func TestSecurityRound2FilteredRunsResolveAgainstEveryPackage(t *testing.T) {
	all := devDepWorld(t, plainSubject)
	mosaicOnly := []discovery.Package{all[3]}
	if _, _, err := ResolveWithTestTriggers(mosaicOnly); err == nil {
		t.Fatal("without the full package list the compiler path should be refused")
	}
	_, triggers, err := ResolveWithTestTriggersAgainst(testRoot, validator.DiskFiles(testRoot), mosaicOnly, all)
	if err != nil {
		t.Fatal(err)
	}
	if got := triggers.Dependents("rust/compiler"); !sameSet(got, []string{"mosaic/pkg-a"}) {
		t.Fatalf("rust/compiler dependents = %v", got)
	}
}
