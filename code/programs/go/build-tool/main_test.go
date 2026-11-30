// Tests for repo-root auto-detection.
package main

import (
	"encoding/json"
	"errors"
	"flag"
	"io"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	directedgraph "github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/cache"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/cigates"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/executor"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/plan"
)

func TestEmitBuildPlanCeilingFailureWritesNoPlanOrGateOutputs(t *testing.T) {
	patterns := make([]string, 20)
	files := make([]string, 10)
	for index := range patterns {
		patterns[index] = "*" + strings.Repeat(string(rune('a'+index)), 497) + "*"
	}
	for index := range files {
		files[index] = strings.Repeat(string(rune('0'+index)), 499)
	}
	files[len(files)-1] += "9"

	root := t.TempDir()
	registryPath := filepath.Join(root, "ci-gates.json")
	registry := cigates.Registry{SchemaVersion: 1, Gates: map[string]cigates.Gate{
		"bounded-job": {Description: "Boundary.", Paths: patterns},
	}}
	data, err := json.Marshal(registry)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(registryPath, data, 0o644); err != nil {
		t.Fatal(err)
	}
	planPath := filepath.Join(root, "plan.json")
	githubOutput := filepath.Join(root, "github-output.txt")
	const sentinel = "existing=true\n"
	if err := os.WriteFile(githubOutput, []byte(sentinel), 0o644); err != nil {
		t.Fatal(err)
	}
	t.Setenv("GITHUB_OUTPUT", githubOutput)

	code := emitBuildPlan(
		nil,
		directedgraph.New(),
		map[string]bool{},
		map[string]bool{},
		files,
		false,
		map[string]bool{},
		"origin/main",
		root,
		planPath,
		false,
		0,
		false,
		registryPath,
		"all",
	)
	if code != 1 {
		t.Fatalf("emitBuildPlan code = %d, want 1", code)
	}
	if _, err := os.Stat(planPath); !os.IsNotExist(err) {
		t.Fatalf("plan file exists or stat failed unexpectedly: %v", err)
	}
	got, err := os.ReadFile(githubOutput)
	if err != nil {
		t.Fatal(err)
	}
	if string(got) != sentinel {
		t.Fatalf("GITHUB_OUTPUT changed on ceiling failure: %q", got)
	}
}

// TestFindRepoRootAcceptsGitDirectory covers the normal checkout case, where
// .git is a directory.
func TestFindRepoRootAcceptsGitDirectory(t *testing.T) {
	root := t.TempDir()
	if err := os.Mkdir(filepath.Join(root, ".git"), 0o755); err != nil {
		t.Fatalf("failed to create .git dir: %v", err)
	}
	nested := filepath.Join(root, "code", "packages", "go", "some-pkg")
	if err := os.MkdirAll(nested, 0o755); err != nil {
		t.Fatalf("failed to create nested dir: %v", err)
	}

	got := findRepoRoot(nested)
	want, err := filepath.Abs(root)
	if err != nil {
		t.Fatalf("failed to resolve absolute root: %v", err)
	}
	if got != want {
		t.Errorf("findRepoRoot(%q) = %q, want %q", nested, got, want)
	}
}

// TestFindRepoRootAcceptsGitWorktreeFile covers running from inside a git
// worktree, where .git is a regular file containing "gitdir: <path>" rather
// than a directory. Before this fix, findRepoRoot required .git to be a
// directory and would walk straight past a worktree root, silently
// resolving to whatever ancestor directory happened to contain a real .git
// directory (e.g. the main checkout the worktree was created from).
func TestFindRepoRootAcceptsGitWorktreeFile(t *testing.T) {
	root := t.TempDir()
	gitFile := filepath.Join(root, ".git")
	if err := os.WriteFile(gitFile, []byte("gitdir: /somewhere/else/.git/worktrees/example\n"), 0o644); err != nil {
		t.Fatalf("failed to create .git worktree file: %v", err)
	}
	nested := filepath.Join(root, "code", "packages", "go", "some-pkg")
	if err := os.MkdirAll(nested, 0o755); err != nil {
		t.Fatalf("failed to create nested dir: %v", err)
	}

	got := findRepoRoot(nested)
	want, err := filepath.Abs(root)
	if err != nil {
		t.Fatalf("failed to resolve absolute root: %v", err)
	}
	if got != want {
		t.Errorf("findRepoRoot(%q) = %q, want %q (worktree root, not an outer ancestor)", nested, got, want)
	}
}

// TestFindRepoRootReturnsEmptyWhenNoGitFound covers the case where no .git
// entry exists anywhere up the tree.
func TestFindRepoRootReturnsEmptyWhenNoGitFound(t *testing.T) {
	root := t.TempDir()
	nested := filepath.Join(root, "a", "b", "c")
	if err := os.MkdirAll(nested, 0o755); err != nil {
		t.Fatalf("failed to create nested dir: %v", err)
	}

	// t.TempDir() itself lives under the OS temp dir, which should not
	// contain a .git anywhere above it in practice; if it does, this test
	// would be unreliable, but that's not the case in CI or local dev.
	got := findRepoRoot(nested)
	if got != "" {
		t.Errorf("findRepoRoot(%q) = %q, want empty string", nested, got)
	}
}

func TestRunReportsStablePackageHashFailure(t *testing.T) {
	root := t.TempDir()
	packageDir := filepath.Join(root, "code", "packages", "go", "demo")
	if err := os.MkdirAll(packageDir, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageDir, "BUILD"), []byte("echo building\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageDir, "main.go"), []byte("package demo\n"), 0o644); err != nil {
		t.Fatal(err)
	}

	originalArgs := os.Args
	originalFlags := flag.CommandLine
	originalStderr := os.Stderr
	reader, writer, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		os.Args = originalArgs
		flag.CommandLine = originalFlags
		os.Stderr = originalStderr
		reader.Close()
		writer.Close()
	})
	flag.CommandLine = flag.NewFlagSet("build-tool-test", flag.ContinueOnError)
	os.Args = []string{"build-tool", "-root", root, "-force", "-dry-run", "-validate-build-files=false"}
	os.Stderr = writer

	exitCode := runWithPackageHasher(func(pkg discovery.Package) (string, error) {
		if pkg.Name != "go/demo" {
			t.Fatalf("unexpected package passed to hasher: %s", pkg.Name)
		}
		return "", errors.New("host path intentionally withheld")
	})
	if err := writer.Close(); err != nil {
		t.Fatal(err)
	}
	os.Stderr = originalStderr
	stderr, err := io.ReadAll(reader)
	if err != nil {
		t.Fatal(err)
	}

	if exitCode != 2 {
		t.Fatalf("run exit code = %d, want 2; stderr=%s", exitCode, stderr)
	}
	want := "Error: HASH_PACKAGE_FAILED \"go/demo\"\n"
	if string(stderr) != want {
		t.Fatalf("stderr = %q, want %q", stderr, want)
	}
	if strings.Contains(string(stderr), root) || strings.Contains(string(stderr), "host path") {
		t.Fatalf("front door leaked hash failure details: %s", stderr)
	}
}

func TestShowSuccessOutputOnlyAddsSelectedBuiltPackagePayload(t *testing.T) {
	root := t.TempDir()
	writePackage := func(name, build string) {
		t.Helper()
		dir := filepath.Join(root, "code", "packages", "go", name)
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(dir, "BUILD"), []byte(build), 0o644); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(dir, "main.go"), []byte("package "+name+"\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	writePackage("demo", "echo selected-stdout\necho selected-stderr 1>&2\n")
	writePackage("failure", "echo failure-sentinel\nexit 1\n")

	originalArgs, originalFlags, originalStdout := os.Args, flag.CommandLine, os.Stdout
	reader, writer, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		os.Args, flag.CommandLine, os.Stdout = originalArgs, originalFlags, originalStdout
		_ = reader.Close()
		_ = writer.Close()
	})
	flag.CommandLine = flag.NewFlagSet("build-tool-test", flag.ContinueOnError)
	os.Args = []string{
		"build-tool", "-root", root, "-force", "-jobs", "2",
		"-validate-build-files=false", "-ci-gates=",
		"-show-success-output", "go/demo",
	}
	os.Stdout = writer

	code := runWithPackageHasher(func(discovery.Package) (string, error) { return "fixture-hash", nil })
	if err := writer.Close(); err != nil {
		t.Fatal(err)
	}
	os.Stdout = originalStdout
	output, err := io.ReadAll(reader)
	if err != nil {
		t.Fatal(err)
	}
	got := string(output)
	if code != 1 {
		t.Fatalf("exit code = %d, want 1 for unrelated failing package; output=%q", code, got)
	}
	reportEnd := strings.Index(got, "Total:")
	selectedOutput := strings.Index(got, "--- SUCCESS OUTPUT: go/demo stdout ---")
	if reportEnd < 0 || selectedOutput <= reportEnd {
		t.Fatalf("selected payload did not follow the normal report: %q", got)
	}
	for _, payload := range []string{"selected-stdout", "selected-stderr"} {
		if count := strings.Count(got, payload); count != 1 {
			t.Fatalf("selected payload %q appeared %d times, want once: %q", payload, count, got)
		}
	}
	if count := strings.Count(got, "failure-sentinel"); count != 1 {
		t.Fatalf("existing failure output appeared %d times, want once: %q", count, got)
	}
}

func TestCacheHashRootsFollowKnownAffectedExecutionPackages(t *testing.T) {
	t.Run("hashes cross-language providers but skips unrelated poison", func(t *testing.T) {
		root := t.TempDir()
		planPath := writeIncrementalHashPlan(t, root, []string{"go/app"}, false)
		cachePath := filepath.Join(root, "cache.json")
		oldEntries := map[string]cache.Entry{
			"python/mid": {
				PackageHash: "prior-python-package",
				DepsHash:    "prior-python-deps",
				LastBuilt:   "2026-01-02T03:04:05Z",
				Status:      "success",
			},
			"go/unrelated": {
				PackageHash: "prior-unrelated-package",
				DepsHash:    "prior-unrelated-deps",
				LastBuilt:   "2026-01-02T03:04:05Z",
				Status:      "success",
			},
		}
		writeTestCache(t, cachePath, oldEntries)

		code, calls, results := runIncrementalHashPlan(t, root, planPath, cachePath, nil, func(pkg discovery.Package) (string, error) {
			if pkg.Name == "go/unrelated" {
				return "", errors.New("unrelated package must not be hashed")
			}
			return "hash:" + pkg.Name, nil
		})
		if code != 0 {
			t.Fatalf("CLI exit code = %d, want 0", code)
		}
		wantCalls := []string{"go/app", "rust/base", "python/mid"}
		if !equalStrings(calls, wantCalls) {
			t.Fatalf("hasher calls = %v, want %v", calls, wantCalls)
		}
		if results == nil || results.Schema != kilnResultsSchema {
			t.Fatalf("results document = %#v, want schema %q", results, kilnResultsSchema)
		}
		statuses := make(map[string]string, len(results.Packages))
		for _, result := range results.Packages {
			statuses[result.Package] = result.Status
		}
		wantStatuses := map[string]string{
			"code/packages/go/app":       "built",
			"code/packages/rust/base":    "skipped",
			"code/packages/python/mid":   "skipped",
			"code/packages/go/unrelated": "skipped",
		}
		if !reflect.DeepEqual(statuses, wantStatuses) {
			t.Fatalf("reported statuses = %v, want %v", statuses, wantStatuses)
		}

		var persisted map[string]cache.Entry
		data, err := os.ReadFile(cachePath)
		if err != nil {
			t.Fatal(err)
		}
		if err := json.Unmarshal(data, &persisted); err != nil {
			t.Fatal(err)
		}
		for name, prior := range oldEntries {
			if got := persisted[name]; got != prior {
				t.Errorf("persisted skipped cache entry %q = %#v, want unchanged %#v", name, got, prior)
			}
		}
		app := persisted["go/app"]
		if app.PackageHash != "hash:go/app" || app.Status != "success" {
			t.Fatalf("persisted app cache entry = %#v, want package hash and success status", app)
		}
		graph := incrementalHashFixtureGraph()
		wantDepsHash, err := hasher.HashDeps("go/app", graph, map[string]string{
			"go/app":     "hash:go/app",
			"rust/base":  "hash:rust/base",
			"python/mid": "hash:python/mid",
		})
		if err != nil {
			t.Fatal(err)
		}
		if app.DepsHash != wantDepsHash {
			t.Fatalf("persisted app deps hash = %q, want %q", app.DepsHash, wantDepsHash)
		}
	})

	t.Run("known empty affected set hashes nothing", func(t *testing.T) {
		root := t.TempDir()
		planPath := writeIncrementalHashPlan(t, root, []string{}, false)
		code, calls, results := runIncrementalHashPlan(t, root, planPath, filepath.Join(root, "cache.json"), nil, func(pkg discovery.Package) (string, error) {
			return "", errors.New("empty affected set must not hash packages")
		})
		if code != 0 || len(calls) != 0 {
			t.Fatalf("empty selection: exit=%d, hasher calls=%v; want success without hashing", code, calls)
		}
		if results == nil || len(results.Packages) != len(incrementalHashPackages) {
			t.Fatalf("empty selection results = %#v, want all packages reported", results)
		}
		for _, result := range results.Packages {
			if result.Status != "skipped" {
				t.Errorf("empty selection status for %s = %q, want skipped", result.Package, result.Status)
			}
		}
	})

	t.Run("selected root and provider hash failures stop the CLI", func(t *testing.T) {
		for _, failName := range []string{"go/app", "python/mid"} {
			t.Run(failName, func(t *testing.T) {
				root := t.TempDir()
				planPath := writeIncrementalHashPlan(t, root, []string{"go/app"}, false)
				code, calls, results := runIncrementalHashPlan(t, root, planPath, filepath.Join(root, "cache.json"), nil, func(pkg discovery.Package) (string, error) {
					if pkg.Name == failName {
						return "", errors.New("selected input unavailable")
					}
					return "hash:" + pkg.Name, nil
				})
				if code != 2 {
					t.Fatalf("hash failure exit code = %d, want 2 (calls %v)", code, calls)
				}
				if results != nil {
					t.Fatalf("results were emitted after a hash failure: %#v", results)
				}
			})
		}
	})

	t.Run("nil affected set retains full fallback hashing", func(t *testing.T) {
		root := t.TempDir()
		planPath := writeIncrementalHashPlan(t, root, nil, false)
		code, calls, _ := runIncrementalHashPlan(t, root, planPath, filepath.Join(root, "cache.json"), nil, func(pkg discovery.Package) (string, error) {
			if pkg.Name == "go/unrelated" {
				return "", errors.New("fallback must include every execution root")
			}
			return "hash:" + pkg.Name, nil
		})
		if code != 2 || !equalStrings(calls, []string{"go/app", "rust/base", "python/mid", "go/unrelated"}) {
			t.Fatalf("nil fallback: exit=%d, hasher calls=%v; want all roots then fail", code, calls)
		}
	})

	t.Run("force retains full hashing despite a narrow plan set", func(t *testing.T) {
		root := t.TempDir()
		planPath := writeIncrementalHashPlan(t, root, []string{"go/app"}, false)
		code, calls, _ := runIncrementalHashPlan(t, root, planPath, filepath.Join(root, "cache.json"), []string{"-force"}, func(pkg discovery.Package) (string, error) {
			if pkg.Name == "go/unrelated" {
				return "", errors.New("force must include every execution root")
			}
			return "hash:" + pkg.Name, nil
		})
		if code != 2 || !equalStrings(calls, []string{"go/app", "rust/base", "python/mid", "go/unrelated"}) {
			t.Fatalf("forced fallback: exit=%d, hasher calls=%v; want all roots then fail", code, calls)
		}
	})

	t.Run("language filter still hashes cross-language providers", func(t *testing.T) {
		root := t.TempDir()
		planPath := writeIncrementalHashPlan(t, root, []string{"go/app"}, false)
		code, calls, _ := runIncrementalHashPlan(t, root, planPath, filepath.Join(root, "cache.json"), []string{"-language=go"}, func(pkg discovery.Package) (string, error) {
			return "hash:" + pkg.Name, nil
		})
		if code != 0 {
			t.Fatalf("language-filtered CLI exit code = %d, want 0", code)
		}
		wantCalls := []string{"go/app", "rust/base", "python/mid"}
		if !equalStrings(calls, wantCalls) {
			t.Fatalf("language-filtered hasher calls = %v, want providers from full graph %v", calls, wantCalls)
		}
	})
}

var incrementalHashPackages = []plan.PackageEntry{
	{Name: "go/app", RelPath: "code/packages/go/app", Language: "go", BuildCommands: []string{"echo built"}},
	{Name: "rust/base", RelPath: "code/packages/rust/base", Language: "rust", BuildCommands: []string{"echo built"}},
	{Name: "python/mid", RelPath: "code/packages/python/mid", Language: "python", BuildCommands: []string{"echo built"}},
	{Name: "go/unrelated", RelPath: "code/packages/go/unrelated", Language: "go", BuildCommands: []string{"echo built"}},
}

func writeIncrementalHashPlan(t *testing.T, root string, affected []string, force bool) string {
	t.Helper()

	packages := append([]plan.PackageEntry(nil), incrementalHashPackages...)
	for _, pkg := range packages {
		packageDir := filepath.Join(root, filepath.FromSlash(pkg.RelPath))
		if err := os.MkdirAll(packageDir, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(packageDir, "BUILD"), []byte("echo built\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}

	buildPlan := &plan.BuildPlan{
		DiffBase:         "fixture",
		Force:            force,
		AffectedPackages: affected,
		Packages:         packages,
		DependencyEdges: [][2]string{
			{"rust/base", "python/mid"},
			{"python/mid", "go/app"},
		},
		LanguagesNeeded: map[string]bool{},
	}
	path := filepath.Join(root, "build-plan.json")
	if err := plan.Write(buildPlan, path); err != nil {
		t.Fatal(err)
	}
	return path
}

func runIncrementalHashPlan(
	t *testing.T,
	root, planPath, cachePath string,
	extraArgs []string,
	hashPackage func(discovery.Package) (string, error),
) (int, []string, *kilnLegacyResults) {
	t.Helper()

	resultsPath := filepath.Join(root, "results.json")
	args := []string{
		"build-tool",
		"-root", root,
		"-plan-file", planPath,
		"-validate-build-files=false",
		"-cache-file", cachePath,
		"-emit-results", resultsPath,
		"-jobs=1",
		"-command-timeout=0",
	}
	args = append(args, extraArgs...)

	originalArgs, originalFlags, originalStdout, originalStderr := os.Args, flag.CommandLine, os.Stdout, os.Stderr
	originalExecWrapper := executor.ExecWrapper
	originalExecWrapperRepoRoot := executor.ExecWrapperRepoRoot
	originalPruneLeafCargoTargets := executor.PruneLeafCargoTargets
	originalCommandTimeout := executor.CommandTimeout
	originalRootContext := executor.RootContext
	originalPlanClosedLanguage, originalShardWeights := planClosedLanguage, shardWeights
	devnull, err := os.OpenFile(os.DevNull, os.O_WRONLY, 0)
	if err != nil {
		t.Fatal(err)
	}
	defer func() {
		os.Args, flag.CommandLine, os.Stdout, os.Stderr = originalArgs, originalFlags, originalStdout, originalStderr
		executor.ExecWrapper = originalExecWrapper
		executor.ExecWrapperRepoRoot = originalExecWrapperRepoRoot
		executor.PruneLeafCargoTargets = originalPruneLeafCargoTargets
		executor.CommandTimeout = originalCommandTimeout
		executor.RootContext = originalRootContext
		planClosedLanguage, shardWeights = originalPlanClosedLanguage, originalShardWeights
		devnull.Close()
	}()
	flag.CommandLine = flag.NewFlagSet("build-tool-incremental-hash-test", flag.ContinueOnError)
	flag.CommandLine.SetOutput(io.Discard)
	os.Args = args
	os.Stdout, os.Stderr = devnull, devnull

	calls := make([]string, 0, len(incrementalHashPackages))
	code := runWithPackageHasher(func(pkg discovery.Package) (string, error) {
		calls = append(calls, pkg.Name)
		return hashPackage(pkg)
	})

	data, readErr := os.ReadFile(resultsPath)
	if os.IsNotExist(readErr) {
		return code, calls, nil
	}
	if readErr != nil {
		t.Fatal(readErr)
	}
	var results kilnLegacyResults
	if err := json.Unmarshal(data, &results); err != nil {
		t.Fatal(err)
	}
	return code, calls, &results
}

func writeTestCache(t *testing.T, path string, entries map[string]cache.Entry) {
	t.Helper()
	data, err := json.Marshal(entries)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, data, 0o644); err != nil {
		t.Fatal(err)
	}
}

func incrementalHashFixtureGraph() *directedgraph.Graph {
	graph := directedgraph.New()
	for _, pkg := range incrementalHashPackages {
		graph.AddNode(pkg.Name)
	}
	graph.AddEdge("rust/base", "python/mid")
	graph.AddEdge("python/mid", "go/app")
	return graph
}

func equalStrings(left, right []string) bool {
	if len(left) != len(right) {
		return false
	}
	for index := range left {
		if left[index] != right[index] {
			return false
		}
	}
	return true
}

func TestFormatHashPackageErrorEscapesControlCharacters(t *testing.T) {
	got := formatHashPackageError("go/demo\n::error::forged\t\x1b")
	want := `Error: HASH_PACKAGE_FAILED "go/demo\n::error::forged\t\x1b"`
	if got != want {
		t.Fatalf("hash failure diagnostic = %q, want %q", got, want)
	}
	if strings.ContainsAny(got, "\n\r\t\x1b") {
		t.Fatalf("hash failure diagnostic contains a raw control character: %q", got)
	}
}
