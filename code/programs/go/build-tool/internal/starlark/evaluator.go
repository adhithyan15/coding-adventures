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
// We use a simple heuristic: if any top-level (unindented) line of the BUILD
// file is a load() statement, a def statement or a call of a known rule (like
// "py_library("), it's Starlark. Otherwise it's shell.
package starlark

import (
	"errors"
	"fmt"
	"regexp"
	"strings"

	interpreter "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-interpreter"
	starlarkvm "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-vm"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/buildfile"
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

// utf8BOM is the byte order mark some Windows editors put at the start of a
// file. It is not part of the program.
const utf8BOM = "\xEF\xBB\xBF"

// starlarkLine matches a line that only a Starlark BUILD file holds: a load()
// or a call of a known rule, with or without a space before the parenthesis,
// a def statement, an assignment to _targets or a method call on it, or a
// load() that follows another statement after a ";". RE2 matches it in linear time.
var starlarkLine = regexp.MustCompile(`^(?:(?:load|(?:py|go|ruby|ts|rust|elixir|perl|java|kotlin|dotnet)_(?:library|binary))\s*\(|def\s|_targets\s*[=.])|;\s*load\s*\(`)

// IsStarlarkBuild checks whether a BUILD file contains Starlark code
// (as opposed to shell commands).
//
// Starlark indicators:
//   - load("...") statements
//   - Known rule function calls: py_library(, go_library(, etc.
//   - def statements (function definitions)
//   - assignments to _targets, the list a BUILD file declares, and method
//     calls on it (_targets.append(...))
//
// Every top-level line is looked at, not only the first: a docstring or an
// assignment before the load() must not turn a declaration into a shell
// script. An indented line counts only when it is the first significant one.
//
//	line                              Starlark?
//	-------------------------------   -----------------------------------
//	load("x", "y")    (anywhere)      yes
//	load ("x", "y")                   yes
//	X = 1 / then load(...)            yes, by the second line
//	X = 1; load("x", "y")             yes
//	_targets = [...]                  yes
//	_targets.append(x)                yes
//	    go_library(   (not first)     no, indented
//	echo "load(x)"                    no, the line does not start with it
//	echo "a; load(x)"                 yes: quoting is not parsed, and a
//	                                  wrong "yes" fails closed
//
// Other Starlark openings, such as "X = (" or "if True:", are not looked for:
// telling them from shell would need a parser. Run as shell they are syntax
// errors, so the run stops at that line, and a BUILD author can run any shell
// line anyway.
//
// If none of these are found, we treat it as a shell BUILD file.
func IsStarlarkBuild(content string) bool {
	first := true
	for _, line := range strings.Split(strings.TrimPrefix(content, utf8BOM), "\n") {
		trimmed := strings.TrimSpace(line)

		// Skip blank lines and comments.
		if trimmed == "" || strings.HasPrefix(trimmed, "#") {
			continue
		}

		topLevel := line[0] != ' ' && line[0] != '\t'
		if (first || topLevel) && starlarkLine.MatchString(trimmed) {
			return true
		}
		first = false
	}

	return false
}

// PanicError is a Starlark failure that must stop the run: the BUILD file, or a
// rule it loads, could not be read, evaluated or understood. Value is untrusted (it can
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

	// A BUILD file that cannot be read safely is not one to run as shell.
	content, err := buildfile.ReadPath(repoRoot, buildFilePath)
	if err != nil {
		return nil, &PanicError{Value: "reading BUILD file: " + err.Error()}
	}

	// The classifier ignores a byte order mark, so the evaluator must too.
	source := strings.TrimPrefix(string(content), utf8BOM)

	// Create a file resolver that resolves load() paths relative to repoRoot.
	// load("code/packages/starlark/library-rules/python_library.star", "py_library")
	// resolves to <repoRoot>/code/packages/starlark/library-rules/python_library.star
	fileResolver := func(label string) (string, error) {
		data, err := buildfile.Read(repoRoot, label, buildfile.MaxBytes)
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
	// The file is good Starlark that declares its targets wrongly: running it
	// as shell would hide that.
	targets, err := extractTargets(result.Variables)
	if err != nil {
		return nil, &PanicError{Value: "extracting targets from " + buildFilePath + ": " + err.Error()}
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
		// No _targets variable — the file declared no targets. That is valid
		// Starlark; the build tool refuses it as a BUILD file
		// (STARLARK_NO_TARGETS).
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

// lockedVitestCommand runs the Vitest that `npm ci` installed from the
// package's own lockfile, by path. `vitest.mjs` is the file Vitest's
// package.json names in `bin`.
//
// `npm exec --offline` and `npx` are not used: when the package does not
// install Vitest they run whatever copy sits in the machine's npm cache (or
// on PATH), which no lockfile pins (issue #24135). Node given a relative
// script path looks nowhere else, so a package without Vitest fails:
//
//	node_modules/vitest/vitest.mjs present  → that file runs
//	absent                                  → node: Cannot find module
//
// Forward slashes are valid for Node on Windows too, so one string serves
// every platform. The rule files and the other build tools render the same
// string; code/specs/fixtures/typescript-rule-commands-v1 holds them to it.
const lockedVitestCommand = "node node_modules/vitest/vitest.mjs run --coverage"

// GenerateCommands converts a Target into shell commands that the
// build tool's executor can run. This bridges Starlark declarations
// to actual build/test commands.
//
// Each rule type maps to a standard set of commands:
//   - py_library  → uv pip install + pytest
//   - go_library  → go build + go test + go vet
//   - ruby_library → bundle install + rake test
//   - ts_library  → npm ci + lockfile-installed Vitest, or package-owned scripts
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
		return append(commands, lockedVitestCommand)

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
