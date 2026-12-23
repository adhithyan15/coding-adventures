package discovery

import (
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
)

// ---------------------------------------------------------------------------
// Helpers: create temporary directory structures for testing
// ---------------------------------------------------------------------------

// makeFixture creates a temporary directory tree and returns its root path.
// The tree map keys are relative paths (using "/" separators); values are
// file contents. Directories are created implicitly.
func makeFixture(t *testing.T, tree map[string]string) string {
	t.Helper()
	root := t.TempDir()
	for relPath, content := range tree {
		absPath := filepath.Join(root, filepath.FromSlash(relPath))
		if err := os.MkdirAll(filepath.Dir(absPath), 0755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(absPath, []byte(content), 0644); err != nil {
			t.Fatal(err)
		}
	}
	return root
}

func mustDiscoverPackages(t *testing.T, root string) []Package {
	t.Helper()
	packages, err := DiscoverPackages(root)
	if err != nil {
		t.Fatal(err)
	}
	return packages
}

// ---------------------------------------------------------------------------
// Tests for readLines
// ---------------------------------------------------------------------------

func TestReadLinesSkipsBlanksAndComments(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"test.txt": "alpha\n\n# comment\nbeta\n  gamma  \n",
	})
	lines := readLines(filepath.Join(root, "test.txt"))
	if len(lines) != 3 {
		t.Fatalf("expected 3 lines, got %d: %v", len(lines), lines)
	}
	if lines[0] != "alpha" || lines[1] != "beta" || lines[2] != "gamma" {
		t.Fatalf("unexpected lines: %v", lines)
	}
}

func TestReadLinesMissingFile(t *testing.T) {
	lines := readLines("/nonexistent/path/file.txt")
	if lines != nil {
		t.Fatalf("expected nil for missing file, got %v", lines)
	}
}

// TestReadLinesStripsPosixSetFlagsPreamble covers the two forms actually
// used across this repo's BUILD files (`set -e`, `set -eu`) plus a
// multi-flag variant, confirming they never reach BuildCommands. On Windows
// these lines run under `cmd /C`, where bare `set -eu` is cmd's own
// "print variable -eu" syntax — it printed "Environment variable -eu not
// defined" and failed the whole package build, even though the directive
// was already inert everywhere (executor.go checks each BuildCommands
// entry's exit code independently; `set -e` never reached across the
// process boundary between one line and the next).
func TestReadLinesStripsPosixSetFlagsPreamble(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"BUILD": "set -e\ncargo test -p widget\nset -eu\ncargo clippy -p widget\nset -ux\necho done\n",
	})
	lines := readLines(filepath.Join(root, "BUILD"))
	want := []string{"cargo test -p widget", "cargo clippy -p widget", "echo done"}
	if len(lines) != len(want) {
		t.Fatalf("expected %d lines, got %d: %v", len(want), len(lines), lines)
	}
	for i, w := range want {
		if lines[i] != w {
			t.Fatalf("line %d: got %q, want %q (full: %v)", i, lines[i], w, lines)
		}
	}
}

// TestReadLinesKeepsWindowsSetAssignment guards the narrowness of the
// filter: this repo's *_windows BUILD files legitimately use cmd's
// `set VAR=value` / `set "VAR=value"` forms (e.g. `set
// "RUSTDOCFLAGS=-D warnings" && cargo doc ...`), which must never be
// stripped just because they start with the word "set".
func TestReadLinesKeepsWindowsSetAssignment(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"BUILD_windows": "set \"RUSTDOCFLAGS=-D warnings\" && cargo doc -p widget --no-deps\n" +
			"set CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=rust-lld\n" +
			"set PYTHONPATH=src\n",
	})
	lines := readLines(filepath.Join(root, "BUILD_windows"))
	if len(lines) != 3 {
		t.Fatalf("expected all 3 assignment lines kept, got %d: %v", len(lines), lines)
	}
}

func TestIsPosixSetFlagsPreamble(t *testing.T) {
	cases := []struct {
		line string
		want bool
	}{
		{"set -e", true},
		{"set -eu", true},
		{"set -ux", true},
		{"set -Eu", false}, // uppercase flag: not one of this repo's two real forms, left alone rather than guessed at
		{"set", false},
		{"set -", false},
		{"set VAR=value", false},
		{"set \"VAR=value\"", false},
		{"set -eu extra", false},
		{"setenv -e", false},
	}
	for _, c := range cases {
		if got := isPosixSetFlagsPreamble(c.line); got != c.want {
			t.Errorf("isPosixSetFlagsPreamble(%q) = %v, want %v", c.line, got, c.want)
		}
	}
}

// ---------------------------------------------------------------------------
// Tests for parseExtraToolchains
// ---------------------------------------------------------------------------

func TestParseExtraToolchainsFindsDirective(t *testing.T) {
	content := "# needs-toolchain: java\ncargo test\n"
	got := parseExtraToolchains(content)
	if len(got) != 1 || got[0] != "java" {
		t.Fatalf("expected [java], got %v", got)
	}
}

func TestParseExtraToolchainsIgnoresOrdinaryComments(t *testing.T) {
	content := "# this is a normal comment\ncargo test\n"
	got := parseExtraToolchains(content)
	if got != nil {
		t.Fatalf("expected nil, got %v", got)
	}
}

func TestParseExtraToolchainsMultipleDirectiveLines(t *testing.T) {
	content := "# needs-toolchain: java\n# needs-toolchain: kotlin\ncargo test\n"
	got := parseExtraToolchains(content)
	if len(got) != 2 || got[0] != "java" || got[1] != "kotlin" {
		t.Fatalf("expected [java kotlin] in file order, got %v", got)
	}
}

func TestParseExtraToolchainsDeduplicates(t *testing.T) {
	content := "# needs-toolchain: java\n# needs-toolchain: java\ncargo test\n"
	got := parseExtraToolchains(content)
	if len(got) != 1 || got[0] != "java" {
		t.Fatalf("expected deduplicated [java], got %v", got)
	}
}

func TestParseExtraToolchainsIgnoresBlankDirective(t *testing.T) {
	content := "# needs-toolchain:\ncargo test\n"
	got := parseExtraToolchains(content)
	if got != nil {
		t.Fatalf("expected nil for a blank directive, got %v", got)
	}
}

func TestParseExtraToolchainsNoDirective(t *testing.T) {
	got := parseExtraToolchains("cargo build\ncargo test\n")
	if got != nil {
		t.Fatalf("expected nil, got %v", got)
	}
}

func TestParseExtraToolchainsIgnoresUnknownAndMalformedDirectives(t *testing.T) {
	content := strings.Join([]string{
		"# needs-toolchain: zig",
		"# Needs-toolchain: java",
		"# needs-toolchain:python",
		"# needs-toolchain: java trailing",
		"# needs-toolchain: rust # trailing comment",
	}, "\n")
	if got := parseExtraToolchains(content); got != nil {
		t.Fatalf("expected unknown and malformed directives to be inert, got %v", got)
	}
}

func TestParseExtraToolchainsAcceptsAsciiWhitespaceAndCRLF(t *testing.T) {
	content := "  # needs-toolchain: python  \r\n\t# needs-toolchain:\tjava\t\r\n"
	got := parseExtraToolchains(content)
	if !slices.Equal(got, []string{"python", "java"}) {
		t.Fatalf("expected [python java], got %v", got)
	}
}

func TestParseExtraToolchainsStripsOnlyCRLFCarriageReturns(t *testing.T) {
	if got := parseExtraToolchains("# needs-toolchain: python\r\n"); !slices.Equal(got, []string{"python"}) {
		t.Fatalf("CRLF declaration = %v, want [python]", got)
	}
	for name, content := range map[string]string{
		"lone CR":                  "# needs-toolchain: ruby\r",
		"CR before trailing space": "# needs-toolchain: lua\r  ",
	} {
		t.Run(name, func(t *testing.T) {
			if got := parseExtraToolchains(content); got != nil {
				t.Fatalf("malformed declaration = %v, want inert", got)
			}
		})
	}
}

func TestParseExtraToolchainsFailsClosedAtResourceCeilings(t *testing.T) {
	for name, content := range map[string]string{
		"bytes": strings.Repeat("x", maxExtraToolchainBuildBytes+1),
		"lines": strings.Repeat("\n", maxExtraToolchainBuildLines),
	} {
		t.Run(name, func(t *testing.T) {
			if got := parseExtraToolchains(content); got != nil {
				t.Fatalf("expected oversized content to be inert, got %v", got)
			}
		})
	}
}

// TestDiscoverPackagesPopulatesExtraToolchains is the end-to-end proof: a
// real package directory with a "# needs-toolchain: java" BUILD comment,
// discovered via DiscoverPackages (not calling parseExtraToolchains
// directly), ends up with ExtraToolchains populated on its Package.
func TestDiscoverPackagesPopulatesExtraToolchains(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"packages/rust/java-to-semantic-ir/BUILD": "# needs-toolchain: java\ncargo test\n",
		"packages/rust/plain-crate/BUILD":         "cargo test\n",
	})
	packages := mustDiscoverPackages(t, root)

	var withJava, plain *Package
	for i := range packages {
		switch packages[i].Name {
		case "rust/java-to-semantic-ir":
			withJava = &packages[i]
		case "rust/plain-crate":
			plain = &packages[i]
		}
	}
	if withJava == nil {
		t.Fatal("expected to discover rust/java-to-semantic-ir")
	}
	if len(withJava.ExtraToolchains) != 1 || withJava.ExtraToolchains[0] != "java" {
		t.Fatalf("expected ExtraToolchains [java], got %v", withJava.ExtraToolchains)
	}
	if plain == nil {
		t.Fatal("expected to discover rust/plain-crate")
	}
	if len(plain.ExtraToolchains) != 0 {
		t.Fatalf("expected no ExtraToolchains for plain-crate, got %v", plain.ExtraToolchains)
	}
}

// ---------------------------------------------------------------------------
// Tests for inferLanguage
// ---------------------------------------------------------------------------

func TestInferLanguagePython(t *testing.T) {
	lang := inferLanguage("/repo/code/packages/python/logic-gates")
	if lang != "python" {
		t.Fatalf("expected python, got %s", lang)
	}
}

func TestInferLanguageRuby(t *testing.T) {
	lang := inferLanguage("/repo/code/packages/ruby/logic_gates")
	if lang != "ruby" {
		t.Fatalf("expected ruby, got %s", lang)
	}
}

func TestInferLanguageGo(t *testing.T) {
	lang := inferLanguage("/repo/code/packages/go/directed-graph")
	if lang != "go" {
		t.Fatalf("expected go, got %s", lang)
	}
}

func TestInferLanguageRust(t *testing.T) {
	lang := inferLanguage("/repo/code/packages/rust/logic-gates")
	if lang != "rust" {
		t.Fatalf("expected rust, got %s", lang)
	}
}

func TestInferLanguageTypescript(t *testing.T) {
	lang := inferLanguage("/repo/code/packages/typescript/logic-gates")
	if lang != "typescript" {
		t.Fatalf("expected typescript, got %s", lang)
	}
}

func TestInferLanguageDart(t *testing.T) {
	lang := inferLanguage("/repo/code/programs/dart/hello-world")
	if lang != "dart" {
		t.Fatalf("expected dart, got %s", lang)
	}
}

func TestInferLanguageHaskell(t *testing.T) {
	lang := inferLanguage("/repo/code/programs/haskell/build-tool")
	if lang != "haskell" {
		t.Fatalf("expected haskell, got %s", lang)
	}
}

func TestInferLanguageWasm(t *testing.T) {
	lang := inferLanguage("/repo/code/packages/wasm/graph")
	if lang != "wasm" {
		t.Fatalf("expected wasm, got %s", lang)
	}
}

func TestInferLanguageCSharp(t *testing.T) {
	lang := inferLanguage("/repo/code/packages/csharp/graph")
	if lang != "csharp" {
		t.Fatalf("expected csharp, got %s", lang)
	}
}

func TestInferLanguageFSharp(t *testing.T) {
	lang := inferLanguage("/repo/code/packages/fsharp/graph")
	if lang != "fsharp" {
		t.Fatalf("expected fsharp, got %s", lang)
	}
}

func TestInferLanguageC(t *testing.T) {
	lang := inferLanguage("/repo/code/packages/c/ringbuf")
	if lang != "c" {
		t.Fatalf("expected c, got %s", lang)
	}
}

func TestInferLanguageCpp(t *testing.T) {
	lang := inferLanguage("/repo/code/packages/cpp/conduit")
	if lang != "cpp" {
		t.Fatalf("expected cpp, got %s", lang)
	}
}

// The single-letter "c" language must match only a literal `c/` directory. It
// must never fire inside "csharp" or "cpp" path components, and "cpp" must never
// fire inside "csharp". These guard against the exact-match regressing to a
// substring match.
func TestInferLanguageCDoesNotCollide(t *testing.T) {
	cases := map[string]string{
		"/repo/code/packages/csharp/graph": "csharp",
		"/repo/code/packages/cpp/conduit":  "cpp",
		"/repo/code/programs/c/hello":      "c",
	}
	for path, want := range cases {
		if got := inferLanguage(path); got != want {
			t.Fatalf("inferLanguage(%q) = %q, want %q", path, got, want)
		}
	}
}

func TestInferLanguageUnknown(t *testing.T) {
	lang := inferLanguage("/repo/code/packages/zig/something")
	if lang != "unknown" {
		t.Fatalf("expected unknown, got %s", lang)
	}
}

// ---------------------------------------------------------------------------
// Tests for inferPackageName
// ---------------------------------------------------------------------------

func TestInferPackageName(t *testing.T) {
	name := inferPackageName("/repo/code/packages/python/logic-gates", "python")
	if name != "python/logic-gates" {
		t.Fatalf("expected python/logic-gates, got %s", name)
	}
}

func TestInferPackageNameProgram(t *testing.T) {
	name := inferPackageName("/repo/code/programs/go/grammar-tools", "go")
	if name != "go/programs/grammar-tools" {
		t.Fatalf("expected go/programs/grammar-tools, got %s", name)
	}
}

// ---------------------------------------------------------------------------
// Tests for getBuildFile / GetBuildFileForPlatform
// ---------------------------------------------------------------------------

func TestGetBuildFileGeneric(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"BUILD": "echo build",
	})
	got := GetBuildFileForPlatform(root, "darwin")
	if got != filepath.Join(root, "BUILD") {
		t.Fatalf("expected BUILD, got %s", got)
	}
}

func TestGetBuildFileMacPreferred(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"BUILD":     "echo generic",
		"BUILD_mac": "echo mac",
	})
	got := GetBuildFileForPlatform(root, "darwin")
	if filepath.Base(got) != "BUILD_mac" {
		t.Fatalf("expected BUILD_mac, got %s", got)
	}
}

func TestGetBuildFileLinuxPreferred(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"BUILD":       "echo generic",
		"BUILD_linux": "echo linux",
	})
	got := GetBuildFileForPlatform(root, "linux")
	if filepath.Base(got) != "BUILD_linux" {
		t.Fatalf("expected BUILD_linux, got %s", got)
	}
}

func TestGetBuildFileNone(t *testing.T) {
	root := t.TempDir()
	got := GetBuildFileForPlatform(root, "darwin")
	if got != "" {
		t.Fatalf("expected empty string, got %s", got)
	}
}

func TestGetBuildFileMacNotOnLinux(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"BUILD":     "echo generic",
		"BUILD_mac": "echo mac",
	})
	got := GetBuildFileForPlatform(root, "linux")
	// On linux, BUILD_mac should not be preferred — should fall back to BUILD.
	if filepath.Base(got) != "BUILD" {
		t.Fatalf("expected BUILD on linux, got %s", got)
	}
}

// ---------------------------------------------------------------------------
// Tests for BUILD_windows support
// ---------------------------------------------------------------------------

func TestGetBuildFileWindowsPreferred(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"BUILD":         "echo generic",
		"BUILD_windows": "echo windows",
	})
	got := GetBuildFileForPlatform(root, "windows")
	if filepath.Base(got) != "BUILD_windows" {
		t.Fatalf("expected BUILD_windows, got %s", got)
	}
}

func TestScalarAffineProgramUsesItsWindowsBuildOverride(t *testing.T) {
	workingDirectory, err := os.Getwd()
	if err != nil {
		t.Fatal(err)
	}
	repositoryRoot := workingDirectory
	for range 6 {
		repositoryRoot = filepath.Dir(repositoryRoot)
	}
	packageDirectory := filepath.Join(
		repositoryRoot, "code", "programs", "python", "scalar-affine-vm-experiment",
	)
	got := GetBuildFileForPlatform(packageDirectory, "windows")
	if filepath.Base(got) != "BUILD_windows" {
		t.Fatalf("Windows discovery selected %q for scalar-affine-vm-experiment; want its BUILD_windows override", got)
	}
}

func TestGetBuildFileWindowsFallback(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"BUILD": "echo generic",
	})
	got := GetBuildFileForPlatform(root, "windows")
	if filepath.Base(got) != "BUILD" {
		t.Fatalf("expected BUILD on windows fallback, got %s", got)
	}
}

func TestGetBuildFileWindowsNotOnMac(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"BUILD":         "echo generic",
		"BUILD_windows": "echo windows",
	})
	got := GetBuildFileForPlatform(root, "darwin")
	// On macOS, BUILD_windows should not be used — fall back to BUILD.
	if filepath.Base(got) != "BUILD" {
		t.Fatalf("expected BUILD on darwin, got %s", got)
	}
}

// ---------------------------------------------------------------------------
// Tests for BUILD_mac_and_linux support
// ---------------------------------------------------------------------------

func TestGetBuildFileMacAndLinuxOnMac(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"BUILD":               "echo generic",
		"BUILD_mac_and_linux": "echo unix",
	})
	got := GetBuildFileForPlatform(root, "darwin")
	if filepath.Base(got) != "BUILD_mac_and_linux" {
		t.Fatalf("expected BUILD_mac_and_linux on darwin, got %s", got)
	}
}

func TestGetBuildFileMacAndLinuxOnLinux(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"BUILD":               "echo generic",
		"BUILD_mac_and_linux": "echo unix",
	})
	got := GetBuildFileForPlatform(root, "linux")
	if filepath.Base(got) != "BUILD_mac_and_linux" {
		t.Fatalf("expected BUILD_mac_and_linux on linux, got %s", got)
	}
}

func TestGetBuildFileMacAndLinuxNotOnWindows(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"BUILD":               "echo generic",
		"BUILD_mac_and_linux": "echo unix",
	})
	got := GetBuildFileForPlatform(root, "windows")
	// On Windows, BUILD_mac_and_linux should not be used — fall back to BUILD.
	if filepath.Base(got) != "BUILD" {
		t.Fatalf("expected BUILD on windows, got %s", got)
	}
}

func TestGetBuildFileMacOverridesMacAndLinux(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"BUILD":               "echo generic",
		"BUILD_mac":           "echo mac",
		"BUILD_mac_and_linux": "echo unix",
	})
	got := GetBuildFileForPlatform(root, "darwin")
	// BUILD_mac is more specific than BUILD_mac_and_linux.
	if filepath.Base(got) != "BUILD_mac" {
		t.Fatalf("expected BUILD_mac (most specific), got %s", got)
	}
}

// ---------------------------------------------------------------------------
// Tests for DiscoverPackages (recursive BUILD file discovery)
// ---------------------------------------------------------------------------

func TestDiscoverSimplePackage(t *testing.T) {
	// A minimal fixture: nested directories with a BUILD file at the leaf.
	root := makeFixture(t, map[string]string{
		"packages/python/pkg-a/BUILD":          "echo build\n",
		"packages/python/pkg-a/pyproject.toml": "[project]\nname = \"coding-adventures-pkg-a\"\n",
		"packages/python/pkg-a/src/main.py":    "print('hello')\n",
	})

	packages := mustDiscoverPackages(t, root)
	if len(packages) != 1 {
		t.Fatalf("expected 1 package, got %d", len(packages))
	}

	pkg := packages[0]
	if pkg.Name != "python/pkg-a" {
		t.Errorf("expected name python/pkg-a, got %s", pkg.Name)
	}
	if pkg.Language != "python" {
		t.Errorf("expected language python, got %s", pkg.Language)
	}
	if len(pkg.BuildCommands) != 1 || pkg.BuildCommands[0] != "echo build" {
		t.Errorf("unexpected build commands: %v", pkg.BuildCommands)
	}
}

func TestDiscoverMultiplePackages(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"packages/python/pkg-a/BUILD": "echo a",
		"packages/python/pkg-b/BUILD": "echo b",
	})

	packages := mustDiscoverPackages(t, root)
	if len(packages) != 2 {
		t.Fatalf("expected 2 packages, got %d", len(packages))
	}
	// Should be sorted by name.
	if packages[0].Name != "python/pkg-a" {
		t.Errorf("expected python/pkg-a first, got %s", packages[0].Name)
	}
	if packages[1].Name != "python/pkg-b" {
		t.Errorf("expected python/pkg-b second, got %s", packages[1].Name)
	}
}

func TestDiscoverEmptyDirectory(t *testing.T) {
	root := t.TempDir()
	packages := mustDiscoverPackages(t, root)
	if len(packages) != 0 {
		t.Fatalf("expected 0 packages, got %d", len(packages))
	}
}

func TestDiscoverNoBUILD(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"subdir/nothing": "just a file",
	})
	packages := mustDiscoverPackages(t, root)
	if len(packages) != 0 {
		t.Fatalf("expected 0 packages, got %d", len(packages))
	}
}

func TestDiscoverDiamondStructure(t *testing.T) {
	// Four packages at the same level — the diamond dependency shape.
	root := makeFixture(t, map[string]string{
		"packages/python/pkg-a/BUILD":       "echo a",
		"packages/python/pkg-a/src/main.py": "pass",
		"packages/python/pkg-b/BUILD":       "echo b",
		"packages/python/pkg-b/src/main.py": "pass",
		"packages/python/pkg-c/BUILD":       "echo c",
		"packages/python/pkg-c/src/main.py": "pass",
		"packages/python/pkg-d/BUILD":       "echo d",
		"packages/python/pkg-d/src/main.py": "pass",
	})

	packages := mustDiscoverPackages(t, root)
	if len(packages) != 4 {
		t.Fatalf("expected 4 packages, got %d", len(packages))
	}

	// All should be python language.
	for _, pkg := range packages {
		if pkg.Language != "python" {
			t.Errorf("expected python for %s, got %s", pkg.Name, pkg.Language)
		}
	}
}

func TestDiscoverMultiLanguage(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"packages/python/lib-py/BUILD": "echo py",
		"packages/ruby/lib-rb/BUILD":   "echo rb",
		"packages/go/lib-go/BUILD":     "echo go",
		"packages/rust/lib-rs/BUILD":   "echo rs",
		"packages/dart/lib-dart/BUILD": "echo dart",
		"programs/python/app/BUILD":    "echo app",
	})

	packages := mustDiscoverPackages(t, root)
	if len(packages) != 6 {
		t.Fatalf("expected 6 packages, got %d", len(packages))
	}

	langs := make(map[string]int)
	for _, pkg := range packages {
		langs[pkg.Language]++
	}
	if langs["python"] != 2 || langs["ruby"] != 1 || langs["go"] != 1 || langs["rust"] != 1 || langs["dart"] != 1 {
		t.Errorf("unexpected language distribution: %v", langs)
	}
}

func TestDiscoverBUILDStopsRecursion(t *testing.T) {
	// If a directory has a BUILD file, we don't look inside it for sub-packages.
	root := makeFixture(t, map[string]string{
		"pkg-a/BUILD":     "echo top",
		"pkg-a/sub/BUILD": "echo sub",
	})

	packages := mustDiscoverPackages(t, root)
	if len(packages) != 1 {
		t.Fatalf("expected 1 package (BUILD stops recursion), got %d", len(packages))
	}
	if packages[0].Name != "unknown/pkg-a" {
		t.Errorf("expected unknown/pkg-a, got %s", packages[0].Name)
	}
}

func TestDiscoverSkipsSkipListDirs(t *testing.T) {
	// Directories in the skip list should be completely ignored, even if
	// they contain BUILD files.
	root := makeFixture(t, map[string]string{
		"packages/python/pkg-a/BUILD":              "echo a",
		"packages/python/pkg-a/.venv/BUILD":        "echo venv",
		"packages/python/pkg-a/node_modules/BUILD": "echo node",
		".git/hooks/BUILD":                         "echo git",
		"packages/python/pkg-b/BUILD":              "echo b",
		"packages/python/pkg-b/__pycache__/BUILD":  "echo pycache",
	})

	packages := mustDiscoverPackages(t, root)
	// Should only find pkg-a and pkg-b (BUILD stops recursion at pkg level,
	// so .venv and node_modules inside pkg-a are irrelevant). .git at root
	// is skipped.
	if len(packages) != 2 {
		t.Fatalf("expected 2 packages, got %d: %v", len(packages), packages)
	}
}

func TestDiscoverSkipsTargetDir(t *testing.T) {
	// The "target" directory (Rust build output) should be skipped.
	root := makeFixture(t, map[string]string{
		"packages/rust/lib-rs/BUILD":              "echo rs",
		"packages/rust/lib-rs/target/debug/BUILD": "echo target",
	})

	packages := mustDiscoverPackages(t, root)
	// BUILD at lib-rs stops recursion, so target is not reached anyway.
	// But verify the package is found.
	if len(packages) != 1 {
		t.Fatalf("expected 1 package, got %d", len(packages))
	}
	if packages[0].Language != "rust" {
		t.Errorf("expected rust, got %s", packages[0].Language)
	}
}

func TestDiscoverSkipsRootLevelSkipDirs(t *testing.T) {
	// Skip-list directories at the root level should be ignored.
	root := makeFixture(t, map[string]string{
		"packages/python/pkg-a/BUILD":  "echo a",
		".claude/worktrees/test/BUILD": "echo claude",
		"vendor/some-dep/BUILD":        "echo vendor",
	})

	packages := mustDiscoverPackages(t, root)
	if len(packages) != 1 {
		t.Fatalf("expected 1 package, got %d: %v", len(packages), packages)
	}
	if packages[0].Name != "python/pkg-a" {
		t.Errorf("expected python/pkg-a, got %s", packages[0].Name)
	}
}

func TestDiscoverSkipsSpecificationFixtureTrees(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"packages/python/pkg-a/BUILD":                     "echo a",
		"specs/fixtures/scaffold-generator/library/BUILD": "opam exec -- dune build",
		"specs/fixtures/scaffold-generator/program/BUILD": "opam exec -- dune build",
	})

	packages := mustDiscoverPackages(t, root)
	if len(packages) != 1 {
		t.Fatalf("expected only the real package, got %d: %v", len(packages), packages)
	}
	if packages[0].Name != "python/pkg-a" {
		t.Errorf("expected python/pkg-a, got %s", packages[0].Name)
	}
}

func TestDiscoverOCamlPackagesAndProgramsButNotFixtures(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"packages/ocaml/graph/BUILD":                    "opam exec -- dune build\n",
		"programs/ocaml/graph-cli/BUILD":                "opam exec -- dune build\n",
		"specs/fixtures/scaffold-generator/ocaml/BUILD": "opam exec -- dune build\n",
		"packages/ocaml/generated/_build/decoy/BUILD":   "echo generated\n",
	})

	packages := mustDiscoverPackages(t, root)
	if len(packages) != 2 {
		t.Fatalf("expected package and program only, got %d: %#v", len(packages), packages)
	}
	if packages[0].Name != "ocaml/graph" || packages[0].Language != "ocaml" {
		t.Fatalf("unexpected OCaml package identity: %#v", packages[0])
	}
	if packages[1].Name != "ocaml/programs/graph-cli" || packages[1].Language != "ocaml" {
		t.Fatalf("unexpected OCaml program identity: %#v", packages[1])
	}
}

func TestDiscoverSkipsToolsReceiptProjections(t *testing.T) {
	// CI stages BLE waiter receipts (full source projections of the repo)
	// under .tools/receipts/... while the build is still running. Discovery
	// must not descend there: the projected package copies normalize to
	// the same identities as the real packages, which surfaces as
	// DUPLICATE_PACKAGE_IDENTITY in any test that re-discovers mid-build.
	root := makeFixture(t, map[string]string{
		"code/packages/rust/pkg-a/BUILD":                                                       "echo a\n",
		".tools/receipts/ctl/run-1/git-input-source/code/packages/rust/pkg-a/BUILD":            "echo a\n",
		".tools/receipts/ctl/run-1/source-projections/baseline/code/packages/rust/pkg-a/BUILD": "echo a\n",
		".tools/receipts/ctl/run-1/source-projections/mutant/code/packages/rust/pkg-a/BUILD":   "echo a\n",
	})

	packages := mustDiscoverPackages(t, root)
	if len(packages) != 1 {
		t.Fatalf("expected 1 package, got %d: %#v", len(packages), packages)
	}
	want := filepath.Join(root, "code", "packages", "rust", "pkg-a")
	if packages[0].Path != want {
		t.Errorf("expected package path %s, got %s", want, packages[0].Path)
	}
}

// A Kiln plugin unit sits outside code/packages and code/programs. Left
// "unknown" it cannot be hashed (HASH_PACKAGE_FAILED) and gets no go.mod
// dependency edges, so both its language and its name are pinned here.
func TestKilnPluginUnitIsAGoPackage(t *testing.T) {
	for _, test := range []struct{ path, language, name string }{
		{"/repo/code/kiln/plugins/npm", "go", "go/kiln-plugins/npm"},
		{"/repo/code/kiln/plugins/npm/nested", "unknown", "unknown/nested"},
		{"/repo/code/kiln/plugins", "unknown", "unknown/plugins"},
		{"/repo/code/kiln/rules/npm", "unknown", "unknown/npm"},
		{"/repo/kiln/plugins/npm", "unknown", "unknown/npm"},
	} {
		language := inferLanguage(test.path)
		if name := inferPackageName(test.path, language); language != test.language || name != test.name {
			t.Errorf("%s: got (%q, %q), want (%q, %q)", test.path, language, name, test.language, test.name)
		}
	}
}
