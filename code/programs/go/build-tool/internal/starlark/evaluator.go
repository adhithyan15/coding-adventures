// Package starlark evaluates Starlark BUILD files using the Go
// starlark-interpreter package.
//
// # Why Starlark BUILD files?
//
// Traditional BUILD files in this monorepo are shell scripts — each line
// is a command executed sequentially. This works but has limitations:
//
//   - No change detection metadata: the build tool guesses which files
//     matter based on file extensions, not explicit declarations.
//   - No dependency declarations: deps are parsed from language-specific
//     config files (pyproject.toml, go.mod, etc.) with heuristic matching.
//   - No validation: a typo in a BUILD file only surfaces at build time.
//
// Starlark BUILD files solve all three. They're real programs that declare
// targets with explicit srcs, deps, and build metadata. The build tool
// evaluates them using its built-in Starlark interpreter and extracts the
// declared targets.
//
// # How evaluation works
//
//  1. Read the BUILD file contents.
//  2. Create a Starlark interpreter with:
//     - A file resolver rooted at the repo root (for load() statements).
//     - A glob() builtin that lists files relative to the package directory.
//  3. Execute the BUILD file through the interpreter pipeline:
//     source → lexer → parser → compiler → VM → result
//  4. Extract the _targets list from the result's variables.
//  5. Convert each target dict to a Target struct.
//
// # Detecting Starlark vs shell BUILD files
//
// We use a simple heuristic: if the BUILD file's first non-comment,
// non-blank line starts with "load(" or matches a known rule call pattern
// (like "py_library("), it's Starlark. Otherwise it's shell.
package starlark

import (
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strconv"
	"strings"

	interpreter "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-interpreter"
	starlarkvm "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-vm"
)

// Target represents a single build target declared in a Starlark BUILD file.
// Each call to py_library(), go_library(), etc. produces one Target.
type Target struct {
	Rule       string   // Rule type: "py_library", "go_binary", etc.
	Name       string   // Target name: "starlark-vm", "build-tool", etc.
	Srcs       []string // Declared source file patterns for change detection
	Deps       []string // Dependencies as "language/package-name" strings
	TestRunner string   // Test framework: "pytest", "vitest", "minitest", etc.
	EntryPoint string   // Binary entry point: "main.py", "src/index.ts", etc.
}

// BuildResult holds the targets extracted from evaluating a Starlark BUILD file.
type BuildResult struct {
	Targets []Target
}

// IsStarlarkBuild checks whether a BUILD file contains Starlark code
// (as opposed to shell commands). We look for Starlark-specific patterns
// in the first few significant lines.
//
// Starlark indicators:
//   - load("...") statements
//   - Known rule function calls: py_library(, go_library(, etc.
//   - def statements (function definitions)
//
// If none of these are found, we treat it as a shell BUILD file.
func IsStarlarkBuild(content string) bool {
	knownRules := []string{
		"py_library(", "py_binary(",
		"go_library(", "go_binary(",
		"ruby_library(", "ruby_binary(",
		"ts_library(", "ts_binary(",
		"rust_library(", "rust_binary(",
		"elixir_library(", "elixir_binary(",
		"perl_library(", "perl_binary(",
		"java_library(", "java_binary(",
		"kotlin_library(", "kotlin_binary(",
		"dotnet_library(", "dotnet_binary(",
	}

	for _, line := range strings.Split(content, "\n") {
		trimmed := strings.TrimSpace(line)

		// Skip blank lines and comments.
		if trimmed == "" || strings.HasPrefix(trimmed, "#") {
			continue
		}

		// Check for Starlark patterns.
		if strings.HasPrefix(trimmed, "load(") {
			return true
		}
		if strings.HasPrefix(trimmed, "def ") {
			return true
		}
		for _, rule := range knownRules {
			if strings.HasPrefix(trimmed, rule) {
				return true
			}
		}

		// If we've seen a non-comment, non-blank line that doesn't match
		// any Starlark pattern, it's probably shell. Stop checking.
		break
	}

	return false
}

// PanicError is a Starlark failure that must stop the run: the BUILD file, or a
// rule it loads, could not be evaluated correctly. Value is untrusted (it can
// quote the file): escape it before printing.
type PanicError struct{ Value string }

func (e *PanicError) Error() string { return "starlark evaluation failed: " + e.Value }

// panicText reads what a panic carried: a string, or a Go runtime error.
func panicText(value any) string {
	switch v := value.(type) {
	case string:
		return v
	case error:
		return v.Error()
	}
	return "unprintable panic value"
}

// readRepositoryFile reads one load()ed file. The label comes from a file a
// pull request author controls, so it is confined in three ways:
//
//   - The file is opened through os.Root, which refuses a path that leaves the
//     repository, lexically or through a symlink. (filepath.IsLocal alone only
//     looks at the text: a committed "up -> .." walks straight out.)
//   - It must be a regular file. A device never ends and a FIFO never starts.
//   - At most maxBytes are read, however large the file claims to be.
func readRepositoryFile(repoRoot, label string, maxBytes int) ([]byte, error) {
	name := filepath.FromSlash(label)
	if !filepath.IsLocal(name) {
		return nil, errors.New("label must stay inside the repository")
	}
	root, err := os.OpenRoot(repoRoot)
	if err != nil {
		return nil, err
	}
	defer root.Close()

	// Looked at before opening, because opening some things has effects, and
	// again on the open file, which may have been swapped in between.
	notRegular := errors.New("not a regular file")
	if info, err := root.Stat(name); err != nil {
		return nil, err
	} else if !info.Mode().IsRegular() {
		return nil, notRegular
	}
	file, err := root.OpenFile(name, os.O_RDONLY|openNonBlocking, 0)
	if err != nil {
		return nil, err
	}
	defer file.Close()
	if info, err := file.Stat(); err != nil {
		return nil, err
	} else if !info.Mode().IsRegular() {
		return nil, notRegular
	}
	data, err := io.ReadAll(io.LimitReader(file, int64(maxBytes)+1))
	if err != nil {
		return nil, err
	}
	if len(data) > maxBytes {
		return nil, errors.New("file is larger than " + strconv.Itoa(maxBytes) + " bytes")
	}
	return data, nil
}

// BuildContext is the _ctx dict BUILD files and rules read (spec 15). The
// caller supplies what it knows about the host, so this package reads nothing
// ambient to build it.
func BuildContext(goos, goarch string, cpus int, ci bool, repoRoot string) map[string]interface{} {
	return map[string]interface{}{
		"version":   1,
		"os":        goos,
		"arch":      goarch,
		"cpu_count": cpus,
		"ci":        ci,
		"repo_root": repoRoot,
	}
}

// EvaluateBuildFile runs the Starlark interpreter on a BUILD file and
// extracts the declared targets. The pkgDir is used to resolve glob()
// patterns, and repoRoot is used to resolve load() file paths.
//
// buildContext is predeclared as _ctx; see BuildContext.
//
// Returns an error if the file cannot be read, parsed, or evaluated. A
// *PanicError means the run must not continue; any other error says the file is
// not Starlark that this interpreter can read.
func EvaluateBuildFile(buildFilePath, pkgDir, repoRoot string, buildContext map[string]interface{}) (*BuildResult, error) {
	return evaluateBuildFile(buildFilePath, repoRoot, buildContext)
}

// evaluateBuildFile is EvaluateBuildFile with extra interpreter options, the
// seam tests use to stand in a broken compiler.
func evaluateBuildFile(buildFilePath, repoRoot string, buildContext map[string]interface{}, options ...interpreter.InterpreterOption) (built *BuildResult, failure error) {
	// Errors are returned, but should the interpreter ever panic, the message
	// can hold text from the BUILD file. Unrecovered, Go would print it raw,
	// where the CI runner reads it as commands.
	defer func() {
		if value := recover(); value != nil {
			built, failure = nil, &PanicError{Value: panicText(value)}
		}
	}()

	content, err := os.ReadFile(buildFilePath)
	if err != nil {
		return nil, fmt.Errorf("reading BUILD file: %w", err)
	}

	source := string(content)

	// Create a file resolver that resolves load() paths relative to repoRoot.
	// load("code/packages/starlark/library-rules/python_library.star", "py_library")
	// resolves to <repoRoot>/code/packages/starlark/library-rules/python_library.star
	maxBytes := starlarkvm.DefaultLimits().MaxSourceBytes
	fileResolver := func(label string) (string, error) {
		data, err := readRepositoryFile(repoRoot, label, maxBytes)
		return string(data), err
	}

	// Create the interpreter with the file resolver.
	interp := interpreter.NewInterpreter(append([]interpreter.InterpreterOption{
		interpreter.WithFileResolver(fileResolver),
		interpreter.WithGlobals(map[string]interface{}{"_ctx": buildContext}),
	}, options...)...)

	// Execute the BUILD file.
	result, err := interp.Interpret(source)
	if err != nil {
		// A file that is not valid Starlark at all is left to the caller;
		// anything else is a program that did not run as written.
		var evalErr *interpreter.EvalError
		if errors.As(err, &evalErr) && (evalErr.Kind != starlarkvm.SyntaxError || evalErr.File != "") {
			return nil, &PanicError{Value: evalErr.Error()}
		}
		return nil, fmt.Errorf("evaluating BUILD file %s: %w", buildFilePath, err)
	}

	// Extract _targets from the result's variables.
	targets, err := extractTargets(result.Variables)
	if err != nil {
		return nil, fmt.Errorf("extracting targets from %s: %w", buildFilePath, err)
	}

	return &BuildResult{Targets: targets}, nil
}

// extractTargets converts the _targets list from the Starlark result
// into a slice of Target structs. Each element in _targets should be
// a dict with keys: rule, name, srcs, deps, and optionally test_runner
// and entry_point.
func extractTargets(variables map[string]interface{}) ([]Target, error) {
	rawTargets, ok := variables["_targets"]
	if !ok {
		// No _targets variable — the BUILD file didn't declare any targets.
		// This is valid (e.g., a BUILD file that only defines helper functions).
		return nil, nil
	}

	targetList, ok := rawTargets.([]interface{})
	if !ok {
		return nil, fmt.Errorf("_targets is not a list (got %T)", rawTargets)
	}

	var targets []Target
	for i, raw := range targetList {
		dict, ok := raw.(map[string]interface{})
		if !ok {
			return nil, fmt.Errorf("_targets[%d] is not a dict (got %T)", i, raw)
		}

		t := Target{
			Rule:       getString(dict, "rule"),
			Name:       getString(dict, "name"),
			Srcs:       getStringList(dict, "srcs"),
			Deps:       getStringList(dict, "deps"),
			TestRunner: getString(dict, "test_runner"),
			EntryPoint: getString(dict, "entry_point"),
		}
		targets = append(targets, t)
	}

	return targets, nil
}

// getString safely extracts a string value from a dict.
// Returns "" if the key doesn't exist or isn't a string.
func getString(dict map[string]interface{}, key string) string {
	v, ok := dict[key]
	if !ok {
		return ""
	}
	s, ok := v.(string)
	if !ok {
		return ""
	}
	return s
}

// getStringList safely extracts a []string from a dict.
// Returns nil if the key doesn't exist or isn't a list.
func getStringList(dict map[string]interface{}, key string) []string {
	v, ok := dict[key]
	if !ok {
		return nil
	}
	list, ok := v.([]interface{})
	if !ok {
		return nil
	}
	var result []string
	for _, item := range list {
		if s, ok := item.(string); ok {
			result = append(result, s)
		}
	}
	return result
}

// GenerateCommands converts a Target into shell commands that the
// build tool's executor can run. This bridges Starlark declarations
// to actual build/test commands.
//
// Each rule type maps to a standard set of commands:
//   - py_library  → uv pip install + pytest
//   - go_library  → go build + go test + go vet
//   - ruby_library → bundle install + rake test
//   - ts_library  → npm ci + package-owned test script
//   - rust_library → cargo build + cargo test/tarpaulin
//   - elixir_library → mix deps.get + mix test
func GenerateCommands(t Target) []string {
	switch t.Rule {
	case "py_library":
		runner := t.TestRunner
		if runner == "" {
			runner = "pytest"
		}
		if runner == "pytest" {
			return []string{
				`uv pip install --system -e ".[dev]"`,
				"python -m pytest --cov --cov-report=term-missing",
			}
		}
		return []string{
			`uv pip install --system -e ".[dev]"`,
			"python -m unittest discover tests/",
		}

	case "py_binary":
		return []string{
			`uv pip install --system -e ".[dev]"`,
			"python -m pytest --cov --cov-report=term-missing",
		}

	case "go_library", "go_binary":
		return []string{
			"go build ./...",
			"go test ./... -v -cover",
			"go vet ./...",
		}

	case "ruby_library", "ruby_binary":
		return []string{
			"bundle install --quiet",
			"bundle exec rake test",
		}

	case "ts_library", "ts_binary":
		commands := []string{"npm ci --quiet"}
		if t.TestRunner == "node" {
			return append(commands,
				"npm run build --silent",
				"npm run test:coverage --silent",
			)
		}
		return append(commands, "npm exec --offline -- vitest run --coverage")

	case "rust_library", "rust_binary":
		return []string{
			"cargo build",
			"cargo test",
		}

	case "elixir_library", "elixir_binary":
		return []string{
			"mix deps.get",
			"mix test --cover",
		}

	case "perl_library", "perl_binary":
		return []string{
			"cpanm --installdeps --quiet .",
			"prove -l -v t/",
		}

	case "java_library", "java_binary", "kotlin_library", "kotlin_binary":
		return []string{
			"gradle build",
			"gradle test",
		}

	case "dotnet_library", "dotnet_binary":
		// --disable-build-servers prevents the MSBuild background server from
		// persisting between steps, which causes port-binding failures on CI
		// when the same runner executes multiple build invocations.
		return []string{
			"dotnet build --disable-build-servers",
			"dotnet test --disable-build-servers",
		}

	default:
		return []string{fmt.Sprintf("echo 'Unknown rule: %s'", t.Rule)}
	}
}
