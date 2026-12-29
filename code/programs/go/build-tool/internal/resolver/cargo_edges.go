package resolver

// Edges into Rust for packages that are not Rust packages (#24274).
//
// A Python extension, a Ruby gem with a native part, a Lua or Elixir NIF, or a
// client that drives a Rust binary builds Rust code from source in its own
// BUILD. None of those ecosystems' manifests can name a crate, so the graph
// used to learn of the dependency only from a hand-written line
//
//	# build-tool: deps=rust/<crate>
//
// and a missing line was silent: a change to the crate did not rebuild or
// retest the package, and CI stayed green because the tests never ran.
//
// The package already says what it builds, in two places a program can read:
//
//	its own Cargo.toml        board-vm-host = { path = "../../rust/board-vm-host" }
//	its BUILD                 cargo build --manifest-path ../../rust/Cargo.toml -p board-vm-session
//
// Both are inferred as edges here. Inference can only add edges, so a mistake
// in it costs CI time; a missing edge lets a broken dependent merge. Where the
// two pull apart, the code below therefore reads generously.
//
// What it does not see: cargo run by a script that BUILD calls, or a path
// built from a shell variable other than the working directory. Those still
// need the declared line.

import (
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/pkgmeta"
)

// rustIndex finds Rust packages by directory and, inside a workspace, by the
// crate name cargo's -p takes.
type rustIndex struct {
	byDir map[string]string // package directory -> package name
	// workspaceRoots are the directories that hold Rust packages side by
	// side (code/packages/rust, code/programs/rust), where a manifest is a
	// workspace's and -p chooses the crate.
	workspaceRoots map[string]map[string]string // root -> crate name -> package name
}

func newRustIndex(packages []discovery.Package) rustIndex {
	index := rustIndex{byDir: map[string]string{}, workspaceRoots: map[string]map[string]string{}}
	for _, pkg := range packages {
		if pkg.Language != "rust" {
			continue
		}
		dir := filepath.Clean(pkg.Path)
		index.byDir[dir] = pkg.Name
		root := filepath.Dir(dir)
		if index.workspaceRoots[root] == nil {
			index.workspaceRoots[root] = map[string]string{}
		}
		index.workspaceRoots[root][strings.ToLower(filepath.Base(dir))] = pkg.Name
		if crate := readCargoPackageName(dir); crate != "" {
			index.workspaceRoots[root][crate] = pkg.Name
		}
	}
	return index
}

// containing returns the Rust package whose directory is dir or holds it.
func (index rustIndex) containing(dir string) (string, bool) {
	for {
		if name, ok := index.byDir[dir]; ok {
			return name, true
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			return "", false
		}
		dir = parent
	}
}

// InferRustDeps returns the Rust packages that pkg's own Cargo manifests and
// BUILD commands build, sorted. packages is every package that can be named.
// Rust packages themselves get none: their Cargo.toml is read by the Rust
// parser.
func InferRustDeps(pkg discovery.Package, packages []discovery.Package) ([]string, error) {
	return inferRustDeps(pkg, newRustIndex(packages), packageDirs(packages))
}

// InferRustDepsForAll is InferRustDeps over many packages with one index.
func InferRustDepsForAll(selected, known []discovery.Package) (map[string][]string, error) {
	index, dirs := newRustIndex(known), packageDirs(known)
	inferred := map[string][]string{}
	for _, pkg := range selected {
		deps, err := inferRustDeps(pkg, index, dirs)
		if err != nil {
			return nil, err
		}
		if len(deps) > 0 {
			inferred[pkg.Name] = deps
		}
	}
	return inferred, nil
}

func packageDirs(packages []discovery.Package) map[string]bool {
	dirs := make(map[string]bool, len(packages))
	for _, pkg := range packages {
		dirs[filepath.Clean(pkg.Path)] = true
	}
	return dirs
}

func inferRustDeps(pkg discovery.Package, index rustIndex, dirs map[string]bool) ([]string, error) {
	if pkg.Language == "rust" || len(index.byDir) == 0 {
		return nil, nil
	}
	found := map[string]bool{}
	if err := cargoManifestPathDeps(pkg, index, dirs, found); err != nil {
		return nil, err
	}
	for _, command := range pkg.BuildCommands {
		cargoCommandDeps(pkg.Path, command, index, found)
	}
	delete(found, pkg.Name)
	deps := make([]string, 0, len(found))
	for dep := range found {
		deps = append(deps, dep)
	}
	sort.Strings(deps)
	return deps, nil
}

// ---------------------------------------------------------------------------
// Rule: path entries of the package's own Cargo manifests
// ---------------------------------------------------------------------------

// cargoPathValue matches every `path = "…"` of a manifest, whichever table or
// spelling holds it (inline table, sub-table, dotted key, [patch],
// [workspace.dependencies]). The paths that are not dependencies ([lib],
// [[bin]]) point inside the package itself and so add nothing.
var cargoPathValue = regexp.MustCompile(`(?:^|[\s{,.])["']?path["']?\s*=\s*(?:"([^"]*)"|'([^']*)')`)

// devDependencyTable matches a header or a dotted key of dev-dependencies.
var devDependencyTable = regexp.MustCompile(`(?:^\[?|\.)["']?dev[-_]dependencies["']?(?:[].\s=]|$)`)

// generatedDirs hold copies and build output, never a package's own manifest.
var generatedDirs = map[string]bool{
	".git": true, "target": true, "node_modules": true, "vendor": true,
	"deps": true, "_build": true, ".build": true, "dist": true,
	"dist-newstyle": true, ".dart_tool": true, ".gradle": true,
	"gradle-build": true, ".tools": true, ".venv": true, ".claude": true,
}

// cargoManifestPathDeps reads every Cargo.toml the package owns: its root's,
// and nested ones such as ext/<name>/Cargo.toml, but not another package's.
func cargoManifestPathDeps(pkg discovery.Package, index rustIndex, dirs map[string]bool, found map[string]bool) error {
	root := filepath.Clean(pkg.Path)
	return filepath.WalkDir(root, func(path string, entry fs.DirEntry, err error) error {
		if err != nil {
			if os.IsNotExist(err) && path == root {
				return nil
			}
			return &CargoManifestError{Path: path, Reason: err.Error()}
		}
		if entry.IsDir() {
			if path != root && (generatedDirs[entry.Name()] || dirs[path]) {
				return filepath.SkipDir
			}
			return nil
		}
		if entry.Name() != "Cargo.toml" {
			return nil
		}
		data, ok, err := readCargoManifestBytes(path)
		if err != nil || !ok {
			return err
		}
		if len(data) > maxCargoManifestBytes {
			return &CargoManifestError{Path: path, Reason: "is too large"}
		}
		// The root manifest's dev-dependencies are not edges: they are the
		// test triggers of test_triggers.go, which reads that one manifest.
		// Nothing else reads a nested manifest, so all of it counts.
		atRoot := filepath.Dir(path) == root
		inDevTable := false
		for _, raw := range strings.Split(string(data), "\n") {
			line := strings.TrimSpace(stripTomlLineComment(raw))
			if strings.HasPrefix(line, "[") && strings.HasSuffix(line, "]") {
				inDevTable = devDependencyTable.MatchString(line)
			}
			if atRoot && (inDevTable || devDependencyTable.MatchString(line)) {
				continue
			}
			for _, match := range cargoPathValue.FindAllStringSubmatch(line, -1) {
				value := match[1] + match[2]
				if value == "" || filepath.IsAbs(value) {
					continue
				}
				target := filepath.Join(filepath.Dir(path), filepath.FromSlash(value))
				if name, ok := index.containing(target); ok {
					found[name] = true
				}
			}
		}
		return nil
	})
}

// ---------------------------------------------------------------------------
// Rule: cargo commands in BUILD
// ---------------------------------------------------------------------------

// commandSeparators splits a BUILD line into simple commands.
var commandSeparators = regexp.MustCompile(`&&|\|\||;|\|`)

// cargoCommandDeps reads one BUILD line. It follows `cd` from the package
// directory, then, for each cargo command, takes
//
//	--manifest-path <p>   the workspace's or a crate's Cargo.toml
//	(no flag)             the directory the command runs in
//	-p / --package <c>    the crates, when the manifest is a workspace's
//
// Words after `--` belong to the program being run, not to cargo.
func cargoCommandDeps(pkgDir, line string, index rustIndex, found map[string]bool) {
	if pkgmeta.IsCommentLine(line) {
		return
	}
	line = strings.ReplaceAll(line, `\`, "/")
	dir := filepath.Clean(pkgDir)
	for _, command := range commandSeparators.Split(line, -1) {
		words := strings.Fields(command)
		for i := range words {
			words[i] = strings.Trim(words[i], `"'()`)
		}
		// `cd`, `pushd` and `cd /d` move the commands that follow.
		for i, word := range words {
			if (word == "cd" || word == "pushd") && i+1 < len(words) {
				to := words[i+1]
				if strings.EqualFold(to, "/d") && i+2 < len(words) {
					to = words[i+2]
				}
				dir = resolveShellPath(dir, pkgDir, to)
			}
		}
		at := -1
		for i, word := range words {
			if base := filepath.Base(word); base == "cargo" || base == "cargo.exe" {
				at = i
				break
			}
		}
		if at < 0 {
			continue
		}
		manifest := ""
		var crates []string
		for i := at + 1; i < len(words) && words[i] != "--"; i++ {
			flag, value, attached := strings.Cut(words[i], "=")
			if flag != "--manifest-path" && flag != "-p" && flag != "--package" {
				continue
			}
			if !attached {
				if i+1 >= len(words) {
					break
				}
				i++
				value = words[i]
			}
			value = strings.Trim(value, `"'()`)
			if flag == "--manifest-path" {
				manifest = value
			} else {
				crate, _, _ := strings.Cut(strings.ToLower(value), "@")
				crates = append(crates, crate)
			}
		}
		target := dir
		if manifest != "" {
			target = filepath.Dir(resolveShellPath(dir, pkgDir, manifest))
		}
		if workspace, ok := index.workspaceRoots[target]; ok {
			for _, crate := range crates {
				if name, ok := workspace[crate]; ok {
					found[name] = true
				}
			}
			continue
		}
		if name, ok := index.containing(target); ok {
			found[name] = true
		}
	}
}

// workingDirectorySpellings are the ways a BUILD line names the directory it
// runs in.
var workingDirectorySpellings = regexp.MustCompile(`\$\(pwd\)|\$\{PWD\}|\$PWD|%CD%|%~dp0`)

// resolveShellPath resolves word against dir; a spelling of the working
// directory means dir itself (the package directory for %~dp0, which names
// where the script is). A path holding any other variable stays unresolved
// and matches no package.
func resolveShellPath(dir, pkgDir, word string) string {
	word = workingDirectorySpellings.ReplaceAllStringFunc(word, func(s string) string {
		if s == "%~dp0" {
			return filepath.ToSlash(pkgDir) + "/"
		}
		return filepath.ToSlash(dir)
	})
	path := filepath.FromSlash(word)
	if filepath.IsAbs(path) {
		return filepath.Clean(path)
	}
	return filepath.Join(dir, path)
}

// ---------------------------------------------------------------------------
// Rule: a declared dependency must name a package
// ---------------------------------------------------------------------------

// UnresolvedBuildToolDepsError lists declared dependencies that name nothing.
type UnresolvedBuildToolDepsError struct {
	Problems []string // "<package> (<file>): <name>", sorted
}

func (e *UnresolvedBuildToolDepsError) Error() string {
	return "`# build-tool: deps=` names no discovered package (renamed or misspelled?):\n  - " +
		strings.Join(e.Problems, "\n  - ")
}

// CheckBuildToolDeps refuses a `# build-tool: deps=` name that matches no
// package, in any BUILD front of any package: on the platform that reads it,
// the edge would be dropped without a word. packages must be every discovered
// package, not a filtered selection.
func CheckBuildToolDeps(packages []discovery.Package) error {
	known := make(map[string]bool, len(packages))
	for _, pkg := range packages {
		known[pkg.Name] = true
	}
	problems := map[string]bool{}
	for _, pkg := range packages {
		contents := map[string]string{"BUILD": pkg.BuildContent}
		for _, front := range pkgmeta.BuildFrontNames {
			data, err := os.ReadFile(filepath.Join(pkg.Path, front))
			if os.IsNotExist(err) {
				continue
			}
			if err != nil {
				return err // an *os.PathError: it names the file
			}
			contents[front] = string(data)
		}
		for front, content := range contents {
			probe := pkg
			probe.BuildContent = content
			for _, dep := range UnresolvedBuildToolDeps(probe, known) {
				problems[pkg.Name+" ("+front+"): "+dep] = true
			}
		}
	}
	if len(problems) == 0 {
		return nil
	}
	sorted := make([]string, 0, len(problems))
	for problem := range problems {
		sorted = append(sorted, problem)
	}
	sort.Strings(sorted)
	return &UnresolvedBuildToolDepsError{Problems: sorted}
}
