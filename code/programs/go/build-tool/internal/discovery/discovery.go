// Package discovery walks a monorepo directory tree to discover packages.
//
// # How package discovery works
//
// A monorepo can contain hundreds of packages across multiple languages. The
// build system discovers them by recursively walking the directory tree and
// looking for BUILD files. Any directory containing a BUILD file is a package.
//
// The walk is recursive. Starting from the root:
//
//  1. If the current directory's name is in the skip list, ignore it entirely.
//  2. If the current directory has a BUILD file, it is a package. Register it
//     and stop — we don't recurse into packages.
//  3. Otherwise, list all subdirectories and recurse into each one.
//
// This is the same approach used by Bazel, Buck, and Pants. No configuration
// files are needed to route the walk — the presence of a BUILD file is
// sufficient to identify a package.
//
// # Skip list
//
// Certain directories are known to never contain packages: .git, .venv,
// node_modules, __pycache__, etc. The skip list prevents the walker from
// descending into these directories, keeping discovery fast even in large
// repos with deep dependency trees.
//
// # Platform-specific BUILD files
//
// Platform-specific BUILD files override the generic BUILD file. The priority
// is: BUILD_mac (macOS), BUILD_linux (Linux), BUILD_windows (Windows), then
// BUILD_mac_and_linux (shared macOS/Linux), then BUILD (all platforms). This
// allows platform-specific build commands (e.g., different venv paths on
// Windows, or skipping tools that don't support certain platforms).
//
// # Language inference
//
// We infer a package's language only from the exact bucket immediately below a
// "packages" or "programs" boundary. Programs retain a "programs" identity
// segment, for example "go/programs/build-tool".
package discovery

import (
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"sort"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/buildfile"
)

// Package represents a discovered package in the monorepo. Each package has
// a qualified name (like "python/logic-gates"), an absolute path on disk,
// a list of build commands from its BUILD file, and an inferred language.
//
// Packages can use either shell BUILD files (traditional) or Starlark BUILD
// files (declarative). The IsStarlark flag indicates which format was found.
// For Starlark BUILD files, the build tool evaluates them to extract targets
// with explicit srcs and deps, populating DeclaredSrcs and DeclaredDeps.
type Package struct {
	Name            string   // Qualified name, e.g. "python/logic-gates"
	Path            string   // Absolute path to the package directory
	BuildCommands   []string // Lines from the BUILD file (commands to execute)
	Language        string   // Canonical package/program bucket, or "unknown"
	BuildContent    string   // Raw BUILD file content (used for Starlark detection)
	BuildFile       string   // The file BuildContent was read from; Starlark evaluation reads this one
	IsStarlark      bool     // Whether this BUILD file is Starlark (vs shell)
	EvalError       string   // Why the Starlark BUILD gave nothing to run; a package with one never runs
	DeclaredSrcs    []string // Explicit source files from Starlark srcs field
	DeclaredDeps    []string // Explicit deps from Starlark deps field
	ExtraToolchains []string // CI toolchains this package needs beyond its own
	// inferred Language (see parseExtraToolchains) — e.g. a Rust crate
	// under packages/rust/** whose own tests shell out to a `java`/`javac`
	// process needs the Java CI toolchain even though its own bucket
	// language is "rust".
	Root string // Directory BUILD files are confined to; "" means Path
}

// ReadBuildFile reads one of the package's BUILD files through the shared,
// confined and bounded reader.
func (p Package) ReadBuildFile(path string) ([]byte, error) {
	root := p.Root
	if root == "" {
		root = p.Path
	}
	return buildfile.ReadPath(root, path)
}

// BuildFileError reports a BUILD file that could not be read. Path is the
// stable repository-relative identity.
type BuildFileError struct {
	Path string
	Err  error
}

func (e *BuildFileError) Error() string {
	return "reading BUILD file " + e.Path + ": " + e.Err.Error()
}

func (e *BuildFileError) Unwrap() error { return e.Err }

// DuplicatePackageIdentityError reports two or more package directories that
// normalize to one graph identity. Paths are stable repository-relative
// identities so diagnostics never disclose the checkout root.
type DuplicatePackageIdentityError struct {
	Code    string
	Package string
	Paths   []string
}

func (e *DuplicatePackageIdentityError) Error() string {
	return fmt.Sprintf("%s: package=%s paths=%s", e.Code, e.Package, strings.Join(e.Paths, ","))
}

// knownLanguages is the canonical discovery registry. The package-parity
// denominator is defined separately; dotnet remains a shared host bucket.
var knownLanguages = map[string]bool{
	"csharp": true, "dart": true, "elixir": true, "fsharp": true,
	"go": true, "haskell": true, "java": true, "kotlin": true,
	"lua": true, "perl": true, "python": true, "ruby": true,
	"rust": true, "swift": true, "typescript": true,
	"c": true, "cpp": true, "ocaml": true,
	"wasm": true, "mosaic": true, "twig": true, "starlark": true,
	"dotnet": true,
	// ADJ rulebook packages (code/specs/ADJ-PACKAGES.md): data only, nested
	// two or more directories below packages/adj.
	"adj": true,
}

// skipDirs is the set of directory names that should never be traversed
// during package discovery. These are known to contain non-source files
// (caches, dependencies, build artifacts) that would waste time to scan
// and could never contain valid packages.
var skipDirs = map[string]bool{
	".git":          true,
	".hg":           true,
	".svn":          true,
	".venv":         true,
	".tox":          true,
	".mypy_cache":   true,
	".pytest_cache": true,
	".ruff_cache":   true,
	"__pycache__":   true,
	"node_modules":  true,
	"vendor":        true,
	"dist":          true,
	"dist-newstyle": true, // Cabal build output and dependency workspaces
	"_build":        true, // Dune build output and dependency workspaces
	"build":         true,
	"target":        true,
	".claude":       true,
	"specs":         true, // Specification and golden fixture trees are never buildable packages
	"Pods":          true,
	".dart_tool":    true,
	".build":        true, // Swift Package Manager build artefacts and dependency checkouts
	".gradle":       true, // Gradle build cache and wrapper metadata
	"gradle-build":  true, // Gradle output dir (renamed from "build" to avoid BUILD file conflict)
	".tools":        true, // CI receipt staging: BVMS-58 write-control runs materialize full source projections here mid-build, and the projected package copies surface as duplicate identities
}

// IsSkippedDirectory reports whether discovery never enters a directory of
// this name, so that a check can refuse a package hidden inside one.
func IsSkippedDirectory(name string) bool {
	return skipDirs[name]
}

// readLines reads a file and returns non-blank, non-comment,
// non-POSIX-strict-mode-preamble lines.
//
// Blank lines and lines starting with '#' are stripped out. Leading and
// trailing whitespace is removed from each line. If the file does not
// exist, an empty slice is returned (not an error — a missing file
// simply means "nothing to see here").
//
// A bare `set -e`/`set -eu`/`set -u`-style line (POSIX shell strict-mode
// preamble, written by a BUILD script's `#!/bin/sh` author to fail fast) is
// also stripped. The executor already runs every BuildCommands entry as its
// own separate process and checks its exit code before starting the next
// one (see executor.go's runCommands doc comment), so this directive has
// never actually changed execution behavior here — each line was already a
// fresh shell that `set -e` could not reach across. On Windows, though,
// where BuildCommands run under `cmd /C` rather than a POSIX shell, `set`
// is cmd's own builtin for defining an environment variable: `set -eu` with
// no `=` reads as "print the value of a variable named -eu", which cmd
// reports as an error and fails the whole package build. Dropping these
// inert lines here — once, for every platform — is safe (they did nothing
// on Unix) and fixes Windows without editing the 20+ BUILD files that carry
// this leftover convention.
func readLines(path string) []string {
	data, err := buildfile.ReadPath(filepath.Dir(path), path)
	if err != nil {
		return nil
	}
	return ParseLines(data)
}

// ParseLines returns the command lines of a BUILD file's content.
func ParseLines(data []byte) []string {
	var lines []string
	for _, line := range strings.Split(string(data), "\n") {
		trimmed := strings.TrimSpace(line)
		if trimmed != "" && !strings.HasPrefix(trimmed, "#") && !isPosixSetFlagsPreamble(trimmed) {
			lines = append(lines, trimmed)
		}
	}
	return lines
}

// isPosixSetFlagsPreamble reports whether line is a bare `set` invocation
// carrying only short shell flags (`set -e`, `set -eu`, `set -ux`, ...) —
// POSIX strict-mode preamble, never a variable assignment. It is
// deliberately narrow: any line containing '=' (cmd.exe's `set VAR=value`
// or `set "VAR=value"`, used throughout this repo's *_windows BUILD files)
// or naming anything other than a single-dash flag cluster is left alone.
func isPosixSetFlagsPreamble(line string) bool {
	fields := strings.Fields(line)
	if len(fields) != 2 || fields[0] != "set" {
		return false
	}
	flags := fields[1]
	if len(flags) < 2 || flags[0] != '-' {
		return false
	}
	for _, r := range flags[1:] {
		if r < 'a' || r > 'z' {
			return false
		}
	}
	return true
}

// extraToolchainDirectivePrefix is the BUILD-file comment convention a
// package uses to declare it needs a CI toolchain beyond the one its own
// path-bucket Language infers. A shell BUILD file has no declarative
// section (see readLines above — every "#"-prefixed line is dropped before
// execution), so this is a bare comment line, inert to the shell that runs
// BUILD/BUILD_windows and cheap for this discovery pass to scan alongside
// the Starlark-detection read it already does.
//
// Example: a Rust crate under packages/rust/java-to-semantic-ir whose own
// tests shell out to `javac`/`java` adds this line to its BUILD file so CI
// sets up a JDK even though the crate's own bucket language is "rust":
//
//	# needs-toolchain: java
const extraToolchainDirectivePrefix = "# needs-toolchain:"

const (
	maxExtraToolchainBuildBytes = 65_536
	maxExtraToolchainBuildLines = 4_096
)

var canonicalToolchains = []string{
	"python", "ruby", "go", "typescript", "rust", "elixir", "lua", "perl",
	"swift", "dart", "java", "kotlin", "haskell", "ocaml", "dotnet", "cpp",
}

var canonicalToolchainSet = func() map[string]bool {
	result := make(map[string]bool, len(canonicalToolchains))
	for _, toolchain := range canonicalToolchains {
		result[toolchain] = true
	}
	return result
}()

// CanonicalToolchains returns the stable CI toolchain registry. Returning a
// copy prevents callers from mutating the parser's validation authority.
func CanonicalToolchains() []string {
	return append([]string(nil), canonicalToolchains...)
}

// parseExtraToolchains scans raw BUILD file content for
// "# needs-toolchain: <name>" comment lines and returns the declared
// canonical toolchain names, in file order, deduplicated. Only ASCII space and
// tab are grammar whitespace; CR is stripped only when it immediately precedes
// an LF terminator. A final lone CR or CR before trailing whitespace remains
// content and therefore makes the declaration inert.
// Unknown, empty, malformed, and over-limit declarations fail closed as inert
// comments.
func parseExtraToolchains(rawContent string) []string {
	if len(rawContent) > maxExtraToolchainBuildBytes || strings.Count(rawContent, "\n") >= maxExtraToolchainBuildLines {
		return nil
	}
	var toolchains []string
	seen := make(map[string]bool)
	lines := strings.Split(rawContent, "\n")
	for index, line := range lines {
		if index < len(lines)-1 && strings.HasSuffix(line, "\r") {
			line = strings.TrimSuffix(line, "\r")
		}
		trimmed := strings.TrimLeft(line, " \t")
		trimmed = strings.TrimRight(trimmed, " \t")
		if !strings.HasPrefix(trimmed, extraToolchainDirectivePrefix) {
			continue
		}
		suffix := strings.TrimPrefix(trimmed, extraToolchainDirectivePrefix)
		if suffix == "" || (suffix[0] != ' ' && suffix[0] != '\t') {
			continue
		}
		name := strings.Trim(suffix, " \t")
		if !canonicalToolchainSet[name] || seen[name] {
			continue
		}
		seen[name] = true
		toolchains = append(toolchains, name)
	}
	return toolchains
}

// ExtraToolchainsForSnapshot selects the same platform BUILD front as package
// discovery and parses it entirely from a caller-supplied in-memory snapshot.
// It is the process-free conformance entrypoint: no checkout, process,
// environment, or network is consulted.
func ExtraToolchainsForSnapshot(buildFiles map[string]string, goos string) []string {
	for _, filename := range buildFileCandidatesForPlatform(goos) {
		if content, ok := buildFiles[filename]; ok {
			return parseExtraToolchains(content)
		}
	}
	return nil
}

// packageBoundary returns the final packages/programs boundary in path. The
// final boundary is authoritative so nested temporary fixture roots retain
// their own identity rather than borrowing a bucket from a host checkout.
func packageBoundary(path string) (kind, bucket string, ok bool) {
	parts := strings.Split(filepath.ToSlash(path), "/")
	for index := 0; index+1 < len(parts); index++ {
		if parts[index] == "packages" || parts[index] == "programs" {
			kind = parts[index]
			bucket = parts[index+1]
			ok = true
		}
	}
	return kind, bucket, ok
}

// kilnPluginName recognises a Kiln plugin unit (KILN17 section 6.1), the one
// Go package layout that lives outside code/packages and code/programs:
//
//	code/kiln/plugins/npm          → "npm", true
//	code/kiln/plugins/npm/nested   → "",    false (not the unit's own directory)
//	code/kiln/rules/npm            → "",    false
//
// Only the path's last four components are considered, so the directory must
// be exactly one level below code/kiln/plugins. Plugins are Go packages
// compiled into Kiln (section 7.1), which is why no language bucket appears in
// the path.
func kilnPluginName(path string) (string, bool) {
	parts := strings.Split(filepath.ToSlash(path), "/")
	n := len(parts)
	if n < 4 || parts[n-4] != "code" || parts[n-3] != "kiln" || parts[n-2] != "plugins" || parts[n-1] == "" {
		return "", false
	}
	return parts[n-1], true
}

// pathBelowBoundary returns the slash-separated path below the final
// packages/<bucket> (or programs/<bucket>) boundary, or "" when the path is the
// bucket directory itself.
func pathBelowBoundary(path string) string {
	parts := strings.Split(filepath.ToSlash(path), "/")
	for index := len(parts) - 2; index >= 0; index-- {
		if parts[index] == "packages" || parts[index] == "programs" {
			return strings.Join(parts[index+2:], "/")
		}
	}
	return ""
}

// inferLanguage accepts only canonical exact boundary buckets, plus the Kiln
// plugin layout above. A canonical word elsewhere in the path cannot change an
// unknown bucket.
func inferLanguage(path string) string {
	if _, ok := kilnPluginName(path); ok {
		return "go"
	}
	_, bucket, ok := packageBoundary(path)
	if ok && knownLanguages[bucket] {
		return bucket
	}
	return "unknown"
}

// inferPackageName builds a qualified package name from the language and
// directory path.
//
// For packages (under code/packages/):
//
//	"python/logic-gates"
//
// For programs (under code/programs/), a "programs/" infix is included so
// that programs and packages with the same directory basename (e.g.,
// code/packages/go/grammar-tools and code/programs/go/grammar-tools) receive
// distinct names and do not create a self-loop in the dependency graph:
//
//	"go/programs/grammar-tools"
//
// Kiln plugin units get their own infix for the same reason: a pack called
// "npm" must not collide with a package code/packages/go/npm.
//
//	"go/kiln-plugins/npm"
//
// ADJ rulebook packages are the one bucket named by their WHOLE path below
// code/packages/adj, not by the basename, because the namespace directory is
// part of the package name (ADJ-PACKAGES §7):
//
//	code/packages/adj/facts/physics    -> "adj/facts/physics"
//	code/packages/adj/formulas/physics -> "adj/formulas/physics"
//
// With basenames both would be "adj/physics" and discovery would stop with
// DUPLICATE_PACKAGE_IDENTITY.
func inferPackageName(path, language string) string {
	if name, ok := kilnPluginName(path); ok {
		return language + "/kiln-plugins/" + name
	}
	kind, _, _ := packageBoundary(path)
	if language == "adj" && kind == "packages" {
		if below := pathBelowBoundary(path); below != "" {
			return language + "/" + below
		}
	}
	if kind == "programs" {
		return language + "/programs/" + filepath.Base(path)
	}
	return language + "/" + filepath.Base(path)
}

func repositoryPackagePath(root, packagePath string) string {
	parts := strings.Split(filepath.ToSlash(packagePath), "/")
	canonicalStart := -1
	for index := 0; index+1 < len(parts); index++ {
		if parts[index] == "code" && (parts[index+1] == "packages" || parts[index+1] == "programs") {
			canonicalStart = index
		}
	}
	if canonicalStart >= 0 {
		return strings.Join(parts[canonicalStart:], "/")
	}

	relative, err := filepath.Rel(root, packagePath)
	if err == nil && relative != "." && relative != "" && relative != ".." && !strings.HasPrefix(relative, ".."+string(filepath.Separator)) {
		return filepath.ToSlash(relative)
	}
	return filepath.Base(packagePath)
}

// getBuildFile returns the path to the appropriate BUILD file for the current
// platform, or an empty string if none exists.
//
// Priority (most specific wins):
//  1. Platform-specific: BUILD_mac (macOS), BUILD_linux (Linux), BUILD_windows (Windows)
//  2. Shared: BUILD_mac_and_linux (macOS or Linux — for Unix-like systems)
//  3. Generic: BUILD (all platforms)
//  4. "" if no BUILD file exists
//
// This layering lets packages provide Windows-specific build commands via
// BUILD_windows while sharing a single BUILD_mac_and_linux for the common
// Unix case, falling back to BUILD when no platform differences exist.
func getBuildFile(directory string) string {
	return GetBuildFileForPlatform(directory, runtime.GOOS)
}

// GetBuildFileForPlatform is like getBuildFile but accepts an explicit OS name.
// This is useful for testing platform-specific behavior without running on
// that platform. The goos parameter should be "darwin", "linux", or "windows".
//
// Priority (most specific wins):
//  1. Platform-specific: BUILD_mac (macOS), BUILD_linux (Linux), BUILD_windows (Windows)
//  2. Shared: BUILD_mac_and_linux (macOS or Linux)
//  3. Generic: BUILD (all platforms)
//  4. "" if no BUILD file exists
func GetBuildFileForPlatform(directory, goos string) string {
	for _, filename := range buildFileCandidatesForPlatform(goos) {
		candidate := filepath.Join(directory, filename)
		if fileExists(candidate) {
			return candidate
		}
	}
	return ""
}

func buildFileCandidatesForPlatform(goos string) []string {
	switch goos {
	case "darwin":
		return []string{"BUILD_mac", "BUILD_mac_and_linux", "BUILD"}
	case "linux":
		return []string{"BUILD_linux", "BUILD_mac_and_linux", "BUILD"}
	case "windows":
		return []string{"BUILD_windows", "BUILD"}
	default:
		return []string{"BUILD"}
	}
}

// fileExists reports whether the named file exists and is not a directory.
func fileExists(path string) bool {
	info, err := os.Stat(path)
	return err == nil && !info.IsDir()
}

// walkDirs recursively descends into subdirectories, collecting packages that
// have BUILD files. This is the heart of the discovery algorithm.
//
// The walk uses the skip list to avoid descending into directories that are
// known to contain non-source files (caches, dependencies, build artifacts).
//
// The recursion stops at BUILD files: once we find a package, we don't
// look inside it for sub-packages. This keeps the model simple — a
// package is a leaf in the directory tree.
func walkDirs(directory string, packages *[]Package) error {
	return walkDirsForPlatform(directory, directory, runtime.GOOS, packages)
}

// walkDirsForPlatform is walkDirs as seen from the named OS: a directory is a
// package when GetBuildFileForPlatform(directory, goos) finds a file.
//
// root is where the walk started: no BUILD file may lead outside it. A BUILD
// file that cannot be read is an error, so that no package is silently empty.
func walkDirsForPlatform(root, directory, goos string, packages *[]Package) error {
	// Check if this directory's name is in the skip list.
	dirName := filepath.Base(directory)
	if skipDirs[dirName] {
		return nil
	}

	buildFile := GetBuildFileForPlatform(directory, goos)

	if buildFile != "" {
		// This directory is a package. Read the BUILD commands and register it.
		data, err := buildfile.ReadPath(root, buildFile)
		if err != nil {
			return &BuildFileError{Path: repositoryPackagePath(root, buildFile), Err: err}
		}
		commands := ParseLines(data)
		language := inferLanguage(directory)
		name := inferPackageName(directory, language)

		// Read raw BUILD content for Starlark detection.
		rawContent := string(data)

		*packages = append(*packages, Package{
			Name:            name,
			Path:            directory,
			BuildCommands:   commands,
			Language:        language,
			BuildContent:    rawContent,
			BuildFile:       buildFile,
			ExtraToolchains: parseExtraToolchains(rawContent),
			Root:            root,
		})
		return nil
	}

	// Not a package — list all subdirectories and recurse into each one.
	entries, err := os.ReadDir(directory)
	if err != nil {
		return nil
	}

	for _, entry := range entries {
		if entry.IsDir() {
			subdirPath := filepath.Join(directory, entry.Name())
			if err := walkDirsForPlatform(root, subdirPath, goos, packages); err != nil {
				return err
			}
		}
	}
	return nil
}

// DiscoverPackages recursively walks the directory tree starting from root,
// collecting packages with BUILD files. The returned list is sorted
// by package name for deterministic output.
//
// This is the main entry point for the discovery module. The root
// parameter should typically be the "code/" directory inside the repo.
func DiscoverPackages(root string) ([]Package, error) {
	var packages []Package
	if err := walkDirs(root, &packages); err != nil {
		return nil, err
	}
	return finishDiscovery(root, packages)
}

// DiscoverPackagesAllPlatforms discovers the union of the packages visible on
// linux, darwin and windows. Ordinary discovery sees only the host OS's BUILD
// files, so a package whose sole file is BUILD_windows does not exist on a
// Linux or macOS host. The Kiln legacy graph export (-emit-kiln-graph)
// describes every OS at once and must not lose such packages. A directory
// found on several OSes is kept once, from the host OS's view when it has one.
func DiscoverPackagesAllPlatforms(root string) ([]Package, error) {
	order := []string{runtime.GOOS}
	for _, goos := range []string{"linux", "darwin", "windows"} {
		if goos != runtime.GOOS {
			order = append(order, goos)
		}
	}
	seen := make(map[string]bool)
	var packages []Package
	for _, goos := range order {
		var found []Package
		if err := walkDirsForPlatform(root, root, goos, &found); err != nil {
			return nil, err
		}
		for _, pkg := range found {
			if !seen[pkg.Path] {
				seen[pkg.Path] = true
				packages = append(packages, pkg)
			}
		}
	}
	return finishDiscovery(root, packages)
}

// finishDiscovery sorts by name and rejects duplicate package identities.
func finishDiscovery(root string, packages []Package) ([]Package, error) {
	sort.Slice(packages, func(i, j int) bool {
		if packages[i].Name == packages[j].Name {
			return packages[i].Path < packages[j].Path
		}
		return packages[i].Name < packages[j].Name
	})

	for index := 0; index < len(packages); {
		end := index + 1
		for end < len(packages) && packages[end].Name == packages[index].Name {
			end++
		}
		if end-index > 1 {
			paths := make([]string, 0, end-index)
			for _, pkg := range packages[index:end] {
				paths = append(paths, repositoryPackagePath(root, pkg.Path))
			}
			sort.Strings(paths)
			return nil, &DuplicatePackageIdentityError{
				Code:    "DUPLICATE_PACKAGE_IDENTITY",
				Package: packages[index].Name,
				Paths:   paths,
			}
		}
		index = end
	}

	return packages, nil
}

// ReadLines is exported for use by the resolver (to read go.mod, etc.).
// It is identical to the internal readLines function.
func ReadLines(filepath string) []string {
	return readLines(filepath)
}
