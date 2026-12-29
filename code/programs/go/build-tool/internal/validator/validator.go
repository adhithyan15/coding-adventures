// Package validator checks that BUILD files are consistent with the dependency
// graph the build tool inferred from package metadata.
//
// The core failure mode we're guarding against is "works in one build mode but
// not the other":
//   - A BUILD file reaches into sibling packages the graph does not know about.
//     Partial builds may skip those hidden prerequisites, and full builds may
//     execute in an order the BUILD file did not actually declare.
//   - A BUILD file for an isolated-env language (for example Python or
//     TypeScript) forgets to materialize a local prerequisite that is needed
//     when the package is built on a fresh runner.
//   - CI runs a forced full build on main, but conditional toolchain setup is
//     still wired to incremental diff outputs. That lets commands like mix,
//     bundle, uv, luarocks, or cpanm disappear only on the full-build path.
package validator

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"runtime"
	"sort"
	"strings"

	directedgraph "github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/executor"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/starlark"
)

// Languages in this set are expected to materialize their transitive local
// prerequisites directly in BUILD so they can run correctly on a fresh runner
// even when built in isolation.
var requiresExplicitPrereqs = map[string]bool{
	"python":     true,
	"typescript": true,
	"perl":       true,
	"ocaml":      true,
}

// Languages in this set are installed conditionally by the main CI workflow.
// If main also forces a full build, detect-job outputs must be normalized so
// these toolchains are always enabled on that path.
var ciManagedToolchainLanguages = map[string]bool{
	"python":     true,
	"ruby":       true,
	"typescript": true,
	"rust":       true,
	"elixir":     true,
	"lua":        true,
	"perl":       true,
	"dart":       true,
	"swift":      true,
	"haskell":    true,
	"ocaml":      true,
	// C/C++: CI installs Clang alongside GCC on Linux and MSVC on Windows so the
	// pure-ISO multi-compiler check has all three across the matrix. Adding this
	// makes validateCIFullBuildToolchains require ci.yml to bind needs_cpp and
	// force it on the main full-build path.
	"cpp": true,
}

// ValidateBuildFiles returns an error describing every package whose BUILD file
// is inconsistent with the inferred dependency graph.
func ValidateBuildFiles(packages []discovery.Package, graph *directedgraph.Graph) error {
	return ValidateBuildFilesAgainst(packages, packages, graph)
}

// ValidateBuildFilesAgainst checks only `packages`, but resolves every name and
// path it meets against `known`.
//
// The two differ on a CI shard. A shard builds a subset of the repo, and a
// package's test-only dependencies (a cpanfile `on 'test'` block, for one) are
// not graph edges, so they are not pulled into that subset. Resolving names
// against the subset alone left those dependencies unknown. The packages they
// in turn require then looked like undeclared references, so a shard failed or
// passed depending on which packages it happened to hold (X-7: shards 14 and
// 15 of every main run since July).
//
//	known    = every package on this platform   → names and paths resolve
//	packages = the packages this run builds     → the ones that are checked
func ValidateBuildFilesAgainst(packages, known []discovery.Package, graph *directedgraph.Graph) error {
	root := validationRoot(known)
	return validateBuildFiles(newReader(root, DiskFiles(root)), packages, known, graph)
}

// validateBuildFiles is ValidateBuildFilesAgainst with its reads injected.
func validateBuildFiles(r *reader, packages, known []discovery.Package, graph *directedgraph.Graph) error {
	if graph == nil {
		return nil
	}

	pathToPkg := make(map[string]string, len(known))
	pythonKnownNames := make(map[string]string)
	for _, pkg := range known {
		pathToPkg[filepath.Clean(pkg.Path)] = pkg.Name
		if pkg.Language == "python" {
			pythonKnownNames["coding-adventures-"+strings.ToLower(filepath.Base(pkg.Path))] = pkg.Name
		}
	}
	perlKnownNames := buildPerlKnownNames(r, known)

	var problems []string
	for _, pkg := range packages {
		if pkg.IsStarlark {
			continue
		}
		if pkg.Language == "unknown" {
			continue
		}

		referenced := referencedPackages(pkg, pathToPkg)
		referencedFuzzy := referencedPackagesFuzzy(pkg, pathToPkg)
		if len(referenced) == 0 && len(referencedFuzzy) == 0 && !requiresExplicitPrereqs[pkg.Language] {
			continue
		}

		prereqs := transitivePredecessors(graph, pkg.Name)
		declaredDeps := parseDeclaredBuildDeps(pkg)
		declaredClosure := make(map[string]bool)
		for dep := range declaredDeps {
			if !graph.HasNode(dep) {
				problems = append(problems, fmt.Sprintf("%s (%s): declared build-tool dependency %q is not in the resolved graph", pkg.Name, buildFileLabel(pkg.Path), dep))
				continue
			}
			declaredClosure[dep] = true
			for prerequisite := range transitivePredecessors(graph, dep) {
				declaredClosure[prerequisite] = true
			}
		}
		allowedDirectRefs := allowedDirectRefsFromMetadata(r, pkg, pythonKnownNames, perlKnownNames, graph)
		for dep := range declaredDeps {
			if allowedDirectRefs == nil {
				allowedDirectRefs = make(map[string]bool)
			}
			allowedDirectRefs[dep] = true
		}
		delete(referenced, pkg.Name)      // Self-references are allowed.
		delete(referencedFuzzy, pkg.Name) // Self-references are allowed.

		var hidden []string
		for dep := range referenced {
			if !prereqs[dep] && !allowedDirectRefs[dep] {
				hidden = append(hidden, dep)
			}
		}
		sort.Strings(hidden)

		// Use fuzzy resolution for the missing-prereq check: BUILD files
		// often point at subdirectories (e.g. ../sha512/lib) rather than
		// the package root, and those should satisfy the prereq.
		var missing []string
		if requiresExplicitPrereqs[pkg.Language] && !isIntentionalSkipBuild(pkg) {
			for dep := range prereqs {
				if !referencedFuzzy[dep] && !declaredClosure[dep] {
					missing = append(missing, dep)
				}
			}
			sort.Strings(missing)
		}

		if len(hidden) == 0 && len(missing) == 0 {
			continue
		}

		var parts []string
		if len(hidden) > 0 {
			parts = append(parts, fmt.Sprintf("undeclared local package refs: %s", strings.Join(hidden, ", ")))
		}
		if len(missing) > 0 {
			parts = append(parts, fmt.Sprintf("missing prerequisite refs for standalone builds: %s", strings.Join(missing, ", ")))
		}

		problems = append(problems, fmt.Sprintf("%s (%s): %s", pkg.Name, buildFileLabel(pkg.Path), strings.Join(parts, "; ")))
	}

	if ciProblem := validateCIFullBuildToolchains(r, packages); ciProblem != "" {
		problems = append(problems, ciProblem)
	}
	problems = append(problems, validateNoSilentlyTruncatedCommands(packages)...)
	problems = append(problems, validateWindowsEnvAssignments(r, packages)...)
	problems = append(problems, validateWindowsBuildLines(packages)...)
	problems = append(problems, validateNoUnlockedVitest(r, packages)...)
	problems = append(problems, validateWindowsPOSIXSyntax(packages)...)
	problems = append(problems, validateLuaIsolatedBuildFiles(r, packages)...)
	problems = append(problems, validatePerlBuildFiles(r, packages)...)
	problems = append(problems, validateRustWorkspaceMembers(r, packages)...)
	problems = append(problems, validateHaskellDarwinLinker(r, packages)...)

	// A file that could not be read has not passed any check.
	problems = append(problems, r.problems()...)

	if len(problems) == 0 {
		return nil
	}

	sort.Strings(problems)
	return fmt.Errorf(
		"BUILD/CI validation failed:\n  - %s\nFix the BUILD file or CI workflow so metadata dependencies and toolchain setup stay correct on clean standalone and full-build runs.",
		strings.Join(problems, "\n  - "),
	)
}

func buildFileLabel(pkgPath string) string {
	buildFile := discovery.GetBuildFileForPlatform(pkgPath, runtime.GOOS)
	if buildFile == "" {
		return filepath.Join(pkgPath, "BUILD")
	}
	return buildFile
}

var relPathRe = regexp.MustCompile(`(?:\.\.?[/\\][^ \t\r\n"'&|;()]+)+`)

var buildToolDepsRe = regexp.MustCompile(`(?m)#\s*build-tool:\s*deps\s*=\s*(.+)$`)

// parseDeclaredBuildDeps extracts package names declared via a
// "# build-tool: deps=pkg1 pkg2" comment at the top of a BUILD/BUILD_windows
// file. This is the escape hatch for a BUILD script that legitimately
// reaches into a sibling package the language-specific manifest parser has
// no way to see — most commonly a native library staged from another
// language's package (e.g. a Rust cdylib a Swift package links against via
// shell commands, invisible to the Package.swift .package(path:) scanner).
// Declaring the dependency here documents the relationship for humans and
// tells the validator it's intentional rather than a hidden coupling the
// inferred dependency graph doesn't know about — the same role
// allowedDirectRefsFromMetadata's perl cpanfile parsing plays for perl.
//
// pkg.BuildContent holds the raw text of whichever BUILD file the running
// platform selected (see discovery.getBuildFile), so this only sees the
// comment when it's present in the file actually used for validation —
// matching how referencedPackages only sees that same file's commands.
func parseDeclaredBuildDeps(pkg discovery.Package) map[string]bool {
	match := buildToolDepsRe.FindStringSubmatch(pkg.BuildContent)
	if match == nil {
		return nil
	}
	declared := make(map[string]bool)
	for _, raw := range strings.FieldsFunc(match[1], func(r rune) bool {
		return r == ',' || r == ' ' || r == '\t'
	}) {
		if raw != "" {
			declared[raw] = true
		}
	}
	return declared
}

func referencedPackages(pkg discovery.Package, pathToPkg map[string]string) map[string]bool {
	found := make(map[string]bool)
	for _, command := range pkg.BuildCommands {
		for _, raw := range relPathRe.FindAllString(command, -1) {
			name, ok := resolvePackageRef(pkg.Path, raw, pathToPkg)
			if ok {
				found[name] = true
			}
		}
	}
	return found
}

// referencedPackagesFuzzy is like referencedPackages but uses ancestor-walking
// resolution so that subdirectory references (e.g. ../sha512/lib) resolve to
// their parent package.
func referencedPackagesFuzzy(pkg discovery.Package, pathToPkg map[string]string) map[string]bool {
	found := make(map[string]bool)
	for _, command := range pkg.BuildCommands {
		for _, raw := range relPathRe.FindAllString(command, -1) {
			name, ok := resolvePackageRefFuzzy(pkg.Path, raw, pathToPkg)
			if ok {
				found[name] = true
			}
		}
	}
	return found
}

func resolvePackageRef(pkgPath, raw string, pathToPkg map[string]string) (string, bool) {
	normalized := strings.ReplaceAll(raw, "\\", "/")
	abs := filepath.Clean(filepath.Join(pkgPath, filepath.FromSlash(normalized)))
	name, ok := pathToPkg[abs]
	return name, ok
}

// resolvePackageRefFuzzy is like resolvePackageRef but also walks up the
// directory tree. BUILD files often reference subdirectories of a sibling
// package (e.g. ../sha512/lib) rather than the package root. This variant
// is used only for the "missing prerequisite" check so that legitimate
// subdirectory references count as satisfying a declared dependency.
func resolvePackageRefFuzzy(pkgPath, raw string, pathToPkg map[string]string) (string, bool) {
	normalized := strings.ReplaceAll(raw, "\\", "/")
	abs := filepath.Clean(filepath.Join(pkgPath, filepath.FromSlash(normalized)))
	for dir := abs; ; dir = filepath.Dir(dir) {
		if name, ok := pathToPkg[dir]; ok {
			return name, true
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			break
		}
	}
	return "", false
}

func transitivePredecessors(graph *directedgraph.Graph, node string) map[string]bool {
	visited := make(map[string]bool)
	queue := []string{node}

	for len(queue) > 0 {
		current := queue[0]
		queue = queue[1:]

		preds, err := graph.Predecessors(current)
		if err != nil {
			continue
		}

		for _, pred := range preds {
			if visited[pred] {
				continue
			}
			visited[pred] = true
			queue = append(queue, pred)
		}
	}

	return visited
}

func allowedDirectRefsFromMetadata(
	r *reader,
	pkg discovery.Package,
	pythonKnownNames map[string]string,
	perlKnownNames map[string]string,
	graph *directedgraph.Graph,
) map[string]bool {
	switch pkg.Language {
	case "python":
		return parsePythonOptionalDeps(r, pkg, pythonKnownNames)
	case "perl":
		direct := parsePerlTestDeps(r, pkg, perlKnownNames)
		if len(direct) == 0 {
			return nil
		}
		allowed := make(map[string]bool, len(direct))
		for dep := range direct {
			allowed[dep] = true
			for prerequisite := range transitivePredecessors(graph, dep) {
				allowed[prerequisite] = true
			}
		}
		return allowed
	default:
		return nil
	}
}

var perlDeclaredNameRe = regexp.MustCompile(`(?m)\bNAME\s*=>\s*['"]([^'"]+)['"]`)
var perlTestBlockRe = regexp.MustCompile(`(?i)\bon\s*['"]test['"]\s*=>\s*sub\s*\{`)
var perlRequiresRe = regexp.MustCompile(`(?i)\brequires\s*['"]([^'"]+)['"]`)

func buildPerlKnownNames(r *reader, packages []discovery.Package) map[string]string {
	known := make(map[string]string)
	for _, pkg := range packages {
		if pkg.Language != "perl" {
			continue
		}
		base := strings.TrimPrefix(pkg.Name, "perl/")
		known[strings.ToLower(base)] = pkg.Name
		known["coding-adventures-"+strings.ToLower(base)] = pkg.Name
		known["coding_adventures_"+strings.ReplaceAll(strings.ToLower(base), "-", "_")] = pkg.Name

		makefile, ok := r.read(filepath.Join(pkg.Path, "Makefile.PL"), maxMetadataFileBytes)
		if !ok {
			continue
		}
		if match := perlDeclaredNameRe.FindSubmatch(makefile); len(match) == 2 {
			known[strings.ToLower(string(match[1]))] = pkg.Name
		}
	}
	return known
}

func parsePerlTestDeps(r *reader, pkg discovery.Package, knownNames map[string]string) map[string]bool {
	data, ok := r.read(filepath.Join(pkg.Path, "cpanfile"), maxMetadataFileBytes)
	if !ok {
		return nil
	}

	allowed := make(map[string]bool)
	inTestBlock := false
	blockDepth := 0
	for _, rawLine := range strings.Split(string(data), "\n") {
		line := strings.SplitN(rawLine, "#", 2)[0]
		if !inTestBlock && perlTestBlockRe.MatchString(line) {
			inTestBlock = true
		}
		if !inTestBlock {
			continue
		}
		for _, match := range perlRequiresRe.FindAllStringSubmatch(line, -1) {
			if len(match) != 2 {
				continue
			}
			if packageName, ok := knownNames[strings.ToLower(strings.TrimSpace(match[1]))]; ok {
				allowed[packageName] = true
			}
		}
		blockDepth += strings.Count(line, "{") - strings.Count(line, "}")
		if blockDepth <= 0 {
			inTestBlock = false
			blockDepth = 0
		}
	}
	return allowed
}

func isIntentionalSkipBuild(pkg discovery.Package) bool {
	if len(pkg.BuildCommands) == 0 {
		return false
	}
	for _, command := range pkg.BuildCommands {
		lower := strings.ToLower(strings.TrimSpace(command))
		if !strings.HasPrefix(lower, "echo ") {
			return false
		}
		if !strings.Contains(lower, "skip") && !strings.Contains(lower, "not supported") {
			return false
		}
	}
	return true
}

func parsePythonOptionalDeps(r *reader, pkg discovery.Package, knownNames map[string]string) map[string]bool {
	pyproject := filepath.Join(pkg.Path, "pyproject.toml")
	data, ok := r.read(pyproject, maxMetadataFileBytes)
	if !ok {
		return nil
	}

	allowed := make(map[string]bool)
	inOptional := false
	inArray := false
	re := regexp.MustCompile(`["']([^"']+)["']`)

	for _, line := range strings.Split(string(data), "\n") {
		trimmed := strings.TrimSpace(line)

		if !inArray && strings.HasPrefix(trimmed, "[") && strings.HasSuffix(trimmed, "]") {
			inOptional = trimmed == "[project.optional-dependencies]"
			continue
		}

		if !inOptional {
			continue
		}

		if !inArray {
			if !strings.Contains(trimmed, "=") {
				continue
			}
			afterEq := strings.TrimSpace(strings.SplitN(trimmed, "=", 2)[1])
			if !strings.HasPrefix(afterEq, "[") {
				continue
			}
			for dep := range extractMetadataDeps(afterEq, knownNames, re) {
				allowed[dep] = true
			}
			if strings.Contains(afterEq, "]") {
				continue
			}
			inArray = true
			continue
		}

		for dep := range extractMetadataDeps(trimmed, knownNames, re) {
			allowed[dep] = true
		}
		if strings.Contains(trimmed, "]") {
			inArray = false
		}
	}

	return allowed
}

func extractMetadataDeps(line string, knownNames map[string]string, re *regexp.Regexp) map[string]bool {
	found := make(map[string]bool)
	for _, match := range re.FindAllStringSubmatch(line, -1) {
		if len(match) < 2 {
			continue
		}
		depName := regexp.MustCompile(`[>=<!~\s;]`).Split(match[1], 2)[0]
		depName = strings.TrimSpace(strings.ToLower(depName))
		if pkgName, ok := knownNames[depName]; ok {
			found[pkgName] = true
		}
	}
	return found
}

func validateCIFullBuildToolchains(r *reader, packages []discovery.Package) string {
	repoRoot := inferRepoRoot(packages)
	if repoRoot == "" {
		return ""
	}

	ciPath := filepath.Join(repoRoot, ".github", "workflows", "ci.yml")
	data, ok := r.read(ciPath, maxWorkflowBytes)
	if !ok {
		return ""
	}

	workflow := string(data)
	if !strings.Contains(workflow, "Full build on main merge") {
		return ""
	}

	var missingOutputBinding []string
	var missingMainForce []string

	for _, lang := range languagesNeedingCIToolchains(packages) {
		outputPattern := regexp.MustCompile(
			fmt.Sprintf(
				`needs_%s:\s*\$\{\{\s*steps\.toolchains\.outputs\.needs_%s\s*\}\}`,
				regexp.QuoteMeta(lang),
				regexp.QuoteMeta(lang),
			),
		)
		if !outputPattern.MatchString(workflow) {
			missingOutputBinding = append(missingOutputBinding, lang)
		}

		if !strings.Contains(workflow, fmt.Sprintf("needs_%s=true", lang)) {
			missingMainForce = append(missingMainForce, lang)
		}
	}

	if len(missingOutputBinding) == 0 && len(missingMainForce) == 0 {
		return ""
	}

	var parts []string
	if len(missingOutputBinding) > 0 {
		parts = append(parts, fmt.Sprintf(
			"detect outputs for forced main full builds are not normalized through steps.toolchains for: %s",
			strings.Join(missingOutputBinding, ", "),
		))
	}
	if len(missingMainForce) > 0 {
		parts = append(parts, fmt.Sprintf(
			"forced main full-build path does not explicitly enable toolchains for: %s",
			strings.Join(missingMainForce, ", "),
		))
	}

	return fmt.Sprintf(
		"%s: %s",
		filepath.ToSlash(ciPath),
		strings.Join(parts, "; "),
	)
}

// validateNoSilentlyTruncatedCommands rejects BUILD commands that do not run
// the whole thing the author wrote, without saying so.
//
// A BUILD file is not a shell script. `discovery.readLines` splits it on
// newlines and the executor runs EACH LINE as its own shell invocation, so a
// line-continuation character does not continue anything — it is handed to the
// shell as part of an otherwise-truncated command, and the following lines run
// as commands of their own.
//
// The failure mode is the dangerous kind: quiet and partial. `lang-aot`'s first
// BUILD file wrapped a `cargo test` invocation over 40 lines, so CI ran only
// the bare `cargo test -p lang-aot --lib` head of it — 15 tests instead of the
// ~1200 in the 39 listed targets — and then failed 40 bogus commands with
// `sh: --: invalid option`. Every listed target LOOKED watched; none were.
//
// Two shapes are rejected:
//
//   - A trailing continuation character. Which one it is depends on the shell
//     that will actually run the line: `executor.shellCommandForOS` sends
//     `BUILD_windows` through `cmd /C` (continuation `^`, and `\` is the PATH
//     SEPARATOR) and everything else through `sh -c` (continuation `\`).
//     Checking `\` unconditionally would reject three correct Perl
//     `BUILD_windows` lines that legitimately end `prove -l -v t\` and take the
//     Windows CI gate down with them.
//
//   - A trailing bare `&`. `sh -c 'false &'` exits 0 — the command is
//     backgrounded and its real status discarded, so `executor.runCommands`
//     records a build that never passed. `&&`, `|` and unbalanced quotes are
//     all loud (syntax error, non-zero exit), so `&` is the only other quiet
//     shape.
//
// Both are reported with the offending command text rather than a line number:
// `BuildCommands` is the comment- and blank-stripped list, so its index is not
// the file line and would point somewhere misleading.
func validateNoSilentlyTruncatedCommands(packages []discovery.Package) []string {
	var problems []string
	for _, pkg := range packages {
		if pkg.IsStarlark {
			continue
		}
		buildFile := buildFileLabel(pkg.Path)
		continuation, shell := continuationCharForBuildFile(buildFile)

		for _, command := range pkg.BuildCommands {
			trimmed := strings.TrimSpace(command)
			switch {
			case strings.HasSuffix(trimmed, continuation):
				problems = append(problems, fmt.Sprintf(
					"%s (%s): command ends with the %s line-continuation character %q: %q. "+
						"A BUILD file is not a shell script — each line is run as its own "+
						"%s, so this silently truncates the command instead of continuing "+
						"it. Put the whole command on one line.",
					pkg.Name, buildFile, shell, continuation, truncateForMessage(trimmed), shell,
				))
			case strings.HasSuffix(trimmed, "&") && !strings.HasSuffix(trimmed, "&&"):
				problems = append(problems, fmt.Sprintf(
					"%s (%s): command ends with a bare `&`: %q. That backgrounds it and "+
						"discards its exit status, so a failing build reports success. "+
						"Run it in the foreground.",
					pkg.Name, buildFile, truncateForMessage(trimmed),
				))
			}
		}
	}
	return problems
}

// commandPositionAssignment matches a POSIX `VAR=` assignment where a shell
// expects a command name: at the start of the line, or right after `(`, `;`,
// `&`/`&&` or `|`/`||`.
//
//	FOO=bar cmd                      start of line
//	(cd ../dep && FOO=bar cmd)       after `&&`, inside a subshell
//
// `cmd /C` has no inline assignment. It reads `FOO` as the program to run: on a
// case-insensitive filesystem `RUSTC=...` even resolves to rustup's `rustc.exe`
// proxy, which dies with "unknown proxy name: 'RUSTC'".
var commandPositionAssignment = regexp.MustCompile(`(?:^|[(;&|]\s*)([A-Za-z_][A-Za-z0-9_]*)=`)

// validateWindowsEnvAssignments rejects a shared BUILD file that Windows would
// run with a POSIX environment assignment `cmd /C` cannot execute.
//
// The executor already rewrites the simple shape, a leading `VAR=value cmd`
// or `VAR="value" cmd`, into cmd's `set "VAR=value"&& cmd`
// (executor.RewriteInlineEnvPrefixForWindows). This check applies that same
// rewrite first. It then reports any assignment still in command position:
//
//   - a value the rewrite refuses to translate, e.g. `RUSTC="$(rustup which
//     rustc)" cargo ...` or `PERL5LIB=$(cd ../aes && pwd)/lib ...`;
//   - an assignment after `&&`, `;` or `(`, which the rewrite never touches.
//
// Truth table, for a package with no BUILD_windows:
//
//	BUILD line                               after rewrite                  verdict
//	RUSTDOCFLAGS="-D warnings" cargo doc     set "RUSTDOCFLAGS=..."&& ...   ok
//	RUSTC="$(rustup which rustc)" cargo ...  unchanged                      reject
//	(cd ../x && NPM_CONFIG_CACHE=c npm i)    unchanged                      reject
//	cargo test -p widget                     unchanged, no assignment       ok
//
// Known limits, none reached by any BUILD in the repo today: a `;` or `&`
// inside a quoted argument (`python -c "import x; y=1"`) can trip it, and an
// assignment after `then` or `{`, or a single-quoted value (`FOO='a b' cmd`,
// which the rewrite mistranslates), slips past it. It is a guard for the
// common shapes, not a shell parser.
//
// Only the file Windows actually resolves is checked: once a package has a
// BUILD_windows, that hand-written file is what runs there, and its author
// chose its syntax deliberately. Before this check, journal-mosaic-app,
// spice-mosaic-app and three board-vm-uno-r4 crates each failed on Windows
// only when something rebuilt them there, long after the line was written.
func validateWindowsEnvAssignments(r *reader, packages []discovery.Package) []string {
	var problems []string
	for _, pkg := range packages {
		windowsBuild := discovery.GetBuildFileForPlatform(pkg.Path, "windows")
		if windowsBuild == "" || filepath.Base(windowsBuild) != "BUILD" {
			continue
		}
		lines, _ := readBuildLines(r, windowsBuild)
		for _, line := range lines {
			rewritten := executor.RewriteInlineEnvPrefixForWindows(line)
			match := commandPositionAssignment.FindStringSubmatch(rewritten)
			if match == nil {
				continue
			}
			problems = append(problems, fmt.Sprintf(
				"%s (%s): %q sets %s in a way `cmd /C` cannot run on Windows (cmd reads %s as "+
					"the command name). Add a BUILD_windows that uses cmd's "+
					"`set \"%s=...\" && command` form.",
				pkg.Name, buildFileLabel(pkg.Path), truncateForMessage(line), match[1], match[1], match[1],
			))
			break
		}
	}
	return problems
}

// validateWindowsBuildLines rejects `BUILD_windows` lines that cannot run as
// the build tool runs them.
//
// Every non-comment line of a BUILD file is its own `cmd /C` invocation on
// Windows (`executor.shellCommandForOS`), started in the package directory.
// That is not a PowerShell session and not a batch file, and two kinds of
// line written as if it were one fail there:
//
//   - PowerShell (`$env:X = "y"`, `$ErrorActionPreference = "Stop"`,
//     `Set-Location ..`, `Write-Host`, `if (-not $?) { ... }`): cmd.exe reads
//     the line as a program name and fails ("The filename, directory name, or
//     volume label syntax is incorrect").
//   - `%~dp0` (the batch file's own directory): it expands only inside a .bat
//     file, so `pushd %~dp0..` fails ("The system cannot find the path
//     specified").
//
// Neither shows up until Windows CI happens to rebuild the package, which for
// a leaf package can be months later and on someone else's PR (a change to
// the shared `parser` crate rebuilt ~735 packages and found five). So this
// reads `BUILD_windows` directly, on every host, rather than only the BUILD
// file chosen for the current one.
//
// Harmless leftovers are allowed: `rem`, `@echo off` and `if errorlevel` run
// under `cmd /C` without failing (they only do nothing useful).
func validateWindowsBuildLines(packages []discovery.Package) []string {
	var problems []string
	for _, pkg := range packages {
		path := filepath.Join(pkg.Path, "BUILD_windows")
		data, problem := readWindowsBuildFile(path)
		if problem != "" {
			problems = append(problems, fmt.Sprintf("%s (BUILD_windows): %s", pkg.Name, problem))
		}
		if data == nil {
			continue
		}
		// A Starlark BUILD_windows is evaluated, not run line by line: a
		// `"""` docstring line is not an unclosed quote (#24238). Classify the
		// bytes as read, as discovery does: the classifier drops one byte-order
		// mark itself, so trimming first would drop a second and call a file
		// Starlark that runs as shell.
		if starlark.IsStarlarkBuild(string(data)) {
			continue
		}
		// A file saved by a Windows editor can start with a UTF-8 byte-order
		// mark; TrimSpace keeps U+FEFF, which would hide the first line's `$`.
		data = bytes.TrimPrefix(data, []byte("\xEF\xBB\xBF"))
		for number, line := range strings.Split(string(data), "\n") {
			trimmed := strings.TrimSpace(line)
			if trimmed == "" || strings.HasPrefix(trimmed, "#") {
				continue
			}
			if reason := windowsBuildLineProblem(trimmed); reason != "" {
				problems = append(problems, fmt.Sprintf(
					"%s (BUILD_windows line %d): %s: %q. Each line runs as its own `cmd /C` "+
						"from the package directory; write one command per line, and "+
						"`cd <dir> && <command>` for a step elsewhere.",
					pkg.Name, number+1, reason, truncateForMessage(trimmed),
				))
			}
		}
	}
	return problems
}

// maxWindowsBuildFileBytes bounds what the check reads: a BUILD file is a
// handful of commands, so anything larger is not one worth parsing.
const maxWindowsBuildFileBytes = 1 << 20

// readWindowsBuildFile reads a package's BUILD_windows for checking. A missing
// file is no file (nil, ""). Anything else that stops the check (a symlink,
// which could point at /dev/zero or a FIFO, a non-regular file, an oversized
// file, a read error) is reported rather than passed: failing open would let
// exactly the broken file this check exists for slip through.
func readWindowsBuildFile(path string) ([]byte, string) {
	info, err := os.Lstat(path)
	if errors.Is(err, fs.ErrNotExist) {
		return nil, ""
	}
	if err != nil {
		return nil, fmt.Sprintf("cannot inspect: %v", err)
	}
	if !info.Mode().IsRegular() {
		return nil, "is not a regular file (a symlink or device); write the commands in the file itself"
	}
	if info.Size() > maxWindowsBuildFileBytes {
		return nil, fmt.Sprintf("is %d bytes, over the %d-byte limit for a BUILD file", info.Size(), maxWindowsBuildFileBytes)
	}
	// Bounded, and refused if the file was swapped after the look above.
	data, _, err := readStableRegularFile(path, maxWindowsBuildFileBytes)
	if err != nil {
		return nil, fmt.Sprintf("cannot read: %v", err)
	}
	return data, ""
}

// powershellCmdlet matches a PowerShell Verb-Noun cmdlet as cmdlets are
// written: a verb, a hyphen and a capitalised noun (`Remove-Item`,
// `Test-Path`, `Invoke-WebRequest`, `Import-Module`). The capital keeps
// ordinary hyphenated programs (`test-runner`, `copy-tool`) out; a script
// writing cmdlets in lower case is rare and fails loudly under cmd anyway.
var powershellCmdlet = regexp.MustCompile(`^(?i:[a-z]+)-[A-Z][A-Za-z]+\b`)

// powershellVariable matches the PowerShell variables a build line would lean
// on, braced or not, anywhere in a command: `$env:X`, `${env:X}`,
// `$LASTEXITCODE`, `$null`, `$global:`/`$script:` scoped names.
// (`$?` is left out: POSIX shells share it.)
// `$_` and `$PWD` are left out too: POSIX shells define both.
var powershellVariable = regexp.MustCompile(`(?i)\$\{?(env:|global:|script:|lastexitcode\b|null\b|true\b|false\b|psscriptroot\b|psversiontable\b)`)

// batchSelfReference matches a batch file's reference to itself (`%0`,
// `%~dp0`, `%~f0`, `%~dpnx0`), which expands only inside a .bat file.
var batchSelfReference = regexp.MustCompile(`(?i)%(~[a-z]*)?0`)

// shellHandOff matches a command that hands its work to another shell, where
// `$` and cmdlets belong to that shell: `powershell -Command "..."`,
// `pwsh -File ...`, `bash -c "..."`, `sh -c "..."`.
var shellHandOff = regexp.MustCompile(`(?i)^(powershell|pwsh|bash|sh)(\.exe)?(\s|$)`)

// bareScript matches a command that is a `.ps1` script run directly: cmd runs
// it through the file association (an editor, by default), not PowerShell.
var bareScript = regexp.MustCompile(`(?i)^\S*\.ps1\b`)

// cmdCommands splits a line into the commands cmd runs, at the `&&`, `||`,
// `&` and `|` that are outside double quotes. A quoted payload
// (`powershell -Command "a && b"`) stays inside its own command.
func cmdCommands(line string) []string {
	var commands []string
	start, quoted := 0, false
	for i := 0; i < len(line); i++ {
		switch c := line[i]; {
		case c == '"':
			quoted = !quoted
		case !quoted && (c == '&' || c == '|'):
			commands = append(commands, line[start:i])
			if i+1 < len(line) && line[i+1] == c {
				i++
			}
			start = i + 1
		}
	}
	return append(commands, line[start:])
}

// unquoted returns a command with its double-quoted spans removed, so a `;`
// inside an argument (`node -e "a; if (b) c"`) is not read as cmd's.
func unquoted(command string) string {
	var out strings.Builder
	quoted := false
	for _, r := range command {
		if r == '"' {
			quoted = !quoted
			continue
		}
		if !quoted {
			out.WriteRune(r)
		}
	}
	return out.String()
}

// powershellAfterSemicolon matches a PowerShell statement after a `;`:
// `if (` or a Verb-Noun cmdlet in any case. PowerShell variables are caught by
// powershellVariable wherever they are; a bare `$` or `exit` after `;` is as
// likely POSIX. (A POSIX `if ...; then ...; fi` also has `;`s; that is
// validateWindowsPOSIXSyntax's concern, in windows_posix_syntax.go.)
var powershellAfterSemicolon = regexp.MustCompile(`(?i);\s*(if\s*\(|[a-z]+-[a-z]+\b)`)

// windowsBuildLineProblem says why a `BUILD_windows` line cannot run under
// `cmd /C`, or returns "" when it can.
//
// The line is checked command by command. A command that hands its work to
// another shell (`powershell -Command "..."`, `bash -c "..."`) is exempt: its
// `$` belongs to that shell; the site BUILD files use PowerShell this way and
// several TypeScript packages use bash. Every other command is cmd's to run,
// including one after such a hand-off (`powershell ... && cargo test $env:F`).
func windowsBuildLineProblem(line string) string {
	for _, command := range cmdCommands(line) {
		command = strings.TrimSpace(strings.TrimPrefix(strings.TrimSpace(command), "("))
		if command == "" || shellHandOff.MatchString(command) {
			continue
		}
		if problem := windowsCommandProblem(command); problem != "" {
			return problem
		}
	}
	return ""
}

// windowsCommandProblem checks one command of a `BUILD_windows` line.
func windowsCommandProblem(command string) string {
	lower := strings.ToLower(command)
	switch {
	case strings.HasPrefix(command, "$"):
		return "PowerShell variable or assignment"
	case powershellVariable.MatchString(command):
		return "PowerShell variable"
	case strings.Count(command, `"`)%2 != 0:
		return "an unclosed `\"` (cmd reads the rest of the line as one argument)"
	case powershellAfterSemicolon.MatchString(unquoted(command)):
		// cmd has no `;` separator: `npm test; exit 1` hands `; exit 1` to npm
		// as arguments, so the second statement never runs.
		return "a PowerShell statement after `;`, which is not a command separator under cmd (use `&&`)"
	case powershellCmdlet.MatchString(command),
		strings.HasPrefix(lower, "if (-not"),
		strings.HasPrefix(lower, "if ($"),
		strings.HasPrefix(lower, "if (test-path"),
		strings.HasPrefix(command, "["):
		return "PowerShell command"
	case bareScript.MatchString(command):
		return "a .ps1 script run directly (cmd opens it with its file association, not PowerShell; use `powershell -File`)"
	case batchSelfReference.MatchString(command):
		return "`%0` / `%~dp0`-style references expand only inside a batch file"
	}
	return ""
}

// continuationCharForBuildFile returns the line-continuation character of the
// shell that will actually run this BUILD file's lines, and a label for it.
//
// This distinction is load-bearing, not pedantry. `executor.shellCommandForOS`
// runs `BUILD_windows` through `cmd /C`, where the continuation character is
// `^` and `\` is the PATH SEPARATOR. Three Perl `BUILD_windows` files
// legitimately end their command `prove -l -v t\` — checking `\` there would
// reject correct code and take the Windows CI gate down with it.
func continuationCharForBuildFile(buildFile string) (continuation, shell string) {
	if strings.HasSuffix(filepath.ToSlash(buildFile), "BUILD_windows") {
		return "^", "`cmd /C`"
	}
	return `\`, "`sh -c`"
}

// truncateForMessage keeps a diagnostic readable when the offending command is
// a very long single line — which, given this check exists to force long
// commands onto one line, is the normal case.
func truncateForMessage(command string) string {
	const limit = 120
	if len(command) <= limit {
		return command
	}
	return command[:limit] + "…"
}

func validateLuaIsolatedBuildFiles(r *reader, packages []discovery.Package) []string {
	var problems []string
	localLuaRocks := make(map[string]string)
	for _, pkg := range packages {
		if pkg.Language != "lua" {
			continue
		}
		localLuaRocks[luaRockNameForPackagePath(pkg.Path)] = filepath.Base(pkg.Path)
	}

	for _, pkg := range packages {
		if pkg.Language != "lua" {
			continue
		}
		selfRock := "coding-adventures-" + strings.ReplaceAll(filepath.Base(pkg.Path), "_", "-")
		buildLines := make(map[string][]string)
		starlarkFiles := make(map[string]bool)
		for _, buildPath := range luaBuildFiles(pkg.Path) {
			lines, isStarlark := readBuildLines(r, buildPath)
			buildLines[filepath.Base(buildPath)] = lines
			starlarkFiles[filepath.Base(buildPath)] = isStarlark
			if len(lines) == 0 {
				continue
			}

			if target := firstForeignLuaRemove(lines, selfRock); target != "" {
				problems = append(problems, fmt.Sprintf(
					"%s: Lua BUILD removes unrelated rock %s; isolated package builds should only remove the package they are rebuilding",
					filepath.ToSlash(buildPath),
					target,
				))
			}

			stateMachineIndex := firstLineContainingAny(lines, "../state_machine", `..\state_machine`)
			directedGraphIndex := firstLineContainingAny(lines, "../directed_graph", `..\directed_graph`)
			if stateMachineIndex >= 0 && directedGraphIndex >= 0 && stateMachineIndex < directedGraphIndex {
				problems = append(problems, fmt.Sprintf(
					"%s: Lua BUILD installs state_machine before directed_graph; isolated LuaRocks builds require directed_graph first",
					filepath.ToSlash(buildPath),
				))
			}

			if (hasGuardedLocalLuaInstall(lines) ||
				(filepath.Base(buildPath) == "BUILD_windows" && hasLocalLuaSiblingInstall(lines))) &&
				!selfLuaInstallDisablesDeps(lines, selfRock) {
				problems = append(problems, fmt.Sprintf(
					"%s: Lua BUILD bootstraps sibling rocks but the final self-install does not pass --deps-mode=none or --no-manifest",
					filepath.ToSlash(buildPath),
				))
			}

			if selfLuaInstallDisablesDeps(lines, selfRock) {
				missingLocalDeps := missingLuaLocalDepsForSelfManagedBuild(r, pkg.Path, selfRock, lines, localLuaRocks)
				if len(missingLocalDeps) > 0 {
					problems = append(problems, fmt.Sprintf(
						"%s: Lua BUILD self-install disables dependency resolution but does not bootstrap local rockspec dependencies: %s",
						filepath.ToSlash(buildPath),
						strings.Join(missingLocalDeps, ", "),
					))
				}
			}
		}

		// A Starlark BUILD_windows has no commands to compare with BUILD's.
		if starlarkFiles["BUILD_windows"] {
			continue
		}

		missingWindowsDeps := missingLuaSiblingInstalls(buildLines["BUILD"], buildLines["BUILD_windows"])
		if len(missingWindowsDeps) > 0 {
			problems = append(problems, fmt.Sprintf(
				"%s: Lua BUILD_windows is missing sibling installs present in BUILD: %s",
				filepath.ToSlash(filepath.Join(pkg.Path, "BUILD_windows")),
				strings.Join(missingWindowsDeps, ", "),
			))
		}

		missingWindowsHardening := missingLuaSiblingInstallHardening(buildLines["BUILD"], buildLines["BUILD_windows"])
		if len(missingWindowsHardening) > 0 {
			problems = append(problems, fmt.Sprintf(
				"%s: Lua BUILD_windows sibling installs are missing --deps-mode=none/--no-manifest hardening present in BUILD: %s",
				filepath.ToSlash(filepath.Join(pkg.Path, "BUILD_windows")),
				strings.Join(missingWindowsHardening, ", "),
			))
		}
	}
	return problems
}

func validatePerlBuildFiles(r *reader, packages []discovery.Package) []string {
	var problems []string
	for _, pkg := range packages {
		if pkg.Language != "perl" {
			continue
		}

		for _, buildPath := range luaBuildFiles(pkg.Path) {
			lines, _ := readBuildLines(r, buildPath)
			for _, line := range lines {
				if strings.Contains(line, "cpanm") &&
					strings.Contains(line, "Test2::V0") &&
					!strings.Contains(line, "--notest") {
					problems = append(problems, fmt.Sprintf(
						"%s: Perl BUILD bootstraps Test2::V0 without --notest; isolated Windows installs can fail while installing the test framework itself",
						filepath.ToSlash(buildPath),
					))
					break
				}
			}
		}
	}
	return problems
}

// validateRustWorkspaceMembers checks that every Rust package with a BUILD
// file is listed in code/packages/rust/Cargo.toml and that the workspace has
// no duplicate member entries.
//
// Root cause of the failure mode: when a PR adds packages to the repo and
// forgets to add them to the workspace, those packages build fine if you run
// `cargo test` from inside their directory on a branch that never merged them
// into the workspace. But on the PR merge commit, git's 3-way merge removes
// the stale workspace entry if the other side deleted it, leaving the package
// directory without a workspace home and causing Cargo to emit:
//
//	error: current package believes it's in a workspace when it's not
//
// Checking this at -validate-build-files time means the CI detect job catches
// the gap before any Rust toolchain is even installed.
func validateRustWorkspaceMembers(r *reader, packages []discovery.Package) []string {
	// Group Rust packages by the directory that contains their shared Cargo.toml
	// workspace. For example, packages under code/packages/rust/ share the
	// workspace at code/packages/rust/Cargo.toml, while standalone programs
	// under code/programs/rust/ have no shared workspace and are skipped.
	//
	// Only directories whose Cargo.toml defines a [workspace] section are
	// validated. Standalone programs (no parent Cargo.toml, or one without
	// [workspace]) are exempt — they are intentionally self-contained.
	type workspaceGroup struct {
		cargoPath string
		data      []byte
		pkgs      []discovery.Package
	}
	groups := make(map[string]*workspaceGroup) // workspace dir → group

	for _, pkg := range packages {
		if pkg.Language != "rust" {
			continue
		}
		parentDir := filepath.Dir(pkg.Path)
		if g, already := groups[parentDir]; already {
			if g.data != nil {
				g.pkgs = append(g.pkgs, pkg)
			}
			continue
		}
		cargoPath := filepath.Join(parentDir, "Cargo.toml")
		data, ok := r.read(cargoPath, maxMetadataFileBytes)
		if !ok || !strings.Contains(string(data), "[workspace]") {
			// No workspace Cargo.toml in parent (or not a workspace) — standalone.
			groups[parentDir] = &workspaceGroup{cargoPath: cargoPath}
			continue
		}
		groups[parentDir] = &workspaceGroup{
			cargoPath: cargoPath,
			data:      data,
			pkgs:      []discovery.Package{pkg},
		}
	}

	var problems []string

	for _, g := range groups {
		if g.data == nil {
			continue // standalone — nothing to validate
		}

		// Parse member names from the members = [ ... ] array, and excluded names
		// from the exclude = [ ... ] array.
		// We use a simple line-oriented scan rather than a full TOML parser to
		// avoid an extra dependency; the format is well-known and highly regular.
		memberRe := regexp.MustCompile(`"([^"]+)"`)
		inMembers := false
		inExclude := false
		members := make(map[string]int)   // name → count (to detect duplicates)
		excluded := make(map[string]bool) // packages intentionally excluded from workspace
		for _, line := range strings.Split(string(g.data), "\n") {
			trimmed := strings.TrimSpace(line)
			if strings.HasPrefix(trimmed, "members") && strings.Contains(trimmed, "[") {
				inMembers = true
			}
			if strings.HasPrefix(trimmed, "exclude") && strings.Contains(trimmed, "[") {
				inExclude = true
			}
			if inMembers {
				for _, m := range memberRe.FindAllStringSubmatch(line, -1) {
					members[m[1]]++
				}
				if strings.Contains(trimmed, "]") {
					inMembers = false
				}
			}
			if inExclude {
				for _, m := range memberRe.FindAllStringSubmatch(line, -1) {
					excluded[m[1]] = true
				}
				if strings.Contains(trimmed, "]") {
					inExclude = false
				}
			}
		}

		// Fail on duplicate entries — Cargo rejects them on newer toolchains.
		var dupes []string
		for name, count := range members {
			if count > 1 {
				dupes = append(dupes, name)
			}
		}
		if len(dupes) > 0 {
			sort.Strings(dupes)
			problems = append(problems, fmt.Sprintf(
				"%s: duplicate workspace members (causes Cargo to reject the workspace on newer toolchains): %s",
				filepath.ToSlash(g.cargoPath),
				strings.Join(dupes, ", "),
			))
		}

		// Every package with a BUILD file must be either a workspace member or
		// explicitly excluded. Packages in the exclude list declare their own
		// [workspace] (e.g. C-ABI bridge crates) and are intentionally standalone.
		var missing []string
		for _, pkg := range g.pkgs {
			dirName := filepath.Base(pkg.Path)
			if members[dirName] == 0 && !excluded[dirName] {
				missing = append(missing, dirName)
			}
		}
		if len(missing) > 0 {
			sort.Strings(missing)
			problems = append(problems, fmt.Sprintf(
				"%s: Rust packages with BUILD files are missing from workspace members — add them or the PR merge commit will break `cargo` commands with \"believes it's in a workspace when it's not\": %s",
				filepath.ToSlash(g.cargoPath),
				strings.Join(missing, ", "),
			))
		}
	}

	return problems
}

func languagesNeedingCIToolchains(packages []discovery.Package) []string {
	seen := make(map[string]bool)
	var langs []string
	for _, pkg := range packages {
		if !ciManagedToolchainLanguages[pkg.Language] || seen[pkg.Language] {
			continue
		}
		seen[pkg.Language] = true
		langs = append(langs, pkg.Language)
	}
	sort.Strings(langs)
	return langs
}

func inferRepoRoot(packages []discovery.Package) string {
	for _, pkg := range packages {
		root := inferRepoRootFromPackagePath(pkg.Path)
		if root != "" {
			return root
		}
	}
	return ""
}

func inferRepoRootFromPackagePath(pkgPath string) string {
	current := filepath.Clean(pkgPath)
	for {
		parent := filepath.Dir(current)
		if filepath.Base(current) == "code" {
			return parent
		}
		if parent == current {
			return ""
		}
		current = parent
	}
}

func luaBuildFiles(pkgPath string) []string {
	entries, err := os.ReadDir(pkgPath)
	if err != nil {
		return nil
	}

	var files []string
	for _, entry := range entries {
		if entry.IsDir() || !strings.HasPrefix(entry.Name(), "BUILD") {
			continue
		}
		files = append(files, filepath.Join(pkgPath, entry.Name()))
	}
	sort.Strings(files)
	return files
}

// readBuildLines reads through symlinks that stay in the repository, as
// discovery does: a BUILD linked to a sibling package is run, so it is linted.
//
// The lines are shell commands, so a Starlark file has none: it is evaluated,
// not run line by line, and starlarkFile says that is why. Each file is
// classified by its own content, not by pkg.IsStarlark, which speaks only for
// the file this host selected: BUILD_windows can be Starlark beside a shell
// BUILD, and the reverse (#24238).
func readBuildLines(r *reader, path string) (lines []string, starlarkFile bool) {
	data, ok := r.read(path, maxMetadataFileBytes)
	if !ok {
		return nil, false
	}
	if starlark.IsStarlarkBuild(string(data)) {
		return nil, true
	}

	for _, line := range strings.Split(string(data), "\n") {
		trimmed := strings.TrimSpace(line)
		if trimmed == "" || strings.HasPrefix(trimmed, "#") {
			continue
		}
		lines = append(lines, trimmed)
	}
	return lines, false
}

func firstForeignLuaRemove(lines []string, selfRock string) string {
	re := regexp.MustCompile(`\bluarocks remove --force ([^ \t]+)`)
	for _, line := range lines {
		match := re.FindStringSubmatch(line)
		if len(match) < 2 {
			continue
		}
		if match[1] != selfRock {
			return match[1]
		}
	}
	return ""
}

func firstLineContainingAny(lines []string, patterns ...string) int {
	for idx, line := range lines {
		for _, pattern := range patterns {
			if strings.Contains(line, pattern) {
				return idx
			}
		}
	}
	return -1
}

func hasGuardedLocalLuaInstall(lines []string) bool {
	for _, line := range lines {
		if strings.Contains(line, "luarocks show ") &&
			(strings.Contains(line, "../") || strings.Contains(line, `..\`)) {
			return true
		}
	}
	return false
}

func hasLocalLuaSiblingInstall(lines []string) bool {
	return len(luaSiblingInstallDirs(lines)) > 0
}

func selfLuaInstallDisablesDeps(lines []string, selfRock string) bool {
	for _, line := range lines {
		if !strings.Contains(line, "luarocks make") || !strings.Contains(line, selfRock) {
			continue
		}
		if luaLineDisablesDeps(line) {
			return true
		}
	}
	return false
}

func missingLuaSiblingInstalls(unixLines, windowsLines []string) []string {
	if len(unixLines) == 0 {
		return nil
	}

	windowsDeps := make(map[string]bool)
	for _, dep := range luaSiblingInstallDirs(windowsLines) {
		windowsDeps[dep] = true
	}

	var missing []string
	for _, dep := range luaSiblingInstallDirs(unixLines) {
		if !windowsDeps[dep] {
			missing = append(missing, dep)
		}
	}

	return missing
}

func missingLuaSiblingInstallHardening(unixLines, windowsLines []string) []string {
	if len(unixLines) == 0 || len(windowsLines) == 0 {
		return nil
	}

	unixInstalls := luaSiblingInstallLines(unixLines)
	windowsInstalls := luaSiblingInstallLines(windowsLines)

	var missing []string
	for dep, unixLine := range unixInstalls {
		if !luaLineDisablesDeps(unixLine) {
			continue
		}
		windowsLine, ok := windowsInstalls[dep]
		if !ok || luaLineDisablesDeps(windowsLine) {
			continue
		}
		missing = append(missing, dep)
	}

	sort.Strings(missing)
	return missing
}

func luaSiblingInstallDirs(lines []string) []string {
	installLines := luaSiblingInstallLines(lines)
	dirs := make([]string, 0, len(installLines))
	for dep := range installLines {
		dirs = append(dirs, dep)
	}
	sort.Strings(dirs)
	return dirs
}

func luaSiblingInstallLines(lines []string) map[string]string {
	re := regexp.MustCompile(`\bcd\s+([.][.][\\/][^ \t\r\n&()]+)`)
	installs := make(map[string]string)

	for _, line := range lines {
		if !strings.Contains(line, "luarocks make") {
			continue
		}

		match := re.FindStringSubmatch(line)
		if len(match) < 2 {
			continue
		}

		dep := strings.ReplaceAll(match[1], `\`, `/`)
		if _, exists := installs[dep]; exists {
			continue
		}
		installs[dep] = line
	}
	return installs
}

func luaRockNameForPackagePath(pkgPath string) string {
	return "coding-adventures-" + strings.ReplaceAll(filepath.Base(pkgPath), "_", "-")
}

func luaLineDisablesDeps(line string) bool {
	return strings.Contains(line, "--deps-mode=none") ||
		strings.Contains(line, "--deps-mode none") ||
		strings.Contains(line, "--no-manifest")
}

func missingLuaLocalDepsForSelfManagedBuild(r *reader, pkgPath, selfRock string, lines []string, localLuaRocks map[string]string) []string {
	deps := luaLocalRepoDeps(r, pkgPath, selfRock, localLuaRocks)
	if len(deps) == 0 {
		return nil
	}

	var missing []string
	for _, dep := range deps {
		dir := localLuaRocks[dep]
		unixDir := "../" + dir
		windowsDir := `..\` + dir
		if containsLuaDepReference(lines, dep, unixDir, windowsDir) {
			continue
		}
		missing = append(missing, dep)
	}

	return missing
}

func luaLocalRepoDeps(r *reader, pkgPath, selfRock string, localLuaRocks map[string]string) []string {
	rockspecPath := luaPackageRockspecPath(pkgPath, selfRock)
	if rockspecPath == "" {
		return nil
	}

	data, ok := r.read(rockspecPath, maxMetadataFileBytes)
	if !ok {
		return nil
	}

	var deps []string
	seen := make(map[string]bool)
	inDependencies := false
	depSpecRe := regexp.MustCompile(`"([^"]+)"`)

	for _, raw := range strings.Split(string(data), "\n") {
		line := strings.TrimSpace(raw)
		if line == "" {
			continue
		}
		if !inDependencies {
			if strings.HasPrefix(line, "dependencies") && strings.HasSuffix(line, "{") {
				inDependencies = true
			}
			continue
		}
		if strings.HasPrefix(line, "}") {
			break
		}

		match := depSpecRe.FindStringSubmatch(line)
		if len(match) < 2 {
			continue
		}

		name := strings.Fields(match[1])[0]
		if name == selfRock || seen[name] {
			continue
		}
		if _, ok := localLuaRocks[name]; !ok {
			continue
		}
		seen[name] = true
		deps = append(deps, name)
	}

	sort.Strings(deps)
	return deps
}

func luaPackageRockspecPath(pkgPath, selfRock string) string {
	rockspecs, err := filepath.Glob(filepath.Join(pkgPath, "*.rockspec"))
	if err != nil || len(rockspecs) == 0 {
		return ""
	}
	sort.Strings(rockspecs)
	for _, rockspec := range rockspecs {
		if strings.Contains(filepath.Base(rockspec), selfRock) {
			return rockspec
		}
	}
	return rockspecs[0]
}

func containsLuaDepReference(lines []string, depNamesAndPaths ...string) bool {
	for _, line := range lines {
		for _, needle := range depNamesAndPaths {
			if strings.Contains(line, needle) {
				return true
			}
		}
	}
	return false
}
