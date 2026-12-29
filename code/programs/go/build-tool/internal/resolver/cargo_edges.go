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
// Both are inferred as edges here. A missing edge lets a broken dependent
// merge, so inference fails closed: what a cargo command builds is either
// worked out or the run is refused, never skipped.
//
//	-p names a package             an edge
//	cargo runs in another package  an edge to that package
//	a crate no package or          as the next row
//	workspace holds
//	-p names a crate that is no    the crate's own path dependencies are the
//	package (BUILD-EXEMPTIONS      caller's edges, and its directory the
//	EXCLUDED)                      caller's input
//	-p names nothing               refused
//	the workspace with no -p       refused
//	a directory or manifest held   refused, unless it is the repository root
//	in a variable                  or the working directory
//	a crate outside the            refused: it cannot be hashed
//	repository
//	a crate reached through a      refused: `a -> .` never stops nesting
//	symbolic link
//
// What it does not see: cargo run by a script that BUILD calls. That still
// needs the declared line.

import (
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
	"syscall"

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
		if filepath.Base(root) != "rust" {
			continue
		}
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

// CargoInputs is what a package builds with cargo.
type CargoInputs struct {
	Deps []string // Rust packages, sorted
	// Dirs are crate directories that are no package: a change in one is a
	// change of this package's own input. Absolute, sorted.
	Dirs []string
}

// UnresolvedCargoError lists cargo commands and paths whose crates cannot be
// worked out, so that an edge would be silently missing.
type UnresolvedCargoError struct {
	Problems []string // "<package>: <what>", sorted
}

func (e *UnresolvedCargoError) Error() string {
	return "cannot tell which Rust crates these build; name the crate with -p, " +
		"use a path under the repository root, or fix the name:\n  - " +
		strings.Join(e.Problems, "\n  - ")
}

// InferRustDeps returns the Rust packages that pkg's own Cargo manifests and
// BUILD commands build, sorted. packages is every package that can be named.
func InferRustDeps(pkg discovery.Package, packages []discovery.Package) ([]string, error) {
	inferred, err := InferCargoInputs([]discovery.Package{pkg}, packages)
	return inferred[pkg.Name].Deps, err
}

// InferRustDepsForAll is the edges of InferCargoInputs.
func InferRustDepsForAll(selected, known []discovery.Package) (map[string][]string, error) {
	inputs, err := InferCargoInputs(selected, known)
	if err != nil {
		return nil, err
	}
	deps := map[string][]string{}
	for name, input := range inputs {
		if len(input.Deps) > 0 {
			deps[name] = input.Deps
		}
	}
	return deps, nil
}

// InferCargoInputs works out what each selected package builds with cargo.
// A Rust package's Cargo.toml is read by the Rust parser; here it only gets
// what that parser cannot see, the crates that are no package.
func InferCargoInputs(selected, known []discovery.Package) (map[string]CargoInputs, error) {
	scan := &cargoScan{
		index:    newRustIndex(known),
		dirs:     packageDirs(known),
		names:    packageNames(known),
		crates:   map[string]map[string]string{},
		problems: map[string]bool{},
	}
	inferred := map[string]CargoInputs{}
	for _, pkg := range selected {
		scan.pkg, scan.found, scan.inputs = pkg, map[string]bool{}, map[string]bool{}
		if err := scan.run(); err != nil {
			return nil, err
		}
		delete(scan.found, pkg.Name)
		if len(scan.found)+len(scan.inputs) > 0 {
			inferred[pkg.Name] = CargoInputs{Deps: sortedKeys(scan.found), Dirs: sortedKeys(scan.inputs)}
		}
	}
	if len(scan.problems) > 0 {
		return nil, &UnresolvedCargoError{Problems: sortedKeys(scan.problems)}
	}
	return inferred, nil
}

func sortedKeys(set map[string]bool) []string {
	keys := make([]string, 0, len(set))
	for key := range set {
		keys = append(keys, key)
	}
	sort.Strings(keys)
	return keys
}

func packageDirs(packages []discovery.Package) map[string]bool {
	dirs := make(map[string]bool, len(packages))
	for _, pkg := range packages {
		dirs[filepath.Clean(pkg.Path)] = true
	}
	return dirs
}

func packageNames(packages []discovery.Package) map[string]string {
	names := make(map[string]string, len(packages))
	for _, pkg := range packages {
		names[filepath.Clean(pkg.Path)] = pkg.Name
	}
	return names
}

// cargoScan reads one package after another, sharing the indexes.
type cargoScan struct {
	index    rustIndex
	dirs     map[string]bool
	names    map[string]string            // package directory -> name
	crates   map[string]map[string]string // workspace root -> crate -> directory
	problems map[string]bool

	pkg    discovery.Package
	found  map[string]bool
	inputs map[string]bool
}

func (s *cargoScan) refuse(what string) { s.problems[s.pkg.Name+": "+what] = true }

func (s *cargoScan) run() error {
	if len(s.index.byDir) == 0 {
		return nil
	}
	if err := s.manifests(); err != nil {
		return err
	}
	if s.pkg.Language == "rust" {
		return nil
	}
	lines, err := buildLines(s.pkg)
	if err != nil {
		return err
	}
	for _, line := range lines {
		if err := s.command(line); err != nil {
			return err
		}
	}
	return nil
}

// buildLines is the commands of every platform's BUILD front: what one
// platform builds must select the package on all of them.
func buildLines(pkg discovery.Package) ([]string, error) {
	lines := append([]string(nil), pkg.BuildCommands...)
	if pkg.IsStarlark {
		return lines, nil
	}
	for _, front := range pkgmeta.BuildFrontNames {
		data, found, err := readBuildFront(filepath.Join(pkg.Path, front))
		if err != nil {
			return nil, err
		}
		if !found {
			continue
		}
		for _, line := range strings.Split(string(data), "\n") {
			if line = strings.TrimSpace(line); line != "" {
				lines = append(lines, line)
			}
		}
	}
	return lines, nil
}

// maxBuildFrontBytes caps a BUILD read. Real ones are a few kilobytes.
const maxBuildFrontBytes = 1 << 20

// readBuildFront reads one BUILD file. A symbolic link could name anything on
// the machine, so only a regular file is read, and only up to the cap.
func readBuildFront(path string) ([]byte, bool, error) {
	refuse := func(reason string) ([]byte, bool, error) {
		return nil, false, &os.PathError{Op: "read", Path: path, Err: errors.New(reason)}
	}
	info, err := os.Lstat(path)
	if errors.Is(err, fs.ErrNotExist) {
		return nil, false, nil
	}
	if err != nil {
		return nil, false, err
	}
	if !info.Mode().IsRegular() {
		return refuse("is not a regular file")
	}
	file, err := os.Open(path)
	if err != nil {
		return nil, false, err
	}
	defer file.Close()
	// As for Cargo.toml: the name could be swapped between Lstat and Open.
	opened, err := file.Stat()
	if err != nil {
		return nil, false, err
	}
	if !opened.Mode().IsRegular() || !os.SameFile(info, opened) {
		return refuse("changed while it was being opened")
	}
	data, err := io.ReadAll(io.LimitReader(file, maxBuildFrontBytes+1))
	if err != nil {
		return nil, false, err
	}
	if len(data) > maxBuildFrontBytes {
		return refuse("is too large")
	}
	return data, true, nil
}

// workspaceOf returns the Rust workspace root that is dir or holds it.
func (s *cargoScan) workspaceOf(dir string) (string, bool) {
	for {
		if _, ok := s.index.workspaceRoots[dir]; ok {
			return dir, true
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			return "", false
		}
		dir = parent
	}
}

var workspaceMembers = regexp.MustCompile(`(?s)\bmembers\s*=\s*\[(.*?)\]`)
var quotedValue = regexp.MustCompile(`"([^"]*)"|'([^']*)'`)

// workspaceCrates reads the crate names of a workspace from disk: its member
// list and every directory beside the packages.
func (s *cargoScan) workspaceCrates(root string) (map[string]string, error) {
	if crates, ok := s.crates[root]; ok {
		return crates, nil
	}
	dirs := []string{}
	entries, err := os.ReadDir(root)
	if err != nil {
		return nil, err
	}
	for _, entry := range entries {
		if entry.IsDir() {
			dirs = append(dirs, filepath.Join(root, entry.Name()))
		}
	}
	data, ok, err := readCargoManifestBytes(filepath.Join(root, "Cargo.toml"))
	if err != nil {
		return nil, err
	}
	if ok {
		if list := workspaceMembers.FindStringSubmatch(string(data)); list != nil {
			for _, member := range quotedValue.FindAllStringSubmatch(list[1], -1) {
				dir := filepath.Join(root, filepath.FromSlash(member[1]+member[2]))
				if repository := repositoryRootOf(root); repository != "" && within(repository, dir) {
					dirs = append(dirs, dir)
				}
			}
		}
	}
	crates := map[string]string{}
	for _, dir := range dirs {
		if name := readCargoPackageName(dir); name != "" {
			crates[name] = dir
		}
	}
	s.crates[root] = crates
	return crates, nil
}

// packageAt returns the package that is dir or holds it.
func (s *cargoScan) packageAt(dir string) (string, bool) {
	for {
		if name, ok := s.names[dir]; ok {
			return name, true
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			return "", false
		}
		dir = parent
	}
}

// follow records what building at dir depends on:
//
//	in the package itself       nothing more: its own files are its inputs
//	in a Rust package           that package
//	in another package          that package (a native sibling it builds)
//	a crate in no package       the directory as an input, and what the
//	                            crate's own path entries lead to
//
// It reports false when there is nothing there to build.
func (s *cargoScan) follow(dir string) (bool, error) {
	// Both refusals come before anything below dir is read. A refused
	// directory counts as handled, so it is reported once. With no "code"
	// directory above the package, the links checked are those below what
	// the two directories share; the caller of InferCargoInputs still
	// refuses a directory outside the repository (cargoInputTrees).
	root := repositoryRootOf(filepath.Clean(s.pkg.Path))
	boundary := root
	if boundary == "" {
		boundary = commonDirectory(filepath.Clean(s.pkg.Path), dir)
	}
	link, err := symlinkBelow(boundary, dir)
	if err != nil {
		return false, err
	}
	if link != "" {
		s.refuse("a crate reached through a symbolic link: " + filepath.ToSlash(link))
		return true, nil
	}
	if name, ok := s.index.containing(dir); ok {
		s.found[name] = true
		return true, nil
	}
	if name, ok := s.packageAt(dir); ok {
		if name != s.pkg.Name {
			s.found[name] = true
		}
		return true, nil
	}
	if root != "" && !within(root, dir) {
		s.refuse("a crate outside the repository: " + filepath.ToSlash(dir))
		return true, nil
	}
	if s.inputs[dir] {
		return true, nil
	}
	// `[lib] path = "src/lib.rs"` names a file of a crate, not a crate.
	if info, err := os.Stat(dir); err != nil || !info.IsDir() {
		return false, nil
	}
	targets, ok, err := manifestPathTargets(filepath.Join(dir, "Cargo.toml"), true)
	if err != nil || !ok {
		return false, err
	}
	s.inputs[dir] = true
	for _, target := range targets {
		if _, err := s.follow(target); err != nil {
			return false, err
		}
	}
	return true, nil
}

// within reports whether dir is root or below it, by name.
func within(root, dir string) bool {
	relative, err := filepath.Rel(root, dir)
	return err == nil && relative != ".." && !strings.HasPrefix(relative, ".."+string(filepath.Separator))
}

// commonDirectory is the deepest directory holding both a and b.
func commonDirectory(a, b string) string {
	for dir := a; ; dir = filepath.Dir(dir) {
		if within(dir, b) || dir == filepath.Dir(dir) {
			return dir
		}
	}
}

// symlinkBelow returns the first component of dir below root that is a
// symbolic link (or a Windows junction), or "". The components above root are
// the checkout's own business. Without this a crate holding `a -> .` and
// `b -> .` is walked as a/b/a/b/... until the system gives up.
func symlinkBelow(root, dir string) (string, error) {
	relative, err := filepath.Rel(root, dir)
	if err != nil || relative == "." {
		return "", err
	}
	current := root
	for _, part := range strings.Split(relative, string(filepath.Separator)) {
		current = filepath.Join(current, part)
		info, err := os.Lstat(current)
		if errors.Is(err, fs.ErrNotExist) || errors.Is(err, syscall.ENOTDIR) {
			return "", nil // nothing there to follow
		}
		if err != nil {
			return "", err
		}
		if info.Mode()&(os.ModeSymlink|os.ModeIrregular) != 0 {
			return current, nil
		}
	}
	return "", nil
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

// manifests reads every Cargo.toml the package owns: its root's, and nested
// ones such as ext/<name>/Cargo.toml, but not another package's.
func (s *cargoScan) manifests() error {
	root := filepath.Clean(s.pkg.Path)
	return filepath.WalkDir(root, func(path string, entry fs.DirEntry, err error) error {
		if err != nil {
			if os.IsNotExist(err) && path == root {
				return nil
			}
			return &CargoManifestError{Path: path, Reason: err.Error()}
		}
		if entry.IsDir() {
			if path != root && (generatedDirs[entry.Name()] || s.dirs[path]) {
				return filepath.SkipDir
			}
			return nil
		}
		if entry.Name() != "Cargo.toml" {
			return nil
		}
		// The root manifest's dev-dependencies are not edges: they are the
		// test triggers of test_triggers.go, which reads that one manifest.
		// Nothing else reads a nested manifest, so all of it counts.
		targets, _, err := manifestPathTargets(path, filepath.Dir(path) == root)
		if err != nil {
			return err
		}
		for _, target := range targets {
			// The Rust parser already makes a Rust package's edges to
			// packages; only crates that are no package are new here.
			if s.pkg.Language == "rust" {
				if _, isPackage := s.packageAt(target); isPackage {
					continue
				}
			}
			if _, err := s.follow(target); err != nil {
				return err
			}
		}
		return nil
	})
}

// manifestPathTargets is the directories a manifest's `path` entries name. It
// reports whether there is a manifest at all.
func manifestPathTargets(path string, skipDev bool) ([]string, bool, error) {
	data, ok, err := readCargoManifestBytes(path)
	if err != nil || !ok {
		return nil, false, err
	}
	if len(data) > maxCargoManifestBytes {
		return nil, false, &CargoManifestError{Path: path, Reason: "is too large"}
	}
	var targets []string
	inDevTable := false
	for _, raw := range strings.Split(string(data), "\n") {
		line := strings.TrimSpace(stripTomlLineComment(raw))
		if strings.HasPrefix(line, "[") && strings.HasSuffix(line, "]") {
			inDevTable = devDependencyTable.MatchString(line)
		}
		if skipDev && (inDevTable || devDependencyTable.MatchString(line)) {
			continue
		}
		for _, match := range cargoPathValue.FindAllStringSubmatch(line, -1) {
			value := match[1] + match[2]
			switch named := filepath.FromSlash(value); {
			case value == "":
			case filepath.IsAbs(named):
				targets = append(targets, filepath.Clean(named))
			default:
				targets = append(targets, filepath.Join(filepath.Dir(path), named))
			}
		}
	}
	return targets, true, nil
}

// ---------------------------------------------------------------------------
// Rule: cargo commands in BUILD
// ---------------------------------------------------------------------------

// commandSeparators splits a BUILD line into simple commands.
var commandSeparators = regexp.MustCompile(`&&|\|\||;|\|`)

// repositoryRootMark stands in a word for the repository root.
const repositoryRootMark = "\x01ROOT"

var (
	// gitTopLevel is the two spellings of asking git for the repository root.
	gitTopLevel = regexp.MustCompile("\\$\\(\\s*git rev-parse --show-toplevel\\s*\\)|`git rev-parse --show-toplevel`")
	// repositoryRootVariable is the conventional variable holding it.
	repositoryRootVariable = regexp.MustCompile(`\$REPO_ROOT\b|\$\{REPO_ROOT\}|%REPO_ROOT%`)
	repositoryRootAssigned = regexp.MustCompile(`\bREPO_ROOT=["']?([^\s"';&|]*)`)
)

// markRepositoryRoot replaces every spelling of the repository root. A line
// that sets REPO_ROOT to anything else keeps the variable, so it is refused.
func markRepositoryRoot(line string) string {
	line = gitTopLevel.ReplaceAllLiteralString(line, repositoryRootMark)
	for _, assigned := range repositoryRootAssigned.FindAllStringSubmatch(line, -1) {
		if assigned[1] != repositoryRootMark {
			return line
		}
	}
	return repositoryRootVariable.ReplaceAllLiteralString(line, repositoryRootMark)
}

// repositoryRootOf is the directory holding the last "code" directory above
// the package, or "".
func repositoryRootOf(pkgDir string) string {
	for dir := pkgDir; dir != filepath.Dir(dir); dir = filepath.Dir(dir) {
		if filepath.Base(dir) == "code" {
			return filepath.Dir(dir)
		}
	}
	return ""
}

// command reads one BUILD line. It follows `cd` from the package directory,
// into and out of `( … )`, then, for each cargo command, takes
//
//	--manifest-path <p>   the workspace's or a crate's Cargo.toml
//	(no flag)             the directory the command runs in
//	-p / --package <c>    the crates, when that is in a Rust workspace
//
// Words after `--` belong to the program being run, not to cargo.
func (s *cargoScan) command(line string) error {
	if pkgmeta.IsCommentLine(line) {
		return nil
	}
	line = markRepositoryRoot(line)
	line = strings.ReplaceAll(line, `\`, "/")
	pkgDir := filepath.Clean(s.pkg.Path)
	dir := pkgDir
	var outer []string // directories of the enclosing subshells
	for _, command := range commandSeparators.Split(line, -1) {
		depth := strings.Count(command, "(") - strings.Count(command, ")")
		for i := 0; i < depth; i++ {
			outer = append(outer, dir)
		}
		if err := s.simpleCommand(&dir, pkgDir, command); err != nil {
			return err
		}
		for i := 0; i > depth && len(outer) > 0; i-- {
			dir, outer = outer[len(outer)-1], outer[:len(outer)-1]
		}
	}
	return nil
}

func (s *cargoScan) simpleCommand(dir *string, pkgDir, command string) error {
	words := strings.Fields(command)
	for i := range words {
		words[i] = strings.Trim(words[i], `"'()`)
	}
	if len(words) == 0 {
		return nil
	}
	// A message that mentions cargo builds nothing.
	switch strings.ToLower(strings.TrimPrefix(words[0], "@")) {
	case "echo", "printf", "rem":
		return nil
	}
	// `cd`, `pushd` and `cd /d` move the commands that follow.
	for i, word := range words {
		if (word == "cd" || word == "pushd") && i+1 < len(words) {
			to := words[i+1]
			if strings.EqualFold(to, "/d") && i+2 < len(words) {
				to = words[i+2]
			}
			*dir = resolveShellPath(*dir, pkgDir, strings.Trim(to, `"'()`))
		}
	}
	shown := strings.ReplaceAll(strings.TrimSpace(command), repositoryRootMark, "$REPO_ROOT")
	// Which program `$CARGO build` runs is the shell's business, so what it
	// builds cannot be read.
	for i := 0; i+1 < len(words); i++ {
		if variableCargo.MatchString(words[i]) && cargoArgument.MatchString(words[i+1]) {
			s.refuse("cargo named by a variable in `" + shown + "`")
			return nil
		}
	}
	at := -1
	for i, word := range words {
		if base := filepath.Base(word); base == "cargo" || base == "cargo.exe" {
			at = i
			break
		}
	}
	if at < 0 && hiddenCargo(words) {
		s.refuse("a cargo build with no word recognised as cargo in `" + shown + "`")
		return nil
	}
	if at < 0 || at == len(words)-1 { // `command -v cargo`
		return nil
	}
	// `cargo install --path x` and `cargo -C x build` name the crate in ways
	// that are not followed here.
	for i := at + 1; i < len(words) && words[i] != "--"; i++ {
		if flag, _, _ := strings.Cut(words[i], "="); flag == "--path" || strings.HasPrefix(words[i], "-C") {
			s.refuse("cargo --path or -C in `" + shown + "`; use --manifest-path")
			return nil
		}
	}
	manifest := ""
	var crates []string
	for i := at + 1; i < len(words) && words[i] != "--"; i++ {
		switch words[i] {
		case "--version", "-V", "--help", "-h":
			return nil // a question, not a build
		}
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
	target := *dir
	if manifest != "" {
		if target = resolveShellPath(*dir, pkgDir, manifest); target != unresolvedPath {
			target = filepath.Dir(target)
		}
	}
	if target == unresolvedPath {
		s.refuse("unresolved directory or manifest in `" + shown + "`")
		return nil
	}
	root, inWorkspace := s.workspaceOf(target)
	switch {
	case inWorkspace && len(crates) > 0:
		known, err := s.workspaceCrates(root)
		if err != nil {
			return err
		}
		for _, crate := range crates {
			if name, ok := s.index.workspaceRoots[root][crate]; ok {
				s.found[name] = true
				continue
			}
			at, ok := known[crate]
			if !ok {
				s.refuse("no crate named " + crate + " in `" + shown + "`")
				continue
			}
			if _, err := s.follow(at); err != nil {
				return err
			}
		}
	case inWorkspace && target == root:
		s.refuse("the whole workspace, with no -p, in `" + shown + "`")
	case target == pkgDir || strings.HasPrefix(target, pkgDir+string(filepath.Separator)):
		return nil // the package's own manifest says what it builds
	default:
		ok, err := s.follow(target)
		if err != nil {
			return err
		}
		if !ok {
			s.refuse("no crate at the directory of `" + shown + "`")
		}
	}
	return nil
}

var (
	// variableCargo is a word that runs a variable holding cargo: `$CARGO`,
	// `${CARGO:-cargo}`, `%CARGO%`, or any variable defaulting to cargo.
	variableCargo = regexp.MustCompile(`(?i)^(?:\$\{?CARGO\b.*|%CARGO%|\$\{\w+:?[-=](?:[^}]*/)?cargo(?:\.exe)?\})$`)
	// cargoArgument is what can follow cargo itself, so that `-n "$CARGO" ]`
	// is not taken for a build.
	cargoArgument = regexp.MustCompile(`^(?:\+.*|--?[A-Za-z].*|build|b|test|t|run|r|check|c|clippy|rustc|install|bench|doc|fmt|llvm-cov|tarpaulin|nextest)$`)
)

var (
	// standIn is a program word that may well be cargo: any variable, or
	// `cross`, which takes cargo's arguments.
	standIn = regexp.MustCompile(`^(?:\$\{?\w+.*|%\w+%|(?:.*/)?cross(?:\.exe)?)$`)
	// cargoSubcommand is wider than cargoArgument: it is only read next to a
	// crate flag.
	cargoSubcommand = regexp.MustCompile(`^(?:build|b|test|t|run|r|check|c|clippy|rustc|bench|doc|d|fmt|fix|tree|install|metadata|package|publish|zigbuild|xwin|ndk|miri|nextest|llvm-cov|tarpaulin)$`)
)

// hiddenCargo reports whether a command with no word recognised as cargo still
// reads like one that builds a named crate: a stand-in, directly followed by a
// cargo subcommand (after any `+toolchain`), with `-p`, `--package` or
// `--manifest-path` later. Requiring all three leaves `go test -p 4`,
// `$SUDO mkdir -p build` and `cp -p $SRC build` alone.
func hiddenCargo(words []string) bool {
	for i, word := range words {
		if !standIn.MatchString(word) {
			continue
		}
		next := i + 1
		for next < len(words) && strings.HasPrefix(words[next], "+") {
			next++
		}
		if next >= len(words) || !cargoSubcommand.MatchString(words[next]) {
			continue
		}
		for _, flag := range words[next+1:] {
			if flag == "--" {
				break
			}
			name, _, _ := strings.Cut(flag, "=")
			if name == "--manifest-path" || name == "--package" || strings.HasPrefix(name, "-p") {
				return true
			}
		}
	}
	return false
}

// workingDirectorySpellings are the ways a BUILD line names the directory it
// runs in.
var workingDirectorySpellings = regexp.MustCompile(`\$\(pwd\)|\$\{PWD\}|\$PWD|%CD%|%~dp0`)

// unresolvedPath stands for a directory that only the shell knows. It is one
// value, not a path to build on: joining `..` to it must not clean it away.
const unresolvedPath = "$unresolved"

// resolveShellPath resolves word against dir. A spelling of the working
// directory means dir itself (the package directory for %~dp0, which names
// where the script is), and the repository root's mark means that root. A
// word holding any other variable is unresolvedPath, as is anything relative
// to it, and cargo using it is refused.
func resolveShellPath(dir, pkgDir, word string) string {
	// Look at what the line wrote, before filepath.Clean can drop a
	// `$CRATE/..` and before the checkout's own path (which may hold a `~`)
	// is put in.
	written := workingDirectorySpellings.ReplaceAllLiteralString(word, "")
	root := repositoryRootOf(pkgDir)
	if root != "" {
		written = strings.ReplaceAll(written, repositoryRootMark, "")
	}
	if strings.ContainsAny(written, "$%~`\x01") {
		return unresolvedPath
	}
	fromRoot := root != "" && strings.Contains(word, repositoryRootMark)
	usesDir := false
	word = workingDirectorySpellings.ReplaceAllStringFunc(word, func(spelling string) string {
		if spelling == "%~dp0" {
			return filepath.ToSlash(pkgDir) + "/"
		}
		usesDir = true
		return filepath.ToSlash(dir)
	})
	if fromRoot {
		word = strings.ReplaceAll(word, repositoryRootMark, filepath.ToSlash(root))
	}
	if usesDir && dir == unresolvedPath {
		return unresolvedPath
	}
	path := filepath.FromSlash(word)
	if filepath.IsAbs(path) {
		return filepath.Clean(path)
	}
	if dir == unresolvedPath {
		return unresolvedPath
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
			data, found, err := readBuildFront(filepath.Join(pkg.Path, front))
			if err != nil {
				return err
			}
			if !found {
				continue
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
