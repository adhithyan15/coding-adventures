// Build Tool — Incremental, Parallel Monorepo Build System
//
// This is the primary build tool for the coding-adventures monorepo.
// It discovers packages via recursive BUILD file walking, resolves dependencies,
// hashes source files, and only rebuilds packages whose source (or
// dependency source) has changed. Independent packages are built in
// parallel using Go goroutines.
//
// # The build flow
//
//  1. Find the repo root (walk up looking for .git)
//  2. Discover packages (walk BUILD files under code/)
//  3. Resolve dependencies over the full discovered package set
//  4. Filter packages for execution when a language is requested
//  5. Hash all packages and their dependencies
//  6. Load cache, determine what needs building
//  7. If --dry-run, report what would build and exit
//  8. Execute builds in parallel by dependency level
//  9. Update and save cache
//  10. Print report
//  11. Exit with code 1 if any builds failed
//
// # Why Go?
//
// The Go implementation is the primary build tool because:
//   - It compiles to a single static binary — no runtime dependencies.
//   - Goroutines make parallel execution natural and lightweight.
//   - Fast startup time compared to Python/Ruby interpreters.
//   - The binary can be committed to the repo for zero-install CI.
package main

import (
	"context"
	"crypto/rand"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"io/fs"
	"os"
	"os/signal"
	"path/filepath"
	"runtime"
	"sort"
	"strconv"
	"strings"
	"syscall"

	directedgraph "github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
	progress "github.com/adhithyan15/coding-adventures/code/packages/go/progress-bar"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/adjpkg"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/buildfile"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/cache"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/cigates"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/executor"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitdiff"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitexec"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/logtext"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/plan"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/reporter"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/resolver"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/validator"
)

// findRepoRoot walks up from the given directory (or cwd) looking for
// a .git directory. This is how we auto-detect the repo root without
// requiring the user to pass --root every time.
func findRepoRoot(start string) string {
	if start == "" {
		var err error
		start, err = os.Getwd()
		if err != nil {
			return ""
		}
	}

	current, err := filepath.Abs(start)
	if err != nil {
		return ""
	}

	for {
		gitDir := filepath.Join(current, ".git")
		// .git is a directory in a normal checkout, but a file (pointing at
		// the main repo's gitdir) inside a git worktree — accept either so
		// repo-root detection works when running from a worktree.
		if _, err := os.Stat(gitDir); err == nil {
			return current
		}

		parent := filepath.Dir(current)
		if parent == current {
			// Reached filesystem root without finding .git.
			return ""
		}
		current = parent
	}
}

func main() {
	os.Exit(run())
}

func formatResolverError(err error) (string, int) {
	var encodingError *resolver.MetadataEncodingError
	if errors.As(err, &encodingError) {
		return encodingError.Error(), 2
	}
	// A manifest that names its own package is malformed input too (the
	// contract's DEPENDENCY_SELF_EDGE), so it gets the same stable,
	// root-free diagnostic and exit status.
	var selfEdgeError *resolver.DependencySelfEdgeError
	if errors.As(err, &selfEdgeError) {
		return selfEdgeError.Error(), 2
	}
	var adjError *resolver.AdjDependencyError
	if errors.As(err, &adjError) {
		return adjError.Error(), 2
	}
	return fmt.Sprintf("Error: %v", err), 1
}

func formatDiscoveryError(err error) (string, int) {
	var duplicateError *discovery.DuplicatePackageIdentityError
	if errors.As(err, &duplicateError) {
		return duplicateError.Error(), 2
	}
	return fmt.Sprintf("Error: %v", err), 1
}

// adjManifestLister asks git for every ADJ manifest it tracks or would add.
// It answers only for a repository rooted at repoRoot; anywhere else it
// fails, and adjpkg.CheckLocations then walks the tree itself.
func adjManifestLister(git gitexec.Git, repoRoot string) adjpkg.Lister {
	return func() ([]string, error) {
		if _, err := os.Lstat(filepath.Join(repoRoot, ".git")); err != nil {
			return nil, err
		}
		output, err := git.Command(repoRoot, "ls-files", "-z", "--cached", "--others", "--exclude-standard",
			"--", ":(icase,glob)**/"+adjpkg.ManifestName).Output()
		if err != nil {
			return nil, err
		}
		var paths []string
		for _, path := range strings.Split(string(output), "\x00") {
			if path != "" {
				paths = append(paths, path)
			}
		}
		return paths, nil
	}
}

// expandAffectedSetWithPrereqs ensures all transitive prerequisites of the
// currently affected packages are also scheduled. This matters on fresh CI
// runners: some package BUILD steps materialize local dependency state
// (for example sibling TypeScript file: dependencies under node_modules),
// and dependents may fail if those prerequisite packages are skipped just
// because their own sources didn't change.
func expandAffectedSetWithPrereqs(
	graph *directedgraph.Graph,
	affectedSet map[string]bool,
) map[string]bool {
	if graph == nil || affectedSet == nil {
		return affectedSet
	}

	expanded := make(map[string]bool, len(affectedSet))
	for name := range affectedSet {
		expanded[name] = true
	}

	queue := make([]string, 0, len(affectedSet))
	for name := range affectedSet {
		queue = append(queue, name)
	}

	for len(queue) > 0 {
		current := queue[0]
		queue = queue[1:]

		preds, err := graph.Predecessors(current)
		if err != nil {
			continue
		}

		for _, pred := range preds {
			if expanded[pred] {
				continue
			}
			expanded[pred] = true
			queue = append(queue, pred)
		}
	}

	return expanded
}

func packagesForPlatform(packages []discovery.Package, goos string) []discovery.Package {
	platformPackages, _ := overlayPlatformBuildFiles(packages, goos, false)
	return platformPackages
}

// selectPlanShard narrows execution to one prerequisite-closed entry while
// keeping the affected marker limited to roots that this shard owns.
func selectPlanShard(
	packages []discovery.Package,
	affectedSet map[string]bool,
	shard plan.ShardEntry,
) ([]discovery.Package, map[string]bool) {
	shardSet := make(map[string]bool, len(shard.PackageNames))
	for _, name := range shard.PackageNames {
		shardSet[name] = true
	}
	filtered := make([]discovery.Package, 0, len(shard.PackageNames))
	for _, pkg := range packages {
		if shardSet[pkg.Name] {
			filtered = append(filtered, pkg)
		}
	}
	if affectedSet != nil {
		filteredAffected := make(map[string]bool)
		for name := range affectedSet {
			if shardSet[name] {
				filteredAffected[name] = true
			}
		}
		affectedSet = filteredAffected
	}
	return filtered, affectedSet
}

// prShardForPlatform returns the PR shard a -pr-shard-worker on goos must run,
// after proving the partition that platform reads:
//
//	goos      partition           validated against
//	linux     pr_shards           platform_overrides.linux
//	windows   windows_pr_shards   platform_overrides.windows
//	other     (none)              rejected: macOS PR builds are never split
//
// Every failure is an error. A worker that quietly fell back to the whole
// affected set would rebuild everything on every shard, and one that fell
// back to nothing would turn a missing plan into a green job.
func prShardForPlatform(bp *plan.BuildPlan, goos string, index int) (plan.ShardEntry, error) {
	var shards []plan.ShardEntry
	switch goos {
	case "linux":
		if err := plan.ValidatePRShardPlan(bp); err != nil {
			return plan.ShardEntry{}, err
		}
		shards = bp.PRShards
	case "windows":
		if err := plan.ValidateWindowsPRShardPlan(bp); err != nil {
			return plan.ShardEntry{}, err
		}
		shards = bp.WindowsPRShards
	default:
		return plan.ShardEntry{}, fmt.Errorf("PR shard workers run only on Linux and Windows (got %s)", goos)
	}
	shard, ok := plan.FindShard(shards, index)
	if !ok {
		return plan.ShardEntry{}, fmt.Errorf("PR shard %d not found in build plan", index)
	}
	return shard, nil
}

// overlayPlatformBuildFiles is packagesForPlatform with an opt-in strict mode:
// when strict, an unreadable platform BUILD file is returned as an error
// instead of silently keeping the default BuildContent (the closed-language
// plan must not select a package from content it could not read).  Non-strict
// behaviour is exactly the historical one.
func overlayPlatformBuildFiles(packages []discovery.Package, goos string, strict bool) ([]discovery.Package, error) {
	platformPackages := make([]discovery.Package, len(packages))
	copy(platformPackages, packages)

	for i := range platformPackages {
		pkg := &platformPackages[i]
		if pkg.IsStarlark {
			continue
		}
		buildFile := discovery.GetBuildFileForPlatform(pkg.Path, goos)
		if buildFile == "" {
			continue
		}
		data, err := pkg.ReadBuildFile(buildFile)
		if err != nil {
			if strict {
				return nil, fmt.Errorf("reading %s BUILD file %s: %w", goos, buildFile, err)
			}
			continue
		}
		pkg.BuildContent = string(data)
		pkg.BuildFile = buildFile
		pkg.ExtraToolchains = discovery.ExtraToolchainsForSnapshot(
			map[string]string{filepath.Base(buildFile): pkg.BuildContent},
			goos,
		)
		if commands := discovery.ParseLines(data); len(commands) > 0 {
			pkg.BuildCommands = commands
		}
	}

	return platformPackages, nil
}

const sharedDiscoveryFixturePath = "code/specs/fixtures/build-tool-v1/cases/discovery-language-registry.json"
const duplicateDiscoveryFixturePath = "code/specs/fixtures/build-tool-v1/cases/discovery-duplicate-identity.json"
const ciGateFixturePrefix = "code/specs/fixtures/build-tool-v1/cases/ci-gate-selection-"
const testTriggerFixturePrefix = "code/specs/fixtures/build-tool-v1/cases/test-trigger-selection-"
const packageMetadataFixturePrefix = "code/specs/fixtures/build-tool-v1/cases/package-metadata-selection-"
const toolchainDetectionFixturePrefix = "code/specs/fixtures/build-tool-v1/cases/toolchain-detection-"
const sourceCollectionFixturePrefix = "code/specs/fixtures/build-tool-v1/cases/source-collection-"
const graphFixturePrefix = "code/specs/fixtures/build-tool-v1/cases/graph-"
const diffSelectionFixturePrefix = "code/specs/fixtures/build-tool-v1/cases/diff-selection-"
const resolutionFixtureCasePrefix = "code/specs/fixtures/build-tool-v1/cases/resolution-"
const hashingCacheFixtureCasePrefix = "code/specs/fixtures/build-tool-v1/cases/hashing-cache-"
const validationFixtureCasePrefix = "code/specs/fixtures/build-tool-v1/cases/validation-"
const planFixtureCasePrefix = "code/specs/fixtures/build-tool-v1/cases/plan-"

const closureProvenanceSpecPath = "code/specs/CV02-checked-bounded-provenance-graphs.md"
const closureProvenanceConsumer = "rust/programs/closurec"

// External corpora whose native readers live in a package that does not own
// the file. The selector below seeds these consumers; the Kiln graph export
// (external_inputs.go) publishes the same relation from the SAME constants and
// variables, so the two cannot drift.
const (
	starlarkOpcodeProviderCorpusPath = "code/specs/fixtures/starlark-opcode-provider-v1/cases.json"
	compilerIRCorpusPath             = "code/specs/fixtures/compiler-ir-v1/cases.json"
	gfmFencedBlockCorpusPath         = "code/specs/gfm-fenced-block-v1/cases.json"
	gfmExtensionCorpusPath           = "code/specs/fixtures/gfm-extension-v1/cases.json"
	bezier2dFlatteningCorpusPath     = "code/specs/fixtures/bezier2d-flattening-v1/cases.json"
	satSolverSharedCorpusPath        = "code/specs/fixtures/sat-cnf-v1/cases.json"
)

var starlarkOpcodeProviderConsumers = []struct{ name, language string }{
	{"go/starlark-compiler", "go"},
	{"haskell/starlark-compiler", "haskell"},
}

var compilerIRCorpusConsumers = []struct{ name, language string }{
	{"go/compiler-ir", "go"},
}

var gfmCorpusConsumers = []struct{ name, language string }{
	{"typescript/gfm-parser", "typescript"},
}

var bezier2dFlatteningConsumers = []struct{ name, language string }{
	{name: "csharp/bezier2d", language: "csharp"},
	{name: "fsharp/bezier2d", language: "fsharp"},
}

var satSolverSharedCorpusConsumers = []struct{ name, language string }{
	{name: "go/sat-solver", language: "go"},
	{name: "typescript/sat-solver", language: "typescript"},
	{name: "python/sat-solver", language: "python"},
}

// These are the program fronts whose native tests read sharedDiscoveryFixturePath.
// A new direct consumer must extend this list and its test in the same change.
var sharedDiscoveryFixtureConsumers = []struct{ name, language string }{
	{"dotnet/programs/build-tool-csharp", "csharp"},
	{"dotnet/programs/build-tool-fsharp", "fsharp"},
	{"elixir/programs/build-tool", "elixir"},
	{"go/programs/build-tool", "go"},
	{"haskell/programs/build-tool", "haskell"},
	{"lua/programs/build-tool", "lua"},
	{"perl/programs/build-tool", "perl"},
	{"python/programs/build-tool", "python"},
	{"ruby/programs/build-tool", "ruby"},
	{"rust/programs/build-tool", "rust"},
	{"swift/programs/build-tool", "swift"},
	{"typescript/programs/build-tool", "typescript"},
}

// These are the program fronts whose native tests read the exact duplicate
// discovery fixture. Keep this relation separate from the broader language
// registry: the two fixtures have different native reader sets.
var duplicateDiscoveryFixtureConsumers = []struct{ name, language string }{
	{"elixir/programs/build-tool", "elixir"},
	{"go/programs/build-tool", "go"},
	{"ruby/programs/build-tool", "ruby"},
	{"rust/programs/build-tool", "rust"},
	{"swift/programs/build-tool", "swift"},
	{"typescript/programs/build-tool", "typescript"},
}

// These package BUILD fronts run the native CI-gate fixture readers. A new
// direct reader must extend this relation and the drift test together.
var ciGateFixtureConsumers = []struct{ name, language string }{
	{"dotnet/programs/build-tool-csharp", "csharp"},
	{"dotnet/programs/build-tool-fsharp", "fsharp"},
	{"go/programs/build-tool", "go"},
	{"python/programs/build-tool", "python"},
}

// These package BUILD fronts run the native test-trigger selection fixture
// readers. Keep this relation separate from graph/diff and CI-gate fixtures:
// only Go and Rust currently consume this authority-free case family.
var testTriggerFixtureConsumers = []struct{ name, language string }{
	{"go/programs/build-tool", "go"},
	{"rust/programs/build-tool", "rust"},
}

// These package BUILD fronts open the package-metadata selection fixtures
// (package-metadata-selection-*.json, the metadata_policy "package_local"
// variant of diff_selection). Go replays them. The JVM, Dart and OCaml cores
// dispatch every flat case by its decoded domain, so they parse these files
// too and must skip the variant explicitly; a new case must re-run them to
// prove they still do. Readers that select diff cases by the
// "diff-selection-" filename prefix never open these files.
var packageMetadataFixtureConsumers = []struct{ name, language string }{
	{"dart/programs/build-tool", "dart"},
	{"go/programs/build-tool", "go"},
	{"java/programs/build-tool", "java"},
	{"kotlin/programs/build-tool", "kotlin"},
	{"ocaml/programs/build-tool", "ocaml"},
}

// These native test fronts read the flat toolchain-detection case family.
// Keep this relation separate from discovery and CI-gate fixtures: their
// reader sets can evolve independently as more build-tool lanes mature.
var toolchainDetectionFixtureConsumers = []struct{ name, language string }{
	{"dotnet/programs/build-tool-csharp", "csharp"},
	{"dotnet/programs/build-tool-fsharp", "fsharp"},
	{"elixir/programs/build-tool", "elixir"},
	{"go/programs/build-tool", "go"},
	{"haskell/programs/build-tool", "haskell"},
	{"lua/programs/build-tool", "lua"},
	{"perl/programs/build-tool", "perl"},
	{"python/programs/build-tool", "python"},
	{"ruby/programs/build-tool", "ruby"},
	{"rust/programs/build-tool", "rust"},
	{"swift/programs/build-tool", "swift"},
	{"typescript/programs/build-tool", "typescript"},
}

// Source collection has three distinct native reader sets. Dynamic C#/F#
// tests enumerate all checked cases; Elixir and the other local readers test
// only package-local cases. Keeping the narrower repository and shared-input
// maps avoids scheduling native tests that do not read those subfamilies.
var sourceCollectionLocalFixtureConsumers = []struct{ name, language string }{
	{"dotnet/programs/build-tool-csharp", "csharp"},
	{"dotnet/programs/build-tool-fsharp", "fsharp"},
	{"elixir/programs/build-tool", "elixir"},
	{"go/programs/build-tool", "go"},
	{"haskell/programs/build-tool", "haskell"},
	{"lua/programs/build-tool", "lua"},
	{"perl/programs/build-tool", "perl"},
	{"python/programs/build-tool", "python"},
	{"ruby/programs/build-tool", "ruby"},
	{"rust/programs/build-tool", "rust"},
	{"swift/programs/build-tool", "swift"},
	{"typescript/programs/build-tool", "typescript"},
}

var sourceCollectionRepositoryFixtureConsumers = []struct{ name, language string }{
	{"dotnet/programs/build-tool-csharp", "csharp"},
	{"dotnet/programs/build-tool-fsharp", "fsharp"},
	{"swift/programs/build-tool", "swift"},
}

var sourceCollectionSharedInputFixtureConsumers = []struct{ name, language string }{
	{"dotnet/programs/build-tool-csharp", "csharp"},
	{"dotnet/programs/build-tool-fsharp", "fsharp"},
}

// Graph and diff-selection share this native reader set. Four of these
// fronts (Java, Kotlin, Dart, OCaml) exercise process-free cores only: their
// tests dispatch by decoded domain rather than literal case filenames.
var graphDiffNativeFixtureConsumers = []struct{ name, language string }{
	{"dotnet/programs/build-tool-csharp", "csharp"},
	{"dotnet/programs/build-tool-fsharp", "fsharp"},
	{"java/programs/build-tool", "java"},
	{"kotlin/programs/build-tool", "kotlin"},
	{"dart/programs/build-tool", "dart"},
	{"ocaml/programs/build-tool", "ocaml"},
	{"go/programs/build-tool", "go"},
	{"haskell/programs/build-tool", "haskell"},
	{"lua/programs/build-tool", "lua"},
	{"perl/programs/build-tool", "perl"},
	{"python/programs/build-tool", "python"},
	{"swift/programs/build-tool", "swift"},
	{"typescript/programs/build-tool", "typescript"},
}

// Resolution readers are case-specific: most native fronts intentionally run
// only a subset of the shared corpus. An unknown flat case fails closed so a
// newly added fixture cannot pass CI without scheduling any native test.
// The letters are local table keys, not fixture input or user-controlled code.
var resolutionNativeFixtureReaders = map[rune]struct{ name, language string }{
	'G': {"go/programs/build-tool", "go"},
	'H': {"haskell/programs/build-tool", "haskell"},
	'L': {"lua/programs/build-tool", "lua"},
	'P': {"perl/programs/build-tool", "perl"},
	'Y': {"python/programs/build-tool", "python"},
	'B': {"ruby/programs/build-tool", "ruby"},
	'R': {"rust/programs/build-tool", "rust"},
	'S': {"swift/programs/build-tool", "swift"},
	'T': {"typescript/programs/build-tool", "typescript"},
}

var resolutionNativeFixtureCases = map[string]string{
	"build-deps-comment": "GHB",
	"dart-field-aware":   "GHY", "dotnet-cross-language-field-aware": "GHY", "haskell-field-aware": "GHY",
	"dotnet-csharp-field-aware": "GHY", "dotnet-fsharp-field-aware": "GHY",
	"gradle-java-field-aware": "GHY", "gradle-kotlin-field-aware": "GHY",
	"ecosystem-scoped-aliases": "GY",
	"elixir-field-aware":       "GH", "go-field-aware": "GH", "perl-field-aware": "GH",
	"ruby-field-aware": "GH", "rust-field-aware": "GHLPYBRST", "swift-field-aware": "GH", "typescript-field-aware": "GH",
	"elixir-program-package": "BR", "elixir-self-edge": "R",
	"lua-cycle": "H", "lua-field-aware": "H", "lua-program-package": "H",
	"python-diamond": "H", "python-field-aware": "H",
	"lua-utf8": "GHLPBRST", "lua-invalid-utf8": "GHLPBRST",
	"ocaml-field-aware": "G",
}

// Native hashing-cache readers have a smaller relation than the neutral
// corpus. C#/F# glob all cases, Lua explicitly replays all cases, and other
// fronts assert only their named cache states or digest slices. A newly added
// flat case has no assumed reader: it must be classified before CI can plan.
var hashingCacheNativeFixtureReaders = map[rune]struct{ name, language string }{
	'C': {"dotnet/programs/build-tool-csharp", "csharp"},
	'F': {"dotnet/programs/build-tool-fsharp", "fsharp"},
	'L': {"lua/programs/build-tool", "lua"},
	'G': {"go/programs/build-tool", "go"},
	'P': {"perl/programs/build-tool", "perl"},
	'Y': {"python/programs/build-tool", "python"},
	'B': {"ruby/programs/build-tool", "ruby"},
	'S': {"swift/programs/build-tool", "swift"},
	'T': {"typescript/programs/build-tool", "typescript"},
}

var hashingCacheNativeFixtureCases = map[string]string{
	"corrupt":                           "CFLYT",
	"dependency-change-after":           "CFLB",
	"dependency-order-before":           "CFLB",
	"failed-prior-record":               "CFLB",
	"hit":                               "CFLY",
	"local-boundary-union":              "CFL",
	"missing":                           "CFLGPYBS",
	"shared-input-conduit-after":        "CFL",
	"shared-input-conduit-before":       "CFL",
	"shared-input-sha256-native-after":  "CFL",
	"shared-input-sha256-native-before": "CFL",
}

// Validation's neutral corpus includes cases without a native validator
// reader. An empty relation is deliberate; a new flat case is still unknown
// until it is explicitly classified here.
var validationNativeFixtureReaders = map[rune]struct{ name, language string }{
	'C': {"dotnet/programs/build-tool-csharp", "csharp"},
	'F': {"dotnet/programs/build-tool-fsharp", "fsharp"},
	'E': {"elixir/programs/build-tool", "elixir"},
	'G': {"go/programs/build-tool", "go"},
	'H': {"haskell/programs/build-tool", "haskell"},
	'L': {"lua/programs/build-tool", "lua"},
	'P': {"perl/programs/build-tool", "perl"},
	'Y': {"python/programs/build-tool", "python"},
	'B': {"ruby/programs/build-tool", "ruby"},
	'R': {"rust/programs/build-tool", "rust"},
	'S': {"swift/programs/build-tool", "swift"},
	'T': {"typescript/programs/build-tool", "typescript"},
}

var validationNativeFixtureCases = map[string]string{
	"clean-build": "", "clean-full": "", "dependency-oracles": "",
	"identity-manifest-ambiguous": "", "missing-build": "", "path-unsafe": "",
	"starlark-declarations-invalid": "", "toolchain-unsupported": "",
	"lua-windows-sibling-parity-absent": "G",
	"orphan-crates-clean":               "CFEHLPYBRST", "orphan-crates-unlisted": "CFEHLPYBRST",
	"orphan-exemptions-invalid": "CFEHLPYBRST", "orphan-exemptions-stale": "CFEHLPYBRST",
	"orphan-package-root-exemptions-invalid": "G", "orphan-package-root-exemptions-stale": "G",
	"orphan-package-roots-clean": "G", "orphan-package-roots-unlisted": "G",
	"tracked-artifacts-aliases": "CFEHLPYBRST", "tracked-artifacts-clean": "CFEHLPYBRST",
	"tracked-artifacts-forbidden": "CFEHLPYBRST", "tracked-artifacts-invalid": "CFEHLPYBRST",
	"tracked-artifacts-unicode-boundaries": "CFEHLPYBRST",
}

// Only direct native plan readers are scheduled by a plan fixture edit.
// Empty relations are neutral-only cases, not missing classifications.
var planNativeFixtureReaders = map[rune]struct{ name, language string }{
	'Y': {"python/programs/build-tool", "python"},
	'T': {"typescript/programs/build-tool", "typescript"},
}

var planNativeFixtureCases = map[string]string{
	"affected-empty": "", "affected-null": "", "future-version": "",
	"portable-package-path": "T", "replace-existing": "Y",
}

// A raw Git path is already slash-separated. Do not clean it: normalizing a
// nested or backslash lookalike would incorrectly broaden the CI selection.
func resolutionFixtureCase(changed string) string {
	name, ok := strings.CutPrefix(changed, resolutionFixtureCasePrefix)
	if !ok || !strings.HasSuffix(name, ".json") || len(name) <= len(".json") || strings.ContainsAny(name, "/\\") {
		return ""
	}
	return strings.TrimSuffix(name, ".json")
}

func hashingCacheFixtureCase(changed string) string {
	name, ok := strings.CutPrefix(changed, hashingCacheFixtureCasePrefix)
	if !ok || !strings.HasSuffix(name, ".json") || len(name) <= len(".json") || strings.ContainsAny(name, "/\\") {
		return ""
	}
	return strings.TrimSuffix(name, ".json")
}

func validationFixtureCase(changed string) string {
	name, ok := strings.CutPrefix(changed, validationFixtureCasePrefix)
	if !ok || !strings.HasSuffix(name, ".json") || len(name) <= len(".json") || strings.ContainsAny(name, "/\\") {
		return ""
	}
	return strings.TrimSuffix(name, ".json")
}

func planFixtureCase(changed string) string {
	name, ok := strings.CutPrefix(changed, planFixtureCasePrefix)
	if !ok || !strings.HasSuffix(name, ".json") || len(name) <= len(".json") || strings.ContainsAny(name, "/\\") {
		return ""
	}
	return strings.TrimSuffix(name, ".json")
}

func hasCIGateFixturePath(changedFiles []string) bool {
	for _, changed := range changedFiles {
		name, ok := strings.CutPrefix(changed, ciGateFixturePrefix)
		if ok && strings.HasSuffix(name, ".json") && len(name) > len(".json") && !strings.ContainsAny(name, "/\\") {
			return true
		}
	}
	return false
}

func hasTestTriggerFixturePath(changedFiles []string) bool {
	for _, changed := range changedFiles {
		name, ok := strings.CutPrefix(changed, testTriggerFixturePrefix)
		if ok && strings.HasSuffix(name, ".json") && len(name) > len(".json") && !strings.ContainsAny(name, "/\\") {
			return true
		}
	}
	return false
}

func hasPackageMetadataFixturePath(changedFiles []string) bool {
	for _, changed := range changedFiles {
		name, ok := strings.CutPrefix(changed, packageMetadataFixturePrefix)
		if ok && strings.HasSuffix(name, ".json") && len(name) > len(".json") && !strings.ContainsAny(name, "/\\") {
			return true
		}
	}
	return false
}

func hasToolchainDetectionFixturePath(changedFiles []string) bool {
	for _, changed := range changedFiles {
		name, ok := strings.CutPrefix(changed, toolchainDetectionFixturePrefix)
		if ok && strings.HasSuffix(name, ".json") && len(name) > len(".json") && !strings.ContainsAny(name, "/\\") {
			return true
		}
	}
	return false
}

// Classify raw Git paths before any OS-specific cleanup. This deliberately
// rejects backslash spellings and nested paths instead of normalizing them
// into the checked flat fixture directory. Specific subfamilies win before
// the package-local fallback, so their narrower reader maps stay intact.
func sourceCollectionFixtureFamily(changed string) string {
	name, ok := strings.CutPrefix(changed, sourceCollectionFixturePrefix)
	if !ok || !strings.HasSuffix(name, ".json") || len(name) <= len(".json") || strings.ContainsAny(name, "/\\") {
		return ""
	}
	stem := strings.TrimSuffix(name, ".json")
	if strings.HasPrefix(stem, "repository-") {
		if len(stem) > len("repository-") {
			return "repository"
		}
		return ""
	}
	if strings.HasPrefix(stem, "shared-input-") {
		if len(stem) > len("shared-input-") {
			return "shared-input"
		}
		return ""
	}
	return "local"
}

// Raw Git paths must match a flat checked case. Never clean or normalize the
// path first: a backslash or nested spelling is not another route to the
// corpus, and a sibling fixture domain must not schedule these readers.
func hasGraphDiffFixturePath(changedFiles []string) bool {
	for _, changed := range changedFiles {
		for _, prefix := range []string{graphFixturePrefix, diffSelectionFixturePrefix} {
			name, ok := strings.CutPrefix(changed, prefix)
			if ok && strings.HasSuffix(name, ".json") && len(name) > len(".json") && !strings.ContainsAny(name, "/\\") {
				return true
			}
		}
	}
	return false
}

func changedPackageRootsForPlatform(
	changedFiles []string,
	packages []discovery.Package,
	repoRoot string,
	goos string,
) (map[string]bool, error) {
	return changedPackageRootsForPlatformAndLanguage(changedFiles, packages, repoRoot, goos, "all")
}

func changedPackageRootsForPlatformAndLanguage(
	changedFiles []string,
	packages []discovery.Package,
	repoRoot string,
	goos string,
	language string,
) (map[string]bool, error) {
	changed, _, err := selectPackageRoots(changedFiles, nil, packages, repoRoot, goos, language)
	return changed, err
}

// selectPackageRoots returns one platform's propagating roots and, separately,
// the packages whose only changes there are package-local metadata (see
// package_metadata.go). Both sets come from the SAME platform-filtered path
// list, so a package is never dropped from both: a BUILD_windows edit that is
// filtered out on Linux leaves the package's metadata change local there, and
// on Windows the BUILD front makes it an ordinary root. Statuses say which
// paths were only added or modified; nil statuses make every path propagate.
func selectPackageRoots(
	changedFiles []string,
	statuses gitdiff.ChangeStatuses,
	packages []discovery.Package,
	repoRoot string,
	goos string,
	language string,
) (changed, local map[string]bool, err error) {
	if changedFiles == nil {
		return nil, nil, nil
	}

	packageByDir := make(map[string]discovery.Package, len(packages))
	for _, pkg := range packages {
		rel, err := filepath.Rel(repoRoot, pkg.Path)
		if err == nil {
			packageByDir[filepath.Clean(rel)] = pkg
		}
	}

	filtered := make([]string, 0, len(changedFiles))
	for _, changed := range changedFiles {
		nativeChanged := filepath.Clean(filepath.FromSlash(changed))
		base := filepath.Base(nativeChanged)
		if base != "BUILD" && !strings.HasPrefix(base, "BUILD_") {
			filtered = append(filtered, changed)
			continue
		}

		pkg, ok := packageByDir[filepath.Dir(nativeChanged)]
		if !ok {
			filtered = append(filtered, changed)
			continue
		}
		selected := discovery.GetBuildFileForPlatform(pkg.Path, goos)
		selectedRel, err := filepath.Rel(repoRoot, selected)
		if err == nil && filepath.Clean(selectedRel) == nativeChanged {
			filtered = append(filtered, changed)
			continue
		}

		// A deleted platform override is no longer the selected file, but its
		// removal is precisely what changed selection to the generic fallback.
		// Keep it scoped to platforms on which that variant could have won.
		if _, statErr := os.Stat(filepath.Join(repoRoot, nativeChanged)); os.IsNotExist(statErr) && buildVariantApplies(base, goos) {
			filtered = append(filtered, changed)
		}
	}

	// Only changes that can reach dependents are roots here. A package whose
	// only changes are package-local files (changelog, capability manifest,
	// assurance evidence, an in-place edit of its own Rust BUILD front) is
	// selected separately and without its dependents; see package_metadata.go
	// and build_front_local.go. README.md is not package-local.
	// A modification that left a non-regular file behind (git's "type
	// changed", which the port reports as modified) is ordinary first, so
	// the BUILD-front pass never clears it (change_kinds.go).
	statuses = statuses.WithOrdinary(modifiedNonRegular(filtered, statuses, repoRoot))
	statuses = statuses.WithClearedFronts(clearedBuildFronts(filtered, statuses, packages, repoRoot))
	changed, local = gitdiff.ClassifyChangedFiles(filtered, packages, repoRoot, statuses)
	// External native-acceptance specifications need a producer root as well
	// as a step gate. Otherwise CI enables the step without selecting its
	// compiler or installing its toolchain. Keep the exact relation bounded
	// and honor explicitly single-language invocations.
	if containsPath(changedFiles, closureProvenanceSpecPath) && (language == "all" || language == "rust") {
		found := false
		for _, pkg := range packages {
			if pkg.Name == closureProvenanceConsumer {
				found = true
				break
			}
		}
		if !found {
			return nil, nil, fmt.Errorf("Closure provenance specification consumer %q is missing from discovered packages", closureProvenanceConsumer)
		}
		changed[closureProvenanceConsumer] = true
	}
	// The committed Go and Haskell native readers consume this exact external
	// corpus. Seed before the ordinary fixture early return, including deleted
	// old paths, while preserving an explicitly single-language invocation.
	if containsPath(changedFiles, starlarkOpcodeProviderCorpusPath) {
		for _, consumer := range starlarkOpcodeProviderConsumers {
			if language != "all" && language != consumer.language {
				continue
			}
			found := false
			for _, pkg := range packages {
				if pkg.Name == consumer.name && pkg.Language == consumer.language {
					found = true
					break
				}
			}
			if !found {
				return nil, nil, fmt.Errorf("STP01 fixture consumer %q is missing from discovered packages", consumer.name)
			}
			changed[consumer.name] = true
		}
	}
	// BF03's native Go reader lives outside the shared fixture directory. Seed
	// its real package before external-fixture early return, including deletion
	// and a rename's old path. All downstream consumers follow the normal graph.
	if containsPath(changedFiles, compilerIRCorpusPath) && (language == "all" || language == "go") {
		found := false
		for _, pkg := range packages {
			if pkg.Name == compilerIRCorpusConsumers[0].name && pkg.Language == compilerIRCorpusConsumers[0].language {
				found = true
				break
			}
		}
		if !found {
			return nil, nil, fmt.Errorf("BF03 fixture consumer %q is missing from discovered packages", compilerIRCorpusConsumers[0].name)
		}
		changed[compilerIRCorpusConsumers[0].name] = true
	}
	// TE04's bounded corpora are outside the reader package. Seed the actual
	// TypeScript reader without statting either fixture so deletion and
	// rename-old paths still exercise native tests and ordinary consumers.
	gfmCorpusChanged := containsPath(changedFiles, gfmFencedBlockCorpusPath) ||
		containsPath(changedFiles, gfmExtensionCorpusPath)
	if gfmCorpusChanged && (language == "all" || language == "typescript") {
		found := false
		for _, pkg := range packages {
			if pkg.Name == gfmCorpusConsumers[0].name && pkg.Language == gfmCorpusConsumers[0].language {
				found = true
				break
			}
		}
		if !found {
			return nil, nil, fmt.Errorf("TE04 fenced fixture consumer %q is missing from discovered packages", gfmCorpusConsumers[0].name)
		}
		changed[gfmCorpusConsumers[0].name] = true
	}
	// G2D02's bounded flattening corpus is consumed directly by both .NET
	// implementations. Seed the exact readers before the external-fixture early
	// return; deletion and rename-old paths must still exercise their tests.
	if containsPath(changedFiles, bezier2dFlatteningCorpusPath) {
		for _, consumer := range bezier2dFlatteningConsumers {
			if language != "all" && language != consumer.language {
				continue
			}
			found := false
			for _, pkg := range packages {
				if pkg.Name == consumer.name && pkg.Language == consumer.language {
					found = true
					break
				}
			}
			if !found {
				return nil, nil, fmt.Errorf("G2D02 fixture consumer %q is missing from discovered packages", consumer.name)
			}
			changed[consumer.name] = true
		}
	}
	// VER09b's shared stateful SAT corpus is consumed directly by each
	// standalone package. Seed the exact readers even for deletion/rename-old
	// paths, before ordinary package-root matching returns.
	if containsPath(changedFiles, satSolverSharedCorpusPath) {
		for _, consumer := range satSolverSharedCorpusConsumers {
			if language != "all" && language != consumer.language {
				continue
			}
			found := false
			for _, pkg := range packages {
				if pkg.Name == consumer.name && pkg.Language == consumer.language {
					found = true
					break
				}
			}
			if !found {
				return nil, nil, fmt.Errorf("VER09b shared SAT corpus consumer %q is missing from discovered packages", consumer.name)
			}
			changed[consumer.name] = true
		}
	}
	discoveryFixtureChanged := containsPath(changedFiles, sharedDiscoveryFixturePath)
	duplicateDiscoveryFixtureChanged := containsPath(changedFiles, duplicateDiscoveryFixturePath)
	ciGateFixtureChanged := hasCIGateFixturePath(changedFiles)
	testTriggerFixtureChanged := hasTestTriggerFixturePath(changedFiles)
	packageMetadataFixtureChanged := hasPackageMetadataFixturePath(changedFiles)
	toolchainFixtureChanged := hasToolchainDetectionFixturePath(changedFiles)
	graphDiffFixtureChanged := hasGraphDiffFixturePath(changedFiles)
	resolutionCases := map[string]bool{}
	for _, path := range changedFiles {
		if caseName := resolutionFixtureCase(path); caseName != "" {
			if _, known := resolutionNativeFixtureCases[caseName]; !known {
				return nil, nil, fmt.Errorf("resolution fixture case %q has no classified native readers", caseName)
			}
			resolutionCases[caseName] = true
		}
	}
	hashingCacheCases := map[string]bool{}
	for _, path := range changedFiles {
		if caseName := hashingCacheFixtureCase(path); caseName != "" {
			if _, known := hashingCacheNativeFixtureCases[caseName]; !known {
				return nil, nil, fmt.Errorf("hashing-cache fixture case %q has no classified native readers", caseName)
			}
			hashingCacheCases[caseName] = true
		}
	}
	validationCases := map[string]bool{}
	for _, path := range changedFiles {
		if caseName := validationFixtureCase(path); caseName != "" {
			if _, known := validationNativeFixtureCases[caseName]; !known {
				return nil, nil, fmt.Errorf("validation fixture case %q has no classified native readers", caseName)
			}
			validationCases[caseName] = true
		}
	}
	planCases := map[string]bool{}
	for _, path := range changedFiles {
		if caseName := planFixtureCase(path); caseName != "" {
			if _, known := planNativeFixtureCases[caseName]; !known {
				return nil, nil, fmt.Errorf("plan fixture case %q has no classified native readers", caseName)
			}
			planCases[caseName] = true
		}
	}
	sourceFixtureFamilies := map[string]bool{}
	for _, path := range changedFiles {
		if family := sourceCollectionFixtureFamily(path); family != "" {
			sourceFixtureFamilies[family] = true
		}
	}
	if !discoveryFixtureChanged && !duplicateDiscoveryFixtureChanged && !ciGateFixtureChanged && !testTriggerFixtureChanged && !packageMetadataFixtureChanged && !toolchainFixtureChanged && !graphDiffFixtureChanged && len(resolutionCases) == 0 && len(hashingCacheCases) == 0 && len(validationCases) == 0 && len(planCases) == 0 && len(sourceFixtureFamilies) == 0 {
		return changed, withoutRoots(local, changed), nil
	}

	// The fixture lives outside every package directory. Its gate validates
	// corpus shape, but these roots schedule the native consumers themselves.
	available := make(map[string]bool, len(packages))
	for _, pkg := range packages {
		available[pkg.Name] = true
	}
	if discoveryFixtureChanged {
		for _, consumer := range sharedDiscoveryFixtureConsumers {
			if language != "all" && consumer.language != language {
				continue
			}
			if !available[consumer.name] {
				return nil, nil, fmt.Errorf("shared discovery fixture consumer %q is missing from discovered packages", consumer.name)
			}
			changed[consumer.name] = true
		}
	}
	if duplicateDiscoveryFixtureChanged {
		for _, consumer := range duplicateDiscoveryFixtureConsumers {
			if language != "all" && consumer.language != language {
				continue
			}
			if !available[consumer.name] {
				return nil, nil, fmt.Errorf("duplicate-discovery fixture consumer %q is missing from discovered packages", consumer.name)
			}
			changed[consumer.name] = true
		}
	}
	if ciGateFixtureChanged {
		for _, consumer := range ciGateFixtureConsumers {
			if language != "all" && consumer.language != language {
				continue
			}
			if !available[consumer.name] {
				return nil, nil, fmt.Errorf("CI-gate fixture consumer %q is missing from discovered packages", consumer.name)
			}
			changed[consumer.name] = true
		}
	}
	if testTriggerFixtureChanged {
		for _, consumer := range testTriggerFixtureConsumers {
			if language != "all" && consumer.language != language {
				continue
			}
			if !available[consumer.name] {
				return nil, nil, fmt.Errorf("test-trigger fixture consumer %q is missing from discovered packages", consumer.name)
			}
			changed[consumer.name] = true
		}
	}
	if packageMetadataFixtureChanged {
		for _, consumer := range packageMetadataFixtureConsumers {
			if language != "all" && consumer.language != language {
				continue
			}
			if !available[consumer.name] {
				return nil, nil, fmt.Errorf("package-metadata fixture consumer %q is missing from discovered packages", consumer.name)
			}
			changed[consumer.name] = true
		}
	}
	if toolchainFixtureChanged {
		for _, consumer := range toolchainDetectionFixtureConsumers {
			if language != "all" && consumer.language != language {
				continue
			}
			if !available[consumer.name] {
				return nil, nil, fmt.Errorf("toolchain-detection fixture consumer %q is missing from discovered packages", consumer.name)
			}
			changed[consumer.name] = true
		}
	}
	if graphDiffFixtureChanged {
		for _, consumer := range graphDiffNativeFixtureConsumers {
			if language != "all" && consumer.language != language {
				continue
			}
			if !available[consumer.name] {
				return nil, nil, fmt.Errorf("graph/diff fixture consumer %q is missing from discovered packages", consumer.name)
			}
			changed[consumer.name] = true
		}
	}
	for caseName := range resolutionCases {
		for _, code := range resolutionNativeFixtureCases[caseName] {
			consumer := resolutionNativeFixtureReaders[code]
			if language != "all" && consumer.language != language {
				continue
			}
			if !available[consumer.name] {
				return nil, nil, fmt.Errorf("resolution fixture %q consumer %q is missing from discovered packages", caseName, consumer.name)
			}
			changed[consumer.name] = true
		}
	}
	for caseName := range hashingCacheCases {
		for _, code := range hashingCacheNativeFixtureCases[caseName] {
			consumer := hashingCacheNativeFixtureReaders[code]
			if language != "all" && consumer.language != language {
				continue
			}
			if !available[consumer.name] {
				return nil, nil, fmt.Errorf("hashing-cache fixture %q consumer %q is missing from discovered packages", caseName, consumer.name)
			}
			changed[consumer.name] = true
		}
	}
	for caseName := range validationCases {
		for _, code := range validationNativeFixtureCases[caseName] {
			consumer := validationNativeFixtureReaders[code]
			if language != "all" && consumer.language != language {
				continue
			}
			if !available[consumer.name] {
				return nil, nil, fmt.Errorf("validation fixture %q consumer %q is missing from discovered packages", caseName, consumer.name)
			}
			changed[consumer.name] = true
		}
	}
	for caseName := range planCases {
		for _, code := range planNativeFixtureCases[caseName] {
			consumer := planNativeFixtureReaders[code]
			if language != "all" && consumer.language != language {
				continue
			}
			if !available[consumer.name] {
				return nil, nil, fmt.Errorf("plan fixture %q consumer %q is missing from discovered packages", caseName, consumer.name)
			}
			changed[consumer.name] = true
		}
	}
	seedSourceConsumers := func(consumers []struct{ name, language string }, family string) error {
		for _, consumer := range consumers {
			if language != "all" && consumer.language != language {
				continue
			}
			if !available[consumer.name] {
				return fmt.Errorf("source-collection %s fixture consumer %q is missing from discovered packages", family, consumer.name)
			}
			changed[consumer.name] = true
		}
		return nil
	}
	for _, family := range []struct {
		name      string
		consumers []struct{ name, language string }
	}{
		{"local", sourceCollectionLocalFixtureConsumers},
		{"repository", sourceCollectionRepositoryFixtureConsumers},
		{"shared-input", sourceCollectionSharedInputFixtureConsumers},
	} {
		if sourceFixtureFamilies[family.name] {
			if err := seedSourceConsumers(family.consumers, family.name); err != nil {
				return nil, nil, err
			}
		}
	}
	return changed, withoutRoots(local, changed), nil
}

func buildVariantApplies(base, goos string) bool {
	switch base {
	case "BUILD":
		return true
	case "BUILD_windows":
		return goos == "windows"
	case "BUILD_mac":
		return goos == "darwin"
	case "BUILD_linux":
		return goos == "linux"
	case "BUILD_mac_and_linux":
		return goos == "darwin" || goos == "linux"
	default:
		return false
	}
}

func graphEdges(graph *directedgraph.Graph) [][2]string {
	var edges [][2]string
	if graph == nil {
		return edges
	}
	for _, node := range graph.Nodes() {
		successors, err := graph.Successors(node)
		if err != nil {
			continue
		}
		for _, successor := range successors {
			edges = append(edges, [2]string{node, successor})
		}
	}
	return edges
}

// affectedForGraph is affectedForGraphWithTriggers without any Cargo
// dev-dependency triggers: the pure graph closure plus prerequisites.
func affectedForGraph(
	graph *directedgraph.Graph,
	changedPackageRoots map[string]bool,
	fallback map[string]bool,
	force bool,
) map[string]bool {
	return affectedForGraphWithTriggers(graph, nil, changedPackageRoots, fallback, force)
}

// affectedForGraphWithTriggers computes one platform's affected set:
//
//	closure  = graph.AffectedNodes(changed)          — changed + dependents
//	closure ∪= triggers[a] for every a in closure    — dev-dependents, ONE hop
//	affected = closure + its prerequisites
//
// force means "everything" (nil); a nil change list means Git gave no answer,
// so the caller's fallback stands; an empty one selects nothing.
func affectedForGraphWithTriggers(
	graph *directedgraph.Graph,
	triggers resolver.TestTriggers,
	changedPackageRoots map[string]bool,
	fallback map[string]bool,
	force bool,
) map[string]bool {
	if force {
		return nil
	}
	if changedPackageRoots == nil {
		return fallback
	}
	if len(changedPackageRoots) == 0 {
		return map[string]bool{}
	}
	affected := withDevDependents(graph.AffectedNodes(changedPackageRoots), triggers)
	return expandAffectedSetWithPrereqs(graph, affected)
}

// packageImpactForPlatform answers the narrower CI question: which packages
// changed, depend on changed packages, or directly consume changed repository
// inputs? Prerequisites added solely to make a fresh BUILD worker runnable are
// intentionally absent. This is distinct from affectedForGraphWithTriggers,
// whose result must remain prerequisite-closed for scheduling and hashing.
func packageImpactForPlatform(
	graph *directedgraph.Graph,
	triggers resolver.TestTriggers,
	changed map[string]bool,
	consumers map[string]bool,
	local map[string]bool,
) map[string]bool {
	impact := withDevDependents(graph.AffectedNodes(changed), triggers)
	for name := range consumers {
		impact[name] = true
	}
	for name := range local {
		impact[name] = true
	}
	return impact
}

// withDevDependents adds, for every package in a build closure, the packages
// whose Cargo.toml dev-depends on it (resolver.TestTriggers). Their tests
// link something that changed, so they must re-run.
//
// It is applied exactly once, to the closure and nothing else:
//
//   - not transitively — a dev-dependent's library did not change, so its own
//     dependents (and its own dev-dependents) have nothing new to test, and a
//     dev-dependency cycle (A dev-depends on B, B depends on A) cannot loop;
//   - not to prerequisites — expandAffectedSetWithPrereqs runs AFTER this, and
//     the packages it adds are scheduled only so a fresh runner can build,
//     not because they changed.
//
// The input set is not modified; a nil set ("everything") stays nil.
func withDevDependents(closure map[string]bool, triggers resolver.TestTriggers) map[string]bool {
	if closure == nil || len(triggers) == 0 {
		return closure
	}
	union := make(map[string]bool, len(closure))
	for name := range closure {
		union[name] = true
	}
	for name := range closure {
		for _, dependent := range triggers.Dependents(name) {
			union[dependent] = true
		}
	}
	return union
}

// planClosedLanguage is -plan-closed-language for the current run ("" = off).
// A package-level variable, like shardWeights, so emitBuildPlan's many callers
// keep their signature.
var planClosedLanguage string

// planPlatforms are the runner platforms a build plan carries state for.
var planPlatforms = []string{"linux", "darwin", "windows"}

// restrictEdges keeps the edges whose both ends are in keep.
func restrictEdges(edges [][2]string, keep map[string]bool) [][2]string {
	var kept [][2]string
	for _, edge := range edges {
		if keep[edge[0]] && keep[edge[1]] {
			kept = append(kept, edge)
		}
	}
	return kept
}

// restrictAffected intersects an affected set with keep.  A nil set means
// "everything is affected" and stays nil: the plan's package list is already
// the restriction.
func restrictAffected(affected, keep map[string]bool) map[string]bool {
	if affected == nil {
		return nil
	}
	out := make(map[string]bool, len(affected))
	for name := range affected {
		if keep[name] {
			out[name] = true
		}
	}
	return out
}

func affectedListFromSet(affectedSet map[string]bool) []string {
	if affectedSet == nil {
		return nil
	}
	affected := make([]string, 0, len(affectedSet))
	for name := range affectedSet {
		affected = append(affected, name)
	}
	sort.Strings(affected)
	return affected
}

// run contains the actual logic, separated from main() so we can
// return an exit code cleanly.
// reportGitDiffFailure explains, loudly, that change detection has failed and
// what the fallback costs. The fallback is the hash-based cache, and on a
// fresh CI runner that cache is empty, so the run selects EVERY package: a
// pull request that should take minutes takes hours. That is the safe answer
// when we genuinely cannot see the diff, but it must never be quiet, or a
// broken checkout (missing base ref, shallow history) looks exactly like a
// very large change.
//
// With annotate set (GitHub Actions) it also writes a ::warning:: workflow
// command to annotations (standard output, where the runner reads them), so the failure shows on the run summary rather than only deep in
// a job log. The annotation text is flattened to one line, and '%', '\r' and
// '\n' are escaped as the workflow-command syntax requires, so git's stderr
// cannot end the annotation early or inject a second command. The log line
// above it is not a command, so there the outside text is made inert (package
// logtext).
func reportGitDiffFailure(w, annotations io.Writer, annotate bool, diffBase string, err error) {
	fmt.Fprintf(w, "ERROR: Git diff against %s failed: %v\n", logtext.Inert(diffBase), logtext.Inert(err.Error()))
	fmt.Fprintln(w, "Git diff unavailable — falling back to hash-based cache. On a runner without a warm cache this rebuilds and re-tests EVERY package.")
	if annotate {
		message := fmt.Sprintf("git diff against %s failed (%v); falling back to the hash-based cache, which selects every package on a fresh runner", diffBase, err)
		fmt.Fprintf(annotations, "::warning title=build-tool change detection failed::%s\n", escapeWorkflowCommandData(message))
	}
}

// escapeWorkflowCommandData escapes a GitHub Actions workflow-command message
// ('%' first, so the escapes it introduces are not escaped again).
func escapeWorkflowCommandData(message string) string {
	return strings.NewReplacer("%", "%25", "\r", "%0D", "\n", "%0A").Replace(message)
}

func run() int {
	return runWithPackageHasher(hasher.HashPackage)
}

func formatHashPackageError(packageName string) string {
	return fmt.Sprintf("Error: HASH_PACKAGE_FAILED %q", packageName)
}

// hashPackagesAndDependencies first hashes every package, then hashes each
// package's graph closure. Keeping these passes separate ensures a package
// encountered early in repository order never observes an absent hash for a
// dependency encountered later.
func hashPackagesAndDependencies(
	packages []discovery.Package,
	graph *directedgraph.Graph,
	hashPackage func(discovery.Package) (string, error),
) (map[string]string, map[string]string, string, error) {
	packageHashes := make(map[string]string, len(packages))
	for _, pkg := range packages {
		packageHash, err := hashPackage(pkg)
		if err != nil {
			return nil, nil, pkg.Name, err
		}
		packageHashes[pkg.Name] = packageHash
	}

	depsHashes := make(map[string]string, len(packages))
	for _, pkg := range packages {
		depsHash, err := hasher.HashDeps(pkg.Name, graph, packageHashes)
		if err != nil {
			return nil, nil, pkg.Name, err
		}
		depsHashes[pkg.Name] = depsHash
	}
	return packageHashes, depsHashes, "", nil
}

// cacheHashPackages hashes selected execution roots and their transitive
// providers. A known affected set bounds the roots, while a nil set retains
// the full cache-fallback or forced-build behavior.
func cacheHashPackages(
	execution, universe []discovery.Package,
	graph *directedgraph.Graph,
	affectedSet map[string]bool,
) ([]discovery.Package, error) {
	selected := make(map[string]bool)
	queue := make([]string, 0, len(execution))
	for _, pkg := range execution {
		if affectedSet != nil && !affectedSet[pkg.Name] {
			continue
		}
		if !selected[pkg.Name] {
			selected[pkg.Name] = true
			queue = append(queue, pkg.Name)
		}
	}
	for len(queue) > 0 {
		name := queue[0]
		queue = queue[1:]
		if graph == nil {
			continue
		}
		predecessors, err := graph.Predecessors(name)
		if err != nil {
			return nil, err
		}
		for _, predecessor := range predecessors {
			if !selected[predecessor] {
				selected[predecessor] = true
				queue = append(queue, predecessor)
			}
		}
	}
	packages := make([]discovery.Package, 0, len(selected))
	for _, pkg := range universe {
		if selected[pkg.Name] {
			packages = append(packages, pkg)
		}
	}
	return packages, nil
}

// shardWeights holds the measured per-package durations from -shard-weights,
// or nil for sharding v1. It is process state set once by
// runWithPackageHasher, like executor.PruneLeafCargoTargets, so that the
// several places that compute shards all read the same choice.
var shardWeights *plan.ShardWeights

const (
	csharpSourceInventoryPage      = 256
	csharpSourceInventoryEntries   = 100_000
	csharpSourceInventoryPathBytes = 4096
	csharpSourceInventoryPathTotal = 32 * 1024 * 1024
)

func discoverCSharpBoardVMSourceFiles(repoRoot string) ([]hasher.BoundedRepositoryFile, error) {
	root := filepath.Join(repoRoot, "code/packages/csharp/test-bootstrap")
	rootInfo, err := os.Lstat(root)
	if err != nil || !rootInfo.IsDir() || rootInfo.Mode()&os.ModeSymlink != 0 {
		return nil, fmt.Errorf("C# source package root is not stable")
	}
	budget := struct {
		entries, pathBytes int
	}{}
	files := make([]hasher.BoundedRepositoryFile, 0)
	type pendingDirectory struct {
		path, relative string
	}
	queue := []pendingDirectory{{path: root}}
	for next := 0; next < len(queue); next++ {
		directory, relative := queue[next].path, queue[next].relative
		before, err := os.Lstat(directory)
		if err != nil || !before.IsDir() || before.Mode()&os.ModeSymlink != 0 {
			return nil, fmt.Errorf("C# source directory is not stable")
		}
		handle, err := os.Open(directory)
		if err != nil {
			return nil, err
		}
		for {
			batch, readErr := handle.ReadDir(csharpSourceInventoryPage)
			for _, entry := range batch {
				budget.entries++
				if budget.entries > csharpSourceInventoryEntries {
					_ = handle.Close()
					return nil, fmt.Errorf("C# source tree has too many entries")
				}
				name := entry.Name()
				childRelative := name
				if relative != "" {
					childRelative = relative + "/" + name
				}
				childPath := filepath.Join(directory, name)
				info, statErr := os.Lstat(childPath)
				if statErr != nil || info.Mode()&os.ModeSymlink != 0 {
					_ = handle.Close()
					return nil, fmt.Errorf("C# source tree contains an unstable link")
				}
				fullRelative := "code/packages/csharp/test-bootstrap/" + filepath.ToSlash(childRelative)
				if len(fullRelative) > csharpSourceInventoryPathBytes ||
					budget.pathBytes > csharpSourceInventoryPathTotal-len(fullRelative) {
					_ = handle.Close()
					return nil, fmt.Errorf("C# source paths exceed their limit")
				}
				budget.pathBytes += len(fullRelative)
				if info.IsDir() {
					if strings.HasPrefix(name, ".") || (relative == "" && csharpRootExcluded(name)) {
						continue
					}
					queue = append(queue, pendingDirectory{path: childPath, relative: childRelative})
					continue
				}
				if !info.Mode().IsRegular() {
					_ = handle.Close()
					return nil, fmt.Errorf("C# source tree contains a special file")
				}
				if isCSharpTestBootstrapSource(fullRelative) {
					files = append(files, hasher.BoundedRepositoryFile{Path: fullRelative, Info: info})
				}
			}
			if readErr != nil {
				if readErr != io.EOF {
					_ = handle.Close()
					return nil, readErr
				}
				break
			}
			if len(batch) == 0 {
				break
			}
		}
		after, statErr := os.Lstat(directory)
		closeErr := handle.Close()
		if statErr != nil || closeErr != nil || !sameCSharpFileSnapshot(before, after) {
			return nil, fmt.Errorf("C# source directory changed while reading")
		}
	}
	sort.Slice(files, func(i, j int) bool {
		return files[i].Path < files[j].Path
	})
	return files, nil
}

func csharpRootExcluded(name string) bool {
	var lower strings.Builder
	for _, r := range name {
		if r >= 'A' && r <= 'Z' {
			r += 'a' - 'A'
		}
		lower.WriteRune(r)
	}
	switch lower.String() {
	case "tests", "cli", "bin", "obj":
		return true
	default:
		return false
	}
}

func sameCSharpFileSnapshot(before, after os.FileInfo) bool {
	return before != nil && after != nil && os.SameFile(before, after) &&
		before.Mode() == after.Mode() && before.Size() == after.Size() && before.ModTime().Equal(after.ModTime())
}

func sameCSharpSourceInventory(before, after []hasher.BoundedRepositoryFile) bool {
	if len(before) != len(after) {
		return false
	}
	for i := range before {
		if before[i].Path != after[i].Path || !sameCSharpFileSnapshot(before[i].Info, after[i].Info) {
			return false
		}
	}
	return true
}

func hashPackageWithRepositoryInputs(
	pkg discovery.Package,
	repoRoot string,
	fallback func(discovery.Package) (string, error),
) (string, error) {
	if pkg.Name == "csharp/board-vm-protocol" {
		bounded, err := discoverCSharpBoardVMSourceFiles(repoRoot)
		if err != nil {
			return "", err
		}
		hash, err := hasher.HashPackageWithRepositoryInputsAndTreesAndBoundedFiles(
			pkg, repoRoot, csharpBoardVMProtocolStaticInputPaths(), bounded, nil,
		)
		if err != nil {
			return "", err
		}
		after, err := discoverCSharpBoardVMSourceFiles(repoRoot)
		if err != nil || !sameCSharpSourceInventory(bounded, after) {
			return "", fmt.Errorf("C# source inventory changed while hashing")
		}
		return hash, nil
	}
	if pkg.Name == "rust/board-vm-bluetooth" {
		return hashBoardVMBluetoothWithOptionalRefusals(pkg, repoRoot, hasher.HashPackageWithRepositoryInputsBoundedAndMemoryFiles)
	}
	switch pkg.Name {
	case "rust/board-vm-ir":
		return hasher.HashPackageWithRepositoryInputsAndTrees(pkg, repoRoot,
			repositoryFileInputsExcludingTrees(boardVMIREvidencePaths, boardVMIREvidenceTreePaths), boardVMIREvidenceTreePaths)
	case "rust/warrant-grammar":
		staticFiles := repositoryFileInputsExcludingTrees(warrantGrammarPaths, warrantGrammarTreePaths)
		before, err := discoverWarrantGrammarReaderInputs(repoRoot)
		if err != nil {
			return "", fmt.Errorf("discover Warrant grammar reader inputs: %w", err)
		}
		readerSet := make(map[string]struct{}, len(before.files))
		for _, file := range before.files {
			readerSet[file] = struct{}{}
		}
		staticWithoutReaderFiles := make([]string, 0, len(staticFiles))
		for _, file := range staticFiles {
			if _, readerFile := readerSet[file]; !readerFile {
				staticWithoutReaderFiles = append(staticWithoutReaderFiles, file)
			}
		}
		boundedFiles := make([]hasher.BoundedRepositoryFile, 0, len(before.files))
		for _, file := range before.files {
			boundedFiles = append(boundedFiles, hasher.BoundedRepositoryFile{Path: file, Info: before.fileInfo[file]})
		}
		hash, err := hasher.HashPackageWithRepositoryInputsAndTreesAndBoundedFiles(
			pkg, repoRoot, staticWithoutReaderFiles, boundedFiles, warrantGrammarTreePaths)
		if err != nil {
			return "", err
		}
		after, err := discoverWarrantGrammarReaderInputs(repoRoot)
		if err != nil || !sameWarrantGrammarReaderInventory(before, after) {
			return "", fmt.Errorf("Warrant grammar reader inventory changed while hashing")
		}
		return hash, nil
	case "rust/board-vm-protocol":
		return hasher.HashPackageWithRepositoryInputsAndTrees(pkg, repoRoot,
			repositoryFileInputsExcludingTrees(boardVMProtocolEvidencePaths, boardVMProtocolEvidenceTreePaths), boardVMProtocolEvidenceTreePaths)
	case "rust/fixed-point":
		return hasher.HashPackageWithRepositoryInputs(pkg, repoRoot, fixedPointInputPaths)
	case "rust/ca-assurance-report":
		return hasher.HashPackageWithRepositoryInputsAndTrees(pkg, repoRoot,
			caAssuranceReporterFileInputs(), caAssuranceReporterTreeInputs())
	case "rust/warrant-ir":
		return hasher.HashPackageWithRepositoryInputsAndTrees(pkg, repoRoot, fixedPointWarrantIRFileInputs, fixedPointWarrantIRTreePaths)
	case "wasm/unix-history-simulator":
		return hasher.HashPackageWithRepositoryInputsAndTrees(pkg, repoRoot,
			repositoryInputsForPackage(pkg.Name), repositoryInputTreesForPackage(pkg.Name))
	}
	if inputs := repositoryInputsForPackage(pkg.Name); len(inputs) > 0 {
		return hasher.HashPackageWithRepositoryInputs(pkg, repoRoot, inputs)
	}
	return fallback(pkg)
}

// checkoutReader is the wiring between the pure selection code and the checkout
// on disk: it reads one repository-relative file below repoRoot.
func checkoutReader(repoRoot string) repositoryReader {
	return func(path string) ([]byte, error) {
		return buildfile.Read(repoRoot, path, buildfile.MaxBytes)
	}
}

// The files the tool's own flags name (the build cache, the CI gate registry,
// the shard weights, the build plan) usually live in the checkout, where a
// pull request chooses what is there. boundaryOf says which directory bounds
// the use of such a path, and what the path is called inside it.
//
// It goes by where the path's directory really is, not by how it is spelled:
// both it and the repository root have their symlinks resolved, and "inside"
// means that one of the directory's ancestors is the very same directory as
// the root (which also sees through letter case on a case-insensitive disk).
//
//	directory resolves...   boundary
//	----------------------  ----------------------------------------------------
//	inside the repository   the repository
//	outside it              that directory: a place the operator chose, unless
//	                        the path as written goes through the repository, in
//	                        which case a link in the checkout led it out and it
//	                        is refused
//
// So with a committed "esc -> /elsewhere", both /repo/esc/plan.json and
// /alias-of-repo/esc/plan.json are refused. (What this cannot see is a link
// outside the repository that points at such a committed link: only someone
// who can already write outside the checkout can make one.)
func boundaryOf(repoRoot, path string) (root, name string, err error) {
	absolute, err := filepath.Abs(path)
	if err != nil {
		return "", "", err
	}
	realRoot, err := filepath.EvalSymlinks(repoRoot)
	if err != nil {
		return "", "", err
	}
	rootInfo, err := os.Stat(realRoot)
	if err != nil {
		return "", "", err
	}
	parent, base := filepath.Dir(absolute), filepath.Base(absolute)
	resolved, err := filepath.EvalSymlinks(parent)
	if err != nil {
		return "", "", err
	}
	if below, inside := pathBelow(rootInfo, resolved); inside {
		return realRoot, filepath.Join(below, base), nil
	}
	for dir := parent; ; dir = filepath.Dir(dir) {
		ancestor, err := filepath.EvalSymlinks(dir)
		if err != nil {
			return "", "", err
		}
		if _, inside := pathBelow(rootInfo, ancestor); inside {
			return "", "", errors.New("refusing " + path + ": a link under the repository root leads outside it")
		}
		if filepath.Dir(dir) == dir {
			return resolved, base, nil
		}
	}
}

// pathBelow reports whether dir, which has no symlinks in it, is the directory
// rootInfo describes or lies under it, and if so where below it.
func pathBelow(rootInfo fs.FileInfo, dir string) (below string, inside bool) {
	for {
		if info, err := os.Stat(dir); err == nil && os.SameFile(info, rootInfo) {
			return below, true
		}
		up := filepath.Dir(dir)
		if up == dir {
			return "", false
		}
		below, dir = filepath.Join(filepath.Base(dir), below), up
	}
}

// boundedFiles reads only a regular file of at most maxBytes.
func boundedFiles(repoRoot string) func(path string, maxBytes int) ([]byte, error) {
	return func(path string, maxBytes int) ([]byte, error) {
		root, name, err := boundaryOf(repoRoot, path)
		if err != nil {
			return nil, err
		}
		return buildfile.Read(root, name, maxBytes)
	}
}

// replacedFiles replaces a file without following a link (buildfile.Write). A
// file that was not there gets perm.
func replacedFiles(repoRoot string, perm fs.FileMode) func(path string, data []byte) error {
	return func(path string, data []byte) error {
		root, name, err := boundaryOf(repoRoot, path)
		if err != nil {
			return err
		}
		return buildfile.Write(root, name, data, perm)
	}
}

func runWithPackageHasher(hashPackage func(discovery.Package) (string, error)) int {
	// CLI flags — using Go's standard flag package.
	root := flag.String("root", "", "Repo root directory (auto-detect from .git)")
	force := flag.Bool("force", false, "Rebuild everything regardless of cache")
	dryRun := flag.Bool("dry-run", false, "Show what would build without executing")
	jobs := flag.Int("jobs", runtime.NumCPU(), "Max parallel jobs")
	language := flag.String("language", "all", "Filter to a canonical package language or all")
	diffBase := flag.String("diff-base", "origin/main", "Git ref to diff against for change detection (default: origin/main)")
	cacheFile := flag.String("cache-file", ".build-cache.json", "Path to cache file (fallback when git diff unavailable)")
	detectLanguages := flag.Bool("detect-languages", false, "Output which language toolchains are needed based on git diff, then exit")
	emitPlan := flag.String("emit-plan", "", "Write build plan JSON to this path (used by CI detect job)")
	closedLanguage := flag.String("plan-closed-language", "", "With -emit-plan only: emit just the packages of this language whose transitive prerequisites are all of this language (see plan_language.go); -language keeps its meaning")
	planFile := flag.String("plan-file", "", "Read build plan JSON, skip discovery/resolution/diff (used by CI build job)")
	shardCount := flag.Int("shard-count", 0, "Split emitted build plans into this many CI shards")
	shardIndex := flag.Int("shard-index", -1, "Run only the selected shard from a build plan")
	prShardWorker := flag.Bool("pr-shard-worker", false, "Require and execute one validated adaptive incremental PR shard")
	adaptivePRSharding := flag.Bool("adaptive-pr-sharding", false, "Opt into evidence-bounded Linux and Windows incremental PR sharding while emitting a build plan")
	emitShardMatrix := flag.Bool("emit-shard-matrix", false, "Output build_shards JSON for GitHub Actions matrix expansion")
	shardWeightsPath := flag.String("shard-weights", "", "Measured per-package durations (ci-package-durations-v1 JSON, repo-relative or absolute); selects locality-aware sharding v2")
	ciGates := flag.String("ci-gates", cigates.DefaultRegistryPath, "CI gate registry (repo-relative) used to decide which Actions jobs this change needs; empty disables gating")
	validateBuildFiles := flag.Bool("validate-build-files", true, "Validate BUILD files against inferred dependency metadata and fail on mismatches")
	pruneLeafTargets := flag.Bool("prune-leaf-targets", false, "Delete a package's own Cargo target/ and npm node_modules/ once it has built, when no package depends on it (CI disk budget; X-7)")
	emitKilnGraph := flag.String("emit-kiln-graph", "", "Write the kiln-legacy-graph/1 export (every package, all OSes; implies -force and -language all) to this path, then exit")
	clippy := flag.Bool("clippy", false, "For Rust packages, run `cargo clippy --all-targets -- -D warnings` before the BUILD commands and fail the package on any clippy warning")
	execWrapperFlag := flag.String("exec-wrapper", "", "JSON array of strings: a prefix for every BUILD step's command, run as `wrapper... sh -c <line>` with KILN_ACTION, KILN_STEP and KILN_STEP_COUNT in the wrapper's environment (Kiln tracing; incompatible with -clippy and -prune-leaf-targets)")
	emitKilnSteps := flag.String("emit-kiln-steps", "", "With -emit-kiln-graph only: also write the kiln-legacy-steps/1 export (the lines executor.EffectiveStepLines returns for this OS, per package) to this path, from the same discovery pass")
	emitResults := flag.String("emit-results", "", "After the run, write the kiln-legacy-results/1 record (status and step counts per package) to this path")
	showSuccessOutput := flag.String("show-success-output", "", "Print captured stdout and stderr for one exact package after the report, only when it built successfully")

	commandTimeout := flag.Duration("command-timeout", executor.DefaultCommandTimeout, "Kill any single BUILD command that runs longer than this (Go duration, e.g. 90m); 0 disables. The package fails and the message names the command")

	// The clean-checkout consumer check (CI-S26, entry_consumers.go).
	cleanMode := flag.Bool("clean-consumers", false, "DESTRUCTIVE: run the consumers of TypeScript packages whose entry points changed since -diff-base, each after removing every untracked and ignored file from the TypeScript package directories (with -dry-run: only select and report)")
	consumerAll := flag.Bool("consumer-all", false, "With -clean-consumers: run every TypeScript BUILD that has an in-repo dependency")
	consumerSeed := flag.String("consumer-sample-seed", "0", "With -clean-consumers: digits that order the sample")
	consumerCap := flag.Int("consumer-cap", 30, "With -clean-consumers: most consumers in a sample; 0 is no limit")
	consumerBudget := flag.Int("consumer-budget-seconds", 900, "With -clean-consumers: most measured seconds in a sample; 0 is no limit")
	consumerShard := flag.String("consumer-shard", "", "With -clean-consumers: run shard i/n (1-based) of the selection")
	consumerBaseline := flag.String("consumer-baseline-root", "", "With -clean-consumers: a second checkout at the merge base, used to tell new failures from old ones")
	consumerReport := flag.String("consumer-report", "", "With -clean-consumers: write the markdown report here")

	flag.Parse()

	if *commandTimeout < 0 {
		fmt.Fprintf(os.Stderr, "Error: -command-timeout must not be negative (got %s); use 0 to disable.\n", *commandTimeout)
		return 1
	}
	if *prShardWorker && *planFile == "" {
		fmt.Fprintln(os.Stderr, "Error: -pr-shard-worker requires -plan-file.")
		return 1
	}
	if *prShardWorker && *shardIndex < 0 {
		fmt.Fprintln(os.Stderr, "Error: -pr-shard-worker requires a non-negative -shard-index.")
		return 1
	}
	if *prShardWorker && *language != "all" {
		fmt.Fprintln(os.Stderr, "Error: -pr-shard-worker requires -language all.")
		return 1
	}
	if *prShardWorker && *force {
		fmt.Fprintln(os.Stderr, "Error: -pr-shard-worker cannot be combined with -force.")
		return 1
	}
	if *prShardWorker && (*dryRun || *emitPlan != "" || *detectLanguages || *emitKilnGraph != "" || *emitKilnSteps != "") {
		fmt.Fprintln(os.Stderr, "Error: -pr-shard-worker cannot be combined with plan-emission or language-detection modes.")
		return 1
	}
	if *adaptivePRSharding && *emitPlan == "" {
		fmt.Fprintln(os.Stderr, "Error: -adaptive-pr-sharding is only valid with -emit-plan.")
		return 1
	}

	// -exec-wrapper and -emit-results (KILN04 section 4.3).
	var execWrapper []string
	flagGiven := map[string]bool{}
	flag.Visit(func(f *flag.Flag) { flagGiven[f.Name] = true })
	if flagGiven["exec-wrapper"] {
		var werr error
		execWrapper, werr = parseExecWrapper(*execWrapperFlag)
		if werr != nil {
			fmt.Fprintf(os.Stderr, "Error: %v\n", werr)
			return 1
		}
		if *clippy || *pruneLeafTargets {
			fmt.Fprintln(os.Stderr, "Error: -exec-wrapper cannot be combined with -clippy or -prune-leaf-targets (recording needs both off).")
			return 1
		}
		if execWrapper, werr = resolveExecWrapper(execWrapper); werr != nil {
			fmt.Fprintf(os.Stderr, "Error: %v\n", werr)
			return 1
		}
	}
	// Step 1: Find the repo root.
	repoRoot := *root
	if repoRoot == "" {
		repoRoot = findRepoRoot("")
		if repoRoot == "" {
			fmt.Fprintln(os.Stderr, "Error: Could not find repo root (.git directory).")
			fmt.Fprintln(os.Stderr, "Use -root to specify the repo root.")
			return 1
		}
	}

	repoRoot, err := filepath.Abs(repoRoot)
	if err != nil {
		fmt.Fprintf(os.Stderr, "Error: %v\n", err)
		return 1
	}

	if flagGiven["emit-results"] {
		if *emitResults == "" {
			fmt.Fprintln(os.Stderr, "Error: -emit-results needs a path.")
			return 1
		}
		// Remove any older file now: a missing file then means "this run
		// did not complete", never a stale record from an earlier run.
		if rerr := removeOldOutput(repoRoot, *emitResults); rerr != nil {
			fmt.Fprintf(os.Stderr, "Error: -emit-results: %v\n", logtext.Inert(rerr.Error()))
			return 1
		}
	}

	// -emit-kiln-steps rides on the graph export (see kiln_steps.go): the
	// two files must come from one discovery pass, before any BUILD runs.
	if flagGiven["emit-kiln-steps"] {
		if *emitKilnSteps == "" {
			fmt.Fprintln(os.Stderr, "Error: -emit-kiln-steps needs a path.")
			return 1
		}
		if *emitKilnGraph == "" {
			fmt.Fprintln(os.Stderr, "Error: -emit-kiln-steps is only valid together with -emit-kiln-graph (the two exports must come from one discovery pass).")
			return 1
		}
		if samePath(*emitKilnGraph, *emitKilnSteps) {
			// Both writers are atomic renames: with one path the second
			// would silently replace the first.
			fmt.Fprintln(os.Stderr, "Error: -emit-kiln-steps and -emit-kiln-graph name the same file.")
			return 1
		}
		// Remove an older file now, as -emit-results does: a missing file
		// then means "this run did not finish", never a stale export.
		if rerr := removeOldOutput(repoRoot, *emitKilnSteps); rerr != nil {
			fmt.Fprintf(os.Stderr, "Error: -emit-kiln-steps: %v\n", logtext.Inert(rerr.Error()))
			return 1
		}
	}

	// -plan-closed-language is an opt-in selection of what -emit-plan writes.
	// Anywhere else it would silently do nothing, so refuse it loudly.
	planClosedLanguage = ""
	if *closedLanguage != "" {
		if *emitPlan == "" {
			fmt.Fprintln(os.Stderr, "Error: -plan-closed-language is only valid with -emit-plan.")
			return 1
		}
		if *closedLanguage == "all" {
			fmt.Fprintln(os.Stderr, "Error: -plan-closed-language needs one concrete language; omit it to emit the whole plan.")
			return 1
		}
		planClosedLanguage = *closedLanguage
	}

	// -emit-kiln-graph describes the whole repository, not a diff or a
	// language slice (see kiln_graph.go): it implies -force and -language all.
	if *emitKilnGraph != "" {
		if *planFile != "" {
			fmt.Fprintln(os.Stderr, "Error: -emit-kiln-graph cannot be combined with -plan-file (it needs full discovery).")
			return 1
		}
		*force = true
		*language = "all"
	}

	// The one git every git question of this run uses: resolved once, as
	// an absolute path with symlinks resolved, refused if it lies inside
	// the repository, and run with an environment built from nothing
	// (change_source.go, issue #22197). The zero value means "no
	// trustworthy git": detection falls back and the validators fail.
	hostGit := newHostGit(repoRoot)
	basePackageHasher := hashPackage
	hashPackage = func(pkg discovery.Package) (string, error) {
		return hashPackageWithRepositoryInputs(pkg, repoRoot, basePackageHasher)
	}

	consumerFlag := ""
	for name := range flagGiven {
		if strings.HasPrefix(name, "consumer-") {
			consumerFlag = name
		}
	}
	if *cleanMode {
		if *planFile != "" || *emitPlan != "" || *detectLanguages || *emitKilnGraph != "" || *force {
			io.WriteString(os.Stderr, msgConsumerExclusive)
			return 2
		}
		return runCleanConsumers(repoRoot, hostGit, consumerOptions{
			all: *consumerAll, dryRun: *dryRun, seed: *consumerSeed, capCount: *consumerCap,
			budget: *consumerBudget, shard: *consumerShard, baselineRoot: *consumerBaseline,
			report: *consumerReport, diffBase: *diffBase, weights: *shardWeightsPath,
			timeout: *commandTimeout,
		}, os.Stdout, os.Stderr)
	}
	if consumerFlag != "" {
		io.WriteString(os.Stderr, "Error: -"+consumerFlag+msgConsumerNeedsMode)
		return 2
	}

	// The build starts from the code/ directory inside the repo root.
	codeRoot := filepath.Join(repoRoot, "code")
	if info, err := os.Stat(codeRoot); err != nil || !info.IsDir() {
		fmt.Fprintf(os.Stderr, "Error: %s does not exist or is not a directory.\n", codeRoot)
		return 1
	}

	// Measured shard weights. Asking for them and not getting them is an
	// error, not a quiet return to sharding v1 (see plan.LoadShardWeights).
	shardWeights = nil
	if *shardWeightsPath != "" {
		weightsPath := *shardWeightsPath
		if !filepath.IsAbs(weightsPath) {
			weightsPath = filepath.Join(repoRoot, filepath.FromSlash(weightsPath))
		}
		shardWeights, err = plan.LoadShardWeights(weightsPath, boundedFiles(repoRoot))
		if err != nil {
			fmt.Fprintf(os.Stderr, "Error loading shard weights %s: %v\n", *shardWeightsPath, logtext.Inert(err.Error()))
			return 1
		}
	}

	// ── Plan-based execution path ─────────────────────────────────
	//
	// When --plan-file is set, we skip the expensive discovery/resolution/
	// git-diff steps (1-5) and reconstruct state from a pre-computed plan.
	// This is used by CI build jobs that receive a plan artifact from the
	// detect job.

	var packages []discovery.Package
	// The complete platform-specific package set feeds dependency resolution,
	// fallback cache hashes, and changed-root classification. Execution may
	// narrow packages later (for example with -language typescript), but those
	// filters must not erase providers from the persisted dependency hash.
	var cachePackages []discovery.Package
	// Every package on this platform, before any shard or language filter.
	var knownPackages []discovery.Package
	var graph *directedgraph.Graph
	// Cargo dev-dependency triggers, applied one hop past the graph closure.
	// Plan-file runs leave it nil: their affected set already includes them.
	var testTriggers resolver.TestTriggers
	// Every discovered package, before the -language filter.
	var triggerKnown []discovery.Package
	var affectedSet map[string]bool
	var changedPackageRoots map[string]bool
	var changedFilesForPlan []string
	var changeStatusesForPlan gitdiff.ChangeStatuses
	ciToolchains := make(map[string]bool)
	usedPlan := false

	if *planFile != "" {
		bp, err := plan.Read(*planFile, boundedFiles(repoRoot))
		if err != nil {
			if *prShardWorker {
				fmt.Fprintf(os.Stderr, "Error: PR shard worker could not read plan file %s: %v\n", *planFile, logtext.Inert(err.Error()))
				return 1
			}
			fmt.Fprintf(os.Stderr, "Warning: could not read plan file %s: %v\n", *planFile, logtext.Inert(err.Error()))
			fmt.Fprintln(os.Stderr, "Falling back to normal discovery flow")
		} else {
			// Reconstruct packages from plan entries.
			packages = make([]discovery.Package, len(bp.Packages))
			for i, pe := range bp.Packages {
				packages[i] = discovery.Package{
					Name:          pe.Name,
					Path:          filepath.Join(repoRoot, filepath.FromSlash(pe.RelPath)),
					BuildCommands: pe.BuildCommands,
					Language:      pe.Language,
					IsStarlark:    pe.IsStarlark,
					// The plan is a file: escape its text again on the way in.
					EvalError:    logtext.Inert(pe.EvalError),
					DeclaredSrcs: pe.DeclaredSrcs,
					DeclaredDeps: pe.DeclaredDeps,
					Root:         repoRoot,
				}

				// Re-read the platform-appropriate BUILD file for this package.
				// The plan's BuildCommands were generated on the detect job's OS
				// (typically Linux) and may contain shell syntax that doesn't
				// work on Windows (e.g., 2>/dev/null, shell quoting). By re-reading
				// the BUILD file for the current platform, we get the correct
				// commands for this runner's OS.
				//
				// Skip this for Starlark packages: their commands come from
				// Starlark evaluation, not from reading the BUILD file as shell.
				// Reading a Starlark BUILD file as shell lines would produce
				// load("...") as a command, which shells cannot execute.
				if !packages[i].IsStarlark {
					platformBuild := discovery.GetBuildFileForPlatform(packages[i].Path, runtime.GOOS)
					if platformBuild != "" {
						data, err := packages[i].ReadBuildFile(platformBuild)
						if err != nil {
							io.WriteString(os.Stderr, "Error: "+logtext.Inert("reading BUILD file of "+packages[i].Name+": "+err.Error())+"\n")
							return 1
						}
						platformCmds := discovery.ParseLines(data)
						if len(platformCmds) > 0 {
							packages[i].BuildCommands = platformCmds
						}

						// The plan JSON schema never serializes raw BUILD file
						// content (only parsed commands), so BuildContent is
						// otherwise left at its zero value for every plan-loaded
						// package — silently disabling any validator check that
						// reads raw content (e.g. the "# build-tool: deps=..."
						// declared-dependency comment, which readLines strips as
						// a comment before commands are even extracted). Re-read
						// the platform file's raw bytes here so plan-file mode
						// behaves identically to the normal discovery walk.
						packages[i].BuildContent = string(data)
					}
				}
			}
			packages = packagesForPlatform(packages, runtime.GOOS)
			// The plan's commands came from the planner's files. This
			// runner's own file may be Starlark.
			if panicked := evaluatePlatformBuilds(packages, runtime.GOOS, repoRoot, os.Getenv("CI") != ""); panicked != nil {
				return reportStarlarkPanic(panicked)
			}
			cachePackages = append([]discovery.Package(nil), packages...)
			// Before the shard and language filters narrow the list: BUILD
			// validation resolves names against every package (X-7).
			knownPackages = packages
			platformState := bp.StateForPlatform(runtime.GOOS)

			// Reconstruct dependency graph from edges.
			graph = directedgraph.New()
			for _, pe := range bp.Packages {
				graph.AddNode(pe.Name)
			}
			for _, edge := range platformState.DependencyEdges {
				graph.AddEdge(edge[0], edge[1])
			}

			// Reconstruct affected set.
			if *force || bp.Force {
				*force = true
				affectedSet = nil
			} else if platformState.AffectedPackages == nil {
				affectedSet = nil
			} else {
				affectedSet = make(map[string]bool)
				for _, name := range platformState.AffectedPackages {
					affectedSet[name] = true
				}
			}

			if *prShardWorker {
				if *force || bp.Force {
					fmt.Fprintln(os.Stderr, "Error: PR shard worker cannot run a forced build plan")
					return 1
				}
				shard, err := prShardForPlatform(bp, runtime.GOOS, *shardIndex)
				if err != nil {
					fmt.Fprintf(os.Stderr, "Error: %v\n", logtext.Inert(err.Error()))
					return 1
				}
				packages, affectedSet = selectPlanShard(packages, affectedSet, shard)
				fmt.Printf("Selected PR %s: %d assigned packages, %d packages including prerequisites\n",
					shard.Name, len(shard.AssignedPackages), len(shard.PackageNames))
			} else if *shardIndex >= 0 {
				if len(bp.Shards) == 0 {
					bp.Shards = plan.ComputePlatformShardsWithWeights(bp, *shardCount, shardWeights)
				}

				shard, ok := plan.FindShard(bp.Shards, *shardIndex)
				if !ok {
					fmt.Fprintf(os.Stderr, "Error: shard %d not found in build plan\n", *shardIndex)
					return 1
				}

				shardSet := make(map[string]bool, len(shard.PackageNames))
				for _, name := range shard.PackageNames {
					shardSet[name] = true
				}

				filtered := make([]discovery.Package, 0, len(packages))
				for _, pkg := range packages {
					if shardSet[pkg.Name] {
						filtered = append(filtered, pkg)
					}
				}
				packages = filtered

				if affectedSet != nil {
					filteredAffected := make(map[string]bool)
					for name := range affectedSet {
						if shardSet[name] {
							filteredAffected[name] = true
						}
					}
					affectedSet = filteredAffected
				}

				fmt.Printf(
					"Selected %s: %d assigned packages, %d packages including prerequisites\n",
					shard.Name,
					len(shard.AssignedPackages),
					len(shard.PackageNames),
				)
			}

			// Apply language filter if requested.
			if *language != "all" {
				var filtered []discovery.Package
				for _, pkg := range packages {
					if pkg.Language == *language {
						filtered = append(filtered, pkg)
					}
				}
				packages = filtered
			}

			fmt.Printf("Loaded plan: %d packages from %s\n", len(packages), *planFile)
			usedPlan = true
		}
	}

	// ── Normal discovery flow (steps 1-5) ────────────────────────
	//
	// Runs when no plan file is provided, or when the plan file could
	// not be read.

	if !usedPlan {
		// Step 2: Discover packages.
		if *emitKilnGraph != "" {
			// The export covers every OS, including packages that only
			// have a BUILD file for another one.
			packages, err = discovery.DiscoverPackagesAllPlatforms(codeRoot)
		} else {
			packages, err = discovery.DiscoverPackages(codeRoot)
		}
		if err != nil {
			message, exitCode := formatDiscoveryError(err)
			fmt.Fprintln(os.Stderr, logtext.Inert(message))
			return exitCode
		}
		// The walk above says nothing about an ADJ package it never reaches,
		// so ask where the manifests are. Not behind -validate-build-files:
		// a plan made without them would silently test fewer rulebooks.
		if err := adjpkg.CheckLocations(repoRoot, adjManifestLister(hostGit, repoRoot)); err != nil {
			_, _ = io.WriteString(os.Stderr, logtext.Inert(err.Error())+"\n")
			return 2
		}
		if len(packages) == 0 {
			fmt.Fprintln(os.Stderr, "No packages found.")
			if *emitKilnGraph != "" {
				// An export of nothing must not look like success.
				return 1
			}
			return 0
		}

		// Step 2b: Evaluate Starlark BUILD files.
		//
		// For each discovered package, check if its BUILD file is Starlark.
		// If so, evaluate it through the Go starlark-interpreter to extract
		// declared targets (with srcs, deps, build commands). This replaces
		// the raw shell command lines with generated commands from the rule.
		starlarkCount, panicked := evaluateStarlarkBuilds(packages, repoRoot, os.Getenv("CI") != "", func(name string, err error) {
			fmt.Fprintf(os.Stderr, "Error: %v (package %s)\n", logtext.Inert(err.Error()), logtext.Inert(name))
		})
		if panicked != nil {
			// A runtime or limit error stops the run, without its raw
			// message.
			return reportStarlarkPanic(panicked)
		}
		if starlarkCount > 0 {
			fmt.Printf("Evaluated %d Starlark BUILD files\n", starlarkCount)
		}

		// Keep the full discovered universe through dependency resolution and
		// cache hashing. Execution filtering happens only after the graph has
		// retained real cross-language providers.
		triggerKnown = packages
		cachePackages = append([]discovery.Package(nil), packages...)

		// Step 4: Resolve dependencies.
		graph, testTriggers, err = resolver.ResolveWithTestTriggersAgainst(repoRoot, validator.DiskFiles(repoRoot), packages, triggerKnown)
		if err != nil {
			message, exitCode := formatResolverError(err)
			fmt.Fprintln(os.Stderr, logtext.Inert(message))
			return exitCode
		}
		if *language != "all" {
			var filtered []discovery.Package
			for _, pkg := range packages {
				if pkg.Language == *language {
					filtered = append(filtered, pkg)
				}
			}
			packages = filtered
			if len(packages) == 0 {
				fmt.Fprintf(os.Stderr, "No %s packages found.\n", *language)
				return 0
			}
		}

		fmt.Printf("Discovered %d packages\n", len(packages))

		// Step 5: Change detection (default mode), through the source-control
		// port with the git adapter (change_source.go). Version control is the
		// source of truth — no cache file needed for primary workflow.
		if !*force {
			// An empty diff and a failed diff are different answers (see
			// GetChangedFilesWithStatus): an empty diff falls through the
			// selection below to "nothing to build"; only a real failure
			// (diffErr != nil, changedFiles == nil) takes the hash fallback.
			changedFiles, statuses, diffErr := detectChanges(newChangeSource(hostGit, repoRoot, hostLogGuard(os.Getenv, rand.Reader).Writer(os.Stderr)), repoRoot, *diffBase)
			changeStatusesForPlan = statuses
			changedFilesForPlan = changedFiles
			if diffErr == nil {
				if len(changedFiles) == 0 {
					fmt.Printf("Git diff: no files differ from %s\n", *diffBase)
				}
				if containsPath(changedFiles, gitdiff.CIWorkflowPath) {
					ciChange := gitdiff.AnalyzeCIWorkflowChanges(hostGit, repoRoot, *diffBase)
					if ciChange.RequiresFullRebuild {
						fmt.Println("Git diff: ci.yml changed in shared ways — keeping package-scoped PR selection")
					} else {
						ciToolchains = ciChange.Toolchains
						if len(ciToolchains) > 0 {
							fmt.Printf(
								"Git diff: ci.yml changed only toolchain-scoped setup for %s\n",
								strings.Join(gitdiff.SortedToolchains(ciToolchains), ", "),
							)
						}
					}
				}

				sharedChanged := false
				for _, f := range changedFiles {
					if f == gitdiff.CIWorkflowPath {
						continue
					}
					for _, prefix := range sharedPrefixes {
						if strings.HasPrefix(f, prefix) {
							sharedChanged = true
							break
						}
					}
					if sharedChanged {
						break
					}
				}

				if sharedChanged {
					fmt.Println("Git diff: shared files changed — rebuilding everything")
					*force = true
					affectedSet = nil
				} else {
					changedPkgs, localPkgs, selectionErr := selectPackageRoots(
						changedFiles,
						statuses,
						cachePackages,
						repoRoot,
						runtime.GOOS,
						"all",
					)
					if selectionErr != nil {
						fmt.Fprintf(os.Stderr, "Error selecting native fixture consumers: %v\n", logtext.Inert(selectionErr.Error()))
						return 1
					}
					changedPackageRoots = changedPkgs
					// Repository-wide guards whose inputs changed are added
					// without their dependents (see repository_inputs.go).
					inputConsumers, consumerErr := repositoryInputConsumersForCheckout(checkoutReader(repoRoot), changedFiles, packages, *language)
					if consumerErr != nil {
						fmt.Fprintf(os.Stderr, "Error selecting repository input consumers: %v\n", consumerErr)
						return 1
					}
					// So are packages whose only changes are package-local
					// metadata (see package_metadata.go).
					if len(changedPkgs) > 0 || len(inputConsumers) > 0 || len(localPkgs) > 0 {
						affectedSet = graph.AffectedNodes(changedPkgs)
						// Cargo dev-dependents of the closure, one hop, before
						// prerequisites (see withDevDependents).
						affectedSet = withDevDependents(affectedSet, testTriggers)
						affectedSet = expandAffectedSetWithPrereqs(graph, affectedSet)
						affectedSet = withRepositoryInputConsumers(graph, affectedSet, inputConsumers)
						affectedSet = withPackageLocalChanges(graph, affectedSet, localPkgs)
						if len(inputConsumers) > 0 {
							fmt.Printf("Git diff: repository-wide inputs changed — also selecting %s\n",
								strings.Join(sortedConsumerNames(inputConsumers), ", "))
						}
						if len(localPkgs) > 0 {
							fmt.Printf("Git diff: %d packages changed only package-local files (metadata, BUILD fronts) — selected without their dependents\n",
								len(localPkgs))
						}
						fmt.Printf("Git diff: %d packages changed, %d affected (including dependents and prerequisites)\n",
							len(changedPkgs)+len(localPkgs), len(affectedSet))
					} else {
						fmt.Println("Git diff: no package files changed — nothing to build")
						affectedSet = make(map[string]bool) // empty = build nothing
					}
				}
			} else {
				reportGitDiffFailure(os.Stderr, os.Stdout, os.Getenv("GITHUB_ACTIONS") == "true", *diffBase, diffErr)
			}
		}
	}

	if *validateBuildFiles {
		// All validations run before any can fail the process. They answer
		// different questions and a repo can be wrong in both ways at once;
		// reporting one at a time would mean two round-trips through CI to see
		// the full punch list.
		//
		// ValidateBuildFiles can only inspect packages the tool DISCOVERED, and
		// discovery means "has a BUILD file". The two orphan gates independently
		// scan Cargo manifests and direct established-lane roots so missing fronts
		// cannot remain structurally invisible.
		if knownPackages == nil {
			knownPackages = packages
		}
		buildErr := validator.ValidateBuildFilesAgainst(packages, knownPackages, graph)
		orphanErr := validator.ValidateNoOrphanCrates(repoRoot)
		packageRootErr := validator.ValidateNoOrphanPackageRoots(repoRoot)
		// The working-tree scans read this checkout and nothing outside it.
		repoFiles := validator.DiskFiles(repoRoot)
		artifactErr := validator.ValidateNoTrackedNodeModules(hostGit, repoRoot)
		// Package-local metadata is selected without its dependents, so it
		// must never be executed (internal/validator/metadata_exec.go).
		metadataErr := validator.ValidateNoExecutedMetadata(hostGit, repoRoot, repoFiles)
		// A BUILD front edited in place is package-local only if selection
		// can see who runs it (internal/validator/build_front_invocations.go).
		frontErr := validator.ValidateBuildFrontInvocations(hostGit, repoRoot, repoFiles, knownPackages)
		// BUILD files that run the shared negative-control checker must
		// declare Python (internal/validator/negctl_python.go). Package-local
		// BUILD edits never select this program's own tests, so the rule is
		// enforced here, on every pull request.
		//
		// CI's validation job runs on Linux, where host-only discovery misses
		// a directory whose only BUILD file is BUILD_windows or BUILD_mac, so
		// outside plan mode this check discovers every platform's packages.
		negctlPackages := knownPackages
		if !usedPlan {
			allPackages, allErr := discovery.DiscoverPackagesAllPlatforms(codeRoot)
			if allErr != nil {
				fmt.Fprintf(os.Stderr, "negative-control checker validation: all-platform discovery failed: %v\n", logtext.Inert(allErr.Error()))
				return 1
			}
			negctlPackages = allPackages
		}
		negctlErr := validator.ValidateNegctlUsersDeclarePython(repoRoot, negctlPackages)

		// These messages quote package names, paths and git's standard error,
		// and keep their line breaks, so each is printed as a guarded block.
		guard := hostLogGuard(os.Getenv, rand.Reader)
		for _, failure := range []error{buildErr, orphanErr, packageRootErr, artifactErr, metadataErr, frontErr, negctlErr} {
			if failure != nil {
				fmt.Fprint(os.Stderr, guard.Block(failure.Error()))
			}
		}
		if buildErr != nil || orphanErr != nil || packageRootErr != nil || artifactErr != nil || metadataErr != nil || frontErr != nil || negctlErr != nil {
			return 1
		}

		pending := validator.PendingExemptionCount(repoRoot)
		if pending > 0 {
			fmt.Printf("Orphan checks: OK (%d pending BUILD exemptions across both gates in %s)\n",
				pending, validator.ExemptionsFile)
		}
	}

	// ── Emit plan and/or detect languages ─────────────────────────
	//
	// These are early-exit modes that compute metadata but don't build.

	if *emitKilnGraph != "" {
		// The export describes every package, so any broken BUILD is in it.
		if refuseBrokenBuilds(triggerKnown, func(string) bool { return true }) {
			return 1
		}
		if code := emitKilnLegacyGraph(triggerKnown, repoRoot, *emitKilnGraph, requireKilnConsumers); code != 0 {
			return code
		}
		if *emitKilnSteps != "" {
			return emitKilnLegacySteps(triggerKnown, repoRoot, *emitKilnSteps)
		}
		return 0
	}

	if *emitPlan != "" {
		return emitBuildPlanAgainst(
			triggerKnown,
			cachePackages,
			graph,
			affectedSet,
			changedPackageRoots,
			changedFilesForPlan,
			changeStatusesForPlan,
			*force,
			ciToolchains,
			*diffBase,
			repoRoot,
			*emitPlan,
			*detectLanguages,
			*shardCount,
			*emitShardMatrix,
			*adaptivePRSharding,
			*ciGates,
			*language,
		)
	}

	if *detectLanguages {
		return detectNeededLanguages(packages, affectedSet, *force, ciToolchains)
	}

	// Step 6: Hash selected execution roots and their providers for cache
	// comparison. Unknown or forced builds retain the full execution set.
	hashInputs, err := cacheHashPackages(packages, cachePackages, graph, affectedSet)
	if err != nil {
		fmt.Fprintf(os.Stderr, "Error resolving cache hash closure: %v\n", logtext.Inert(err.Error()))
		return 2
	}
	packageHashes, depsHashes, failedHashPackage, err := hashPackagesAndDependencies(hashInputs, graph, hashPackage)
	if err != nil {
		fmt.Fprintln(os.Stderr, logtext.Inert(formatHashPackageError(failedHashPackage)))
		return 2
	}

	// Step 7: Load cache (fallback if git diff didn't work).
	cachePath := *cacheFile
	if !filepath.IsAbs(cachePath) {
		cachePath = filepath.Join(repoRoot, cachePath)
	}

	buildCache := cache.New()
	if err := buildCache.Load(cachePath, boundedFiles(repoRoot)); err != nil {
		// Starting empty rebuilds everything, which is safe; say why.
		os.Stderr.WriteString("Warning: build cache " + logtext.Inert(cachePath+" not read: "+err.Error()) + "\n")
	}

	// Steps 8-9: Execute builds with progress tracking.
	//
	// The progress tracker shows a live-updating bar on stderr while
	// builds run. It's nil in dry-run mode (no builds to track).
	var tracker *progress.Tracker
	if !*dryRun {
		tracker = progress.New(len(packages), os.Stderr, "")
		tracker.Start()
	}

	executor.PruneLeafCargoTargets = *pruneLeafTargets
	executor.ExecWrapper = execWrapper
	executor.ExecWrapperRepoRoot = repoRoot
	executor.CommandTimeout = *commandTimeout
	// BUILD commands run in their own process groups, so Ctrl-C no longer
	// reaches them from the terminal. Turn SIGINT/SIGTERM into cancellation of
	// the executor's root context, which kills every running command's group.
	sigCtx, stopSignals := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stopSignals()
	executor.RootContext = sigCtx
	defer func() { executor.RootContext = nil }()
	results := executor.ExecuteBuilds(
		packages,
		graph,
		buildCache,
		packageHashes,
		depsHashes,
		*force,
		*dryRun,
		*jobs,
		affectedSet,
		tracker,
		*clippy,
	)

	if tracker != nil {
		tracker.Stop()
	}

	// Step 10: Save cache (secondary record, not primary mechanism).
	if !*dryRun {
		if err := buildCache.Save(cachePath, replacedFiles(repoRoot, 0o600)); err != nil {
			os.Stderr.WriteString("Warning: could not save cache " + logtext.Inert(cachePath+": "+err.Error()) + "\n")
		}
	}

	// Step 10: Print report.
	reporter.PrintResults(results, *showSuccessOutput, os.Stdout, hostLogGuard(os.Getenv, rand.Reader))

	if *emitResults != "" {
		if err := writeKilnResults(packages, repoRoot, results, *emitResults); err != nil {
			fmt.Fprintf(os.Stderr, "Error writing %s: %v\n", *emitResults, logtext.Inert(err.Error()))
			return 1
		}
	}

	// An interrupted run is never a success, whatever the results say.
	if sigCtx.Err() != nil {
		fmt.Fprintln(os.Stderr, "Interrupted: build stopped by signal; running commands were killed.")
		return 130
	}

	// Step 11: Exit with code 1 if any builds failed.
	for _, r := range results {
		if r.Status == "failed" {
			return 1
		}
	}
	return 0
}

// hostLogGuard wires the reporter's log quoting to the host: whether a
// GitHub Actions runner reads our stdout, and where token bytes come from.
// Both arrive as parameters so the choice can be tested with fakes.
func hostLogGuard(getenv func(string) string, random io.Reader) reporter.LogGuard {
	return reporter.LogGuard{Actions: getenv("GITHUB_ACTIONS") == "true", Random: random}
}

// allToolchains is the canonical list of build toolchains we may need in CI.
// The order is stable and matches the order used in CI setup.
var allToolchains = discovery.CanonicalToolchains()

func toolchainForPackageLanguage(language string) string {
	switch language {
	case "wasm", "mosaic", "adj":
		// A WASM wrapper is a Cargo crate, and a Mosaic package or app is
		// tested by a Cargo smoke harness (its BUILD is `cargo test`), so
		// both need the Rust toolchain. "mosaic" is not a toolchain at all:
		// left as-is it named nothing CI could install. An ADJ rulebook package
		// is data whose BUILD runs the Rust ADJ tooling, so the same applies.
		return "rust"
	case "csharp", "fsharp", "dotnet":
		return "dotnet"
	case "c", "cpp":
		// C and C++ share compilers (gcc/g++, clang/clang++, cl.exe), so a
		// single "cpp" toolchain installs the compilers for both languages —
		// mirroring the csharp/fsharp → dotnet collapse above.
		return "cpp"
	default:
		return language
	}
}

// sharedPrefixes are repo paths that, when changed, still mean ALL languages
// need rebuilding. Keep this list intentionally narrow: only changes to
// truly shared build infrastructure should fan out across the whole monorepo.
//
// In particular, deployment-only workflows under .github/workflows/ should
// NOT trigger a full rebuild. They do not affect package dependency graphs
// or language toolchain selection, and treating them as global changes wastes
// several minutes of CI time.
//
// .github/workflows/ci.yml is handled separately: toolchain-scoped edits are
// analyzed diff-by-diff so they can opt only the touched toolchains into CI
// verification without forcing the whole repo through a rebuild.
//
// Note: code/programs/go/build-tool/ is NOT here. The build tool is a program,
// not a shared library. Changes to it only rebuild the build-tool package itself
// (and any transitive dependents), not every package in the repo. If you change
// the build tool's BUILD file parsing or discovery logic, any regressions will
// be caught by the build tool's own test suite. Use --force for a full rebuild.
//
// Note: code/grammars/ and code/specs/ are NOT here. Those directories contain
// shared data files, but modifying them only triggers rebuilds of packages that
// actually import them. Installing all toolchains for a grammar file change would
// waste 5+ minutes of CI time when no Rust/Ruby/etc. packages are affected.
var sharedPrefixes []string

func containsPath(paths []string, want string) bool {
	for _, path := range paths {
		if path == want {
			return true
		}
	}
	return false
}

// detectNeededLanguages determines which language toolchains CI needs to
// install based on the affected packages. It outputs one line per language
// in the format "needs_<lang>=true|false" to both stdout and $GITHUB_OUTPUT
// (if the environment variable is set).
//
// By the time this is called, shared-file detection has already run in run():
// if shared package inputs changed, force=true and affectedSet=nil. So here we
// only need to check force/nil and then look at individual package languages.
func detectNeededLanguages(
	packages []discovery.Package,
	affectedSet map[string]bool,
	force bool,
	ciToolchains map[string]bool,
) int {
	needed := computeLanguagesNeeded(packages, affectedSet, force, ciToolchains)

	// Output results. Each line is "needs_<lang>=true" or "needs_<lang>=false".
	// If $GITHUB_OUTPUT is set, also write there for GitHub Actions.
	ghOutput := os.Getenv("GITHUB_OUTPUT")
	var ghFile *os.File
	if ghOutput != "" {
		var err error
		ghFile, err = os.OpenFile(ghOutput, os.O_APPEND|os.O_WRONLY|os.O_CREATE, 0644)
		if err != nil {
			fmt.Fprintf(os.Stderr, "Warning: could not open $GITHUB_OUTPUT: %v\n", err)
		} else {
			defer ghFile.Close()
		}
	}

	for _, lang := range allToolchains {
		value := needed[lang]
		line := fmt.Sprintf("needs_%s=%t", lang, value)
		fmt.Println(line)

		if ghFile != nil {
			fmt.Fprintln(ghFile, line)
		}
	}

	return 0
}

// computeLanguagesNeeded determines which language toolchains are needed
// based on affected packages and force mode.
// Extracted for reuse by both detectNeededLanguages and emitBuildPlan.
//
// Shared-file detection has already been applied in run() before this is called:
// if shared package inputs changed, force=true and affectedSet=nil.
func computeLanguagesNeeded(
	packages []discovery.Package,
	affectedSet map[string]bool,
	force bool,
	ciToolchains map[string]bool,
) map[string]bool {
	needed := make(map[string]bool)

	if force || affectedSet == nil {
		for _, lang := range allToolchains {
			needed[lang] = true
		}
		return needed
	}

	for _, pkg := range packages {
		if affectedSet[pkg.Name] {
			needed[toolchainForPackageLanguage(pkg.Language)] = true
			// A package's own bucket language (above) doesn't always cover
			// every toolchain its tests actually shell out to — e.g. a Rust
			// crate whose own execution-proof tests need `javac`/`java` on
			// PATH. Such a package opts in via a "# needs-toolchain: X"
			// BUILD-file comment (see discovery.parseExtraToolchains);
			// consult that alongside the inferred language, not instead of
			// it.
			for _, toolchain := range pkg.ExtraToolchains {
				needed[toolchain] = true
			}
		}
	}

	for toolchain := range ciToolchains {
		needed[toolchain] = true
	}

	return needed
}

// computePlanLanguagesNeeded separates the serialized provider universe from
// the packages this invocation will execute after applying its language
// filter. A filtered force plan still needs only the selected language's
// toolchains and any explicit extra toolchains declared by those packages.
func computePlanLanguagesNeeded(
	packages []discovery.Package,
	affectedSet map[string]bool,
	force bool,
	ciToolchains map[string]bool,
	language string,
) map[string]bool {
	if language == "all" {
		return computeLanguagesNeeded(packages, affectedSet, force, ciToolchains)
	}
	var executionPackages []discovery.Package
	for _, pkg := range packages {
		if pkg.Language == language {
			executionPackages = append(executionPackages, pkg)
		}
	}
	executionAffected := make(map[string]bool)
	if force || affectedSet == nil {
		for _, pkg := range executionPackages {
			executionAffected[pkg.Name] = true
		}
	} else {
		for _, pkg := range executionPackages {
			if affectedSet[pkg.Name] {
				executionAffected[pkg.Name] = true
			}
		}
	}
	return computeLanguagesNeeded(executionPackages, executionAffected, false, ciToolchains)
}

// emitBuildPlan serializes the build plan to a JSON file and optionally
// outputs language detection flags. This is used by the CI detect job
// to produce a plan artifact that build jobs can consume.
func emitBuildPlan(
	packages []discovery.Package,
	graph *directedgraph.Graph,
	affectedSet map[string]bool,
	changedPackageRoots map[string]bool,
	changedFiles []string,
	force bool,
	ciToolchains map[string]bool,
	diffBase string,
	repoRoot string,
	outputPath string,
	alsoDetectLanguages bool,
	shardCount int,
	alsoEmitShardMatrix bool,
	ciGatesPath string,
	language string,
) int {
	return emitBuildPlanAgainst(nil, packages, graph, affectedSet, changedPackageRoots, changedFiles, nil,
		force, ciToolchains, diffBase, repoRoot, outputPath, alsoDetectLanguages, shardCount,
		alsoEmitShardMatrix, false, ciGatesPath, language)
}

// emitBuildPlanAgainst is emitBuildPlan with the unfiltered discovery list
// that Cargo path entries resolve against (nil means packages itself; see
// resolver.ResolveWithTestTriggersAgainst) and the Git status of each changed
// file (nil, as emitBuildPlan passes, keeps every metadata change ordinary).
func emitBuildPlanAgainst(
	known []discovery.Package,
	packages []discovery.Package,
	graph *directedgraph.Graph,
	affectedSet map[string]bool,
	changedPackageRoots map[string]bool,
	changedFiles []string,
	changeStatuses gitdiff.ChangeStatuses,
	force bool,
	ciToolchains map[string]bool,
	diffBase string,
	repoRoot string,
	outputPath string,
	alsoDetectLanguages bool,
	shardCount int,
	alsoEmitShardMatrix bool,
	adaptivePRSharding bool,
	ciGatesPath string,
	language string,
) int {
	// A language-filtered plan holds only the prerequisite-closed packages of
	// that language (see plan_language.go). CI gate verdicts keep judging the
	// whole change, so remember the unrestricted affected set for default gates.
	gateAffected := affectedSet
	// Opt-in gates use source impact: changed roots, downstream dependents,
	// test-trigger dependents, and direct repository-input/local consumers.
	// Prerequisites remain in the BUILD plan but do not imply that their own
	// OS/Forme CI suites need to run. Nil means selection was unavailable and
	// makes the evaluator run every gate, never silently skip one.
	var gateImpact map[string]bool
	if !force && affectedSet != nil && changedFiles != nil {
		gateImpact = make(map[string]bool)
	}
	allPackages := packages
	var selectedNames map[string]bool
	// Toolchain flags follow the closed language when one is requested, so a
	// Go-closed plan asks only for Go; otherwise -language, as always.
	neededLanguage := language
	if planClosedLanguage != "" {
		neededLanguage = planClosedLanguage
	}
	if closed := planClosedLanguage; closed != "" {
		selection, err := selectPrerequisiteClosedLanguage(
			packages, closed, planPlatforms, platformGraphResolver(repoRoot, known))
		if err != nil {
			fmt.Fprintf(os.Stderr, "Error resolving %s closed-language plan: %v\n", closed, logtext.Inert(err.Error()))
			_, exitCode := formatResolverError(err)
			return exitCode
		}
		if len(selection.Selected) == 0 {
			fmt.Fprintf(os.Stderr, "Error: -plan-closed-language %s selects no packages (%d excluded for a non-%s prerequisite); is the language spelled correctly?\n",
				closed, len(selection.Excluded), closed)
			return 1
		}
		fmt.Printf("Closed-language plan %s: %d packages selected, %d excluded for a non-%s prerequisite\n",
			closed, len(selection.Selected), len(selection.Excluded), closed)
		packages = selection.Selected
		selectedNames = make(map[string]bool, len(packages))
		for _, pkg := range packages {
			selectedNames[pkg.Name] = true
		}
		affectedSet = restrictAffected(affectedSet, selectedNames)
	}

	// Build package entries with repo-root-relative paths.
	entries := make([]plan.PackageEntry, len(packages))
	for i, pkg := range packages {
		rel, err := filepath.Rel(repoRoot, pkg.Path)
		if err != nil {
			rel = pkg.Path
		}
		entries[i] = plan.PackageEntry{
			Name:          pkg.Name,
			RelPath:       filepath.ToSlash(rel),
			Language:      pkg.Language,
			BuildCommands: pkg.BuildCommands,
			IsStarlark:    pkg.IsStarlark,
			EvalError:     pkg.EvalError,
			DeclaredSrcs:  pkg.DeclaredSrcs,
			DeclaredDeps:  pkg.DeclaredDeps,
		}
	}

	// Build dependency edges from the detect platform's graph.
	edges := graphEdges(graph)
	if selectedNames != nil {
		// The detect graph spans every package; keep only edges inside the
		// selection so no shard can reach a package the plan left out.
		edges = restrictEdges(edges, selectedNames)
	}

	// Build affected packages list.
	affectedList := affectedListFromSet(affectedSet)

	// Compute per-platform dependency/affected state. Platform BUILD files can
	// declare native prerequisites that must be scheduled only on that runner.
	platformOverrides := make(map[string]plan.PlatformState)
	platformLanguages := make(map[string]bool)
	// What any runner of this plan would execute. A nil affected set means
	// everything.
	runsEverything := force || affectedSet == nil
	runs := make(map[string]bool)
	for name := range affectedSet {
		runs[name] = affectedSet[name]
	}
	// Packages whose BUILD for one platform does not evaluate and would run
	// there.
	var brokenElsewhere []discovery.Package
	for _, goos := range planPlatforms {
		// Selection (changed roots, repository-input consumers, affected
		// closure) always sees the whole platform package set, exactly as
		// before: a language-filtered plan narrows only what is EMITTED, so a
		// consumer left out of the plan cannot make a selector report a
		// "missing" package.
		platformPackages := packagesForPlatform(allPackages, goos)
		if panicked := evaluatePlatformBuilds(platformPackages, goos, repoRoot, os.Getenv("CI") != ""); panicked != nil {
			return reportStarlarkPanic(panicked)
		}
		platformKnown := known
		if platformKnown == nil {
			platformKnown = platformPackages
		}
		platformGraph, platformTriggers, err := resolver.ResolveWithTestTriggersAgainst(repoRoot, validator.DiskFiles(repoRoot), platformPackages, platformKnown)
		if err != nil {
			fmt.Fprintf(os.Stderr, "Error resolving %s build plan: %v\n", goos, logtext.Inert(err.Error()))
			_, exitCode := formatResolverError(err)
			return exitCode
		}
		platformChanged, platformLocal, selectionErr := selectPackageRoots(changedFiles, changeStatuses, platformPackages, repoRoot, goos, language)
		if selectionErr != nil {
			fmt.Fprintf(os.Stderr, "Error selecting %s native fixture consumers: %v\n", goos, logtext.Inert(selectionErr.Error()))
			return 1
		}
		platformConsumers, consumerErr := repositoryInputConsumersForCheckout(checkoutReader(repoRoot), changedFiles, platformPackages, language)
		if consumerErr != nil {
			fmt.Fprintf(os.Stderr, "Error selecting %s repository input consumers: %v\n", goos, consumerErr)
			return 1
		}
		if gateImpact != nil {
			for name := range packageImpactForPlatform(platformGraph, platformTriggers, platformChanged, platformConsumers, platformLocal) {
				gateImpact[name] = true
			}
		}
		platformAffected := withPackageLocalChanges(
			platformGraph,
			withRepositoryInputConsumers(
				platformGraph,
				affectedForGraphWithTriggers(
					platformGraph,
					platformTriggers,
					platformChanged,
					affectedSet,
					force,
				),
				platformConsumers,
			),
			platformLocal,
		)
		if selectedNames != nil {
			platformAffected = restrictAffected(platformAffected, selectedNames)
		}
		runsEverything = runsEverything || platformAffected == nil
		for name, affected := range platformAffected {
			runs[name] = runs[name] || affected
		}
		for _, pkg := range platformPackages {
			// A package broken on the planner's own files is refused below.
			if pkg.EvalError != "" && (selectedNames == nil || selectedNames[pkg.Name]) &&
				(force || platformAffected == nil || platformAffected[pkg.Name]) && !hasEvalError(packages, pkg.Name) {
				brokenElsewhere = append(brokenElsewhere, pkg)
			}
		}
		platformEdges := graphEdges(platformGraph)
		languagePackages := platformPackages
		if selectedNames != nil {
			platformEdges = restrictEdges(platformEdges, selectedNames)
			languagePackages = nil
			for _, pkg := range platformPackages {
				if selectedNames[pkg.Name] {
					languagePackages = append(languagePackages, pkg)
				}
			}
		}
		platformOverrides[goos] = plan.PlatformState{
			DependencyEdges:  platformEdges,
			AffectedPackages: affectedListFromSet(platformAffected),
		}
		for language, needed := range computePlanLanguagesNeeded(
			languagePackages,
			platformAffected,
			force,
			ciToolchains,
			neededLanguage,
		) {
			if needed {
				platformLanguages[language] = true
			}
		}
	}

	// Compute languages needed as the union across runner platforms.
	languagesNeeded := computePlanLanguagesNeeded(packages, affectedSet, force, ciToolchains, neededLanguage)
	for language := range platformLanguages {
		languagesNeeded[language] = true
	}

	// A plan that would run a BUILD that does not evaluate is not written.
	refused := refuseBrokenBuilds(packages, func(name string) bool { return runsEverything || runs[name] })
	if refuseBrokenBuilds(brokenElsewhere, func(string) bool { return true }) || refused {
		return 1
	}

	bp := &plan.BuildPlan{
		SchemaVersion:     plan.CurrentSchemaVersion,
		DiffBase:          diffBase,
		Force:             force,
		AffectedPackages:  affectedList,
		Packages:          entries,
		DependencyEdges:   edges,
		LanguagesNeeded:   languagesNeeded,
		PlatformOverrides: platformOverrides,
	}

	if shardCount > 0 {
		bp.Shards = plan.ComputePlatformShardsWithWeights(bp, shardCount, shardWeights)
	}
	if adaptivePRSharding && !force {
		// Each leg is decided separately, on its own affected set: Linux,
		// Windows, both or neither may be split. macOS never is. A selected
		// partition is re-proved with the same reader its worker will use.
		legs := []struct {
			name     string // "" or "Windows ", as it reads in messages
			compute  func(*plan.BuildPlan, *plan.ShardWeights) ([]plan.ShardEntry, bool, error)
			validate func(*plan.BuildPlan) error
			selected *bool
			shards   *[]plan.ShardEntry
		}{
			{"", plan.ComputeAdaptivePRShards, plan.ValidatePRShardPlan, &bp.PRShardingSelected, &bp.PRShards},
			{"Windows ", plan.ComputeAdaptiveWindowsPRShards, plan.ValidateWindowsPRShardPlan, &bp.WindowsPRShardingSelected, &bp.WindowsPRShards},
		}
		for _, leg := range legs {
			shards, selected, err := leg.compute(bp, shardWeights)
			if err != nil {
				fmt.Fprintf(os.Stderr, "Error planning adaptive %sPR shards: %v\n", leg.name, logtext.Inert(err.Error()))
				return 1
			}
			if selected {
				*leg.selected = true
				*leg.shards = shards
				if err := leg.validate(bp); err != nil {
					fmt.Fprintf(os.Stderr, "Error validating adaptive %sPR shards: %v\n", leg.name, logtext.Inert(err.Error()))
					return 1
				}
			}
		}
	}

	// Decide which CI jobs this change actually needs. A missing or malformed
	// registry is a hard error rather than a silent all-false: a gate that never
	// fires is indistinguishable from a gate that always passes, and CI would
	// go quietly dark. See code/specs/ci-gate-registry.md.
	var gateVerdicts map[string]bool
	if ciGatesPath != "" {
		registryPath := ciGatesPath
		if !filepath.IsAbs(registryPath) {
			registryPath = filepath.Join(repoRoot, filepath.FromSlash(ciGatesPath))
		}
		registry, err := cigates.Load(registryPath, boundedFiles(repoRoot))
		if err != nil {
			fmt.Fprintf(os.Stderr, "Error loading CI gate registry: %v\n", logtext.Inert(err.Error()))
			return 1
		}
		gateVerdicts, err = cigates.EvaluateWithImpact(registry, gateAffected, gateImpact, changedFiles, force)
		if err != nil {
			fmt.Fprintf(os.Stderr, "Error evaluating CI gate registry: %v\n", logtext.Inert(err.Error()))
			return 1
		}
		bp.CIJobs = gateVerdicts
	}

	if err := plan.Write(bp, outputPath, replacedFiles(repoRoot, 0o644)); err != nil {
		fmt.Fprintf(os.Stderr, "Error writing build plan: %v\n", logtext.Inert(err.Error()))
		return 1
	}
	if adaptivePRSharding {
		if code := outputPRShardingSelection("pr_sharded", bp.PRShardingSelected); code != 0 {
			return code
		}
		if code := outputPRShardingSelection("windows_pr_sharded", bp.WindowsPRShardingSelected); code != 0 {
			return code
		}
	}

	fmt.Printf("Build plan written to %s (%d packages)\n", outputPath, len(packages))

	if gateVerdicts != nil {
		if code := outputCIGateFlags(gateVerdicts); code != 0 {
			return code
		}
	}

	if alsoEmitShardMatrix {
		if len(bp.Shards) == 0 {
			bp.Shards = plan.ComputePlatformShardsWithWeights(bp, shardCount, shardWeights)
		}
		if code := outputShardMatrix(bp.Shards); code != 0 {
			return code
		}
	}

	// If --detect-languages was also set, output language flags.
	if alsoDetectLanguages {
		return outputLanguageFlags(languagesNeeded)
	}

	return 0
}

// outputLanguageFlags prints language detection results to stdout and
// $GITHUB_OUTPUT. Extracted from detectNeededLanguages for reuse.
func outputLanguageFlags(needed map[string]bool) int {
	ghOutput := os.Getenv("GITHUB_OUTPUT")
	var ghFile *os.File
	if ghOutput != "" {
		var err error
		ghFile, err = os.OpenFile(ghOutput, os.O_APPEND|os.O_WRONLY|os.O_CREATE, 0644)
		if err != nil {
			fmt.Fprintf(os.Stderr, "Warning: could not open $GITHUB_OUTPUT: %v\n", err)
		} else {
			defer ghFile.Close()
		}
	}

	for _, lang := range allToolchains {
		value := needed[lang]
		line := fmt.Sprintf("needs_%s=%t", lang, value)
		fmt.Println(line)
		if ghFile != nil {
			fmt.Fprintln(ghFile, line)
		}
	}

	return 0
}

// outputCIGateFlags publishes one "run_<gate>=true|false" line per registry gate
// to stdout and $GITHUB_OUTPUT, so ci.yml can use them as job-level `if:`
// conditions. Emitted in sorted order so run logs diff cleanly.
// Unlike outputLanguageFlags, a write failure here is fatal rather than a
// warning. A missing needs_<lang> flag produces a loud build failure from an
// absent toolchain; a missing run_<gate> flag makes every gated job's `if:`
// compare against the empty string, so every one of them skips and ci-gate —
// which treats "skipped" as passing — still reports green. Failing open here
// would mean CI doing nothing and saying it passed.
func outputCIGateFlags(verdicts map[string]bool) int {
	ids := make([]string, 0, len(verdicts))
	for id := range verdicts {
		ids = append(ids, id)
	}
	sort.Strings(ids)

	lines := make([]string, 0, len(ids))
	for _, id := range ids {
		line := fmt.Sprintf("%s=%t", cigates.OutputName(id), verdicts[id])
		fmt.Println(line)
		lines = append(lines, line)
	}

	ghOutput := os.Getenv("GITHUB_OUTPUT")
	if ghOutput == "" {
		// Not running under Actions; stdout is the whole contract.
		return 0
	}

	ghFile, err := os.OpenFile(ghOutput, os.O_APPEND|os.O_WRONLY|os.O_CREATE, 0644)
	if err != nil {
		fmt.Fprintf(os.Stderr, "Error: could not open $GITHUB_OUTPUT to publish CI gate verdicts: %v\n", err)
		return 1
	}

	for _, line := range lines {
		if _, err := fmt.Fprintln(ghFile, line); err != nil {
			ghFile.Close()
			fmt.Fprintf(os.Stderr, "Error: could not write CI gate verdict %q: %v\n", line, err)
			return 1
		}
	}

	if err := ghFile.Close(); err != nil {
		fmt.Fprintf(os.Stderr, "Error: could not flush CI gate verdicts to $GITHUB_OUTPUT: %v\n", err)
		return 1
	}

	return 0
}

// outputPRShardingSelection publishes one "<name>=true|false" line to stdout
// and $GITHUB_OUTPUT: pr_sharded for the Linux leg, windows_pr_sharded for
// the Windows leg. A write failure is fatal: a missing output would leave the
// matrix planner and the CI gate comparing against an empty string.
func outputPRShardingSelection(name string, selected bool) int {
	value := strconv.FormatBool(selected)
	line := name + "=" + value
	fmt.Println(line)
	if path := os.Getenv("GITHUB_OUTPUT"); path != "" {
		file, err := os.OpenFile(path, os.O_APPEND|os.O_WRONLY|os.O_CREATE, 0644)
		if err != nil {
			fmt.Fprintf(os.Stderr, "Error writing PR shard selection to $GITHUB_OUTPUT: %v\n", err)
			return 1
		}
		if _, err := fmt.Fprintln(file, line); err != nil {
			file.Close()
			fmt.Fprintf(os.Stderr, "Error writing PR shard selection to $GITHUB_OUTPUT: %v\n", err)
			return 1
		}
		if err := file.Close(); err != nil {
			fmt.Fprintf(os.Stderr, "Error closing $GITHUB_OUTPUT after PR shard selection: %v\n", err)
			return 1
		}
	}
	return 0
}

func outputShardMatrix(shards []plan.ShardEntry) int {
	entries := plan.MatrixEntries(shards)
	data, err := json.Marshal(entries)
	if err != nil {
		fmt.Fprintf(os.Stderr, "Error marshaling shard matrix: %v\n", err)
		return 1
	}

	line := fmt.Sprintf("build_shards=%s", string(data))
	fmt.Println(line)
	fmt.Printf("shard_count=%d\n", len(entries))

	ghOutput := os.Getenv("GITHUB_OUTPUT")
	if ghOutput == "" {
		return 0
	}

	ghFile, err := os.OpenFile(ghOutput, os.O_APPEND|os.O_WRONLY|os.O_CREATE, 0644)
	if err != nil {
		fmt.Fprintf(os.Stderr, "Warning: could not open $GITHUB_OUTPUT: %v\n", err)
		return 0
	}
	defer ghFile.Close()

	fmt.Fprintln(ghFile, line)
	fmt.Fprintf(ghFile, "shard_count=%d\n", len(entries))
	return 0
}
