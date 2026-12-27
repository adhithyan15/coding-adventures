// Package npm is Kiln's language pack for TypeScript packages installed with a
// package manager and tested with the runtime's built-in runner (KILN22
// sections 3 and 4).  Every fact about that ecosystem that Kiln needs lives
// here and nowhere else: the tool pins and probes, the environment pair that
// keeps the runtime off io_uring, the dependency directory, the install
// command, the compiler's path and how to read the test runner's report.
//
// The pack is pure.  It is given bytes and gives back values.
//
// # Rules
//
//	rule          kind   what it runs
//	npm-ci        fetch  npm ci --ignore-scripts in a package directory
//	ts-build      exec   tsc -p tsconfig.json
//	ts-node-test  exec   tsc -p tsconfig.<action>.json, then the test runner
//
// The compiler gets exactly the "files" of its configuration, and Expand holds
// that list to the declarations (compile-list-mismatch).  No pattern, and no
// import, adds a file: one that is not an input is not staged.
//
// An action named "dep:<name>" or "install:<name>" runs in the sibling
// directory that the package's manifest references as "file:../<name>".
//
// # Why this is strict
//
// A test run can exit 0 while proving nothing: a file with no tests, a suite
// that only skips, process.exit in the middle, or a coverage table that never
// loaded the source.  Judge refuses each of these, and refuses any output it
// does not understand.
//
// # Where the checks live
//
// Expand decides what runs.  Judge decides whether it proved anything, from
// the exit status, the runner's report (tap.go), its coverage records
// (lcov.go), its raw block ranges mapped back to the sources (rangejudge.go)
// and the sources themselves (sources.go).
//
// # Not yet here: the sabotage run
//
// The never-pass run loads the test library's preload, which makes every
// assertion fail:
//
//	node --import @coding-adventures/test-bootstrap/never-pass --test <files>
//
// Its rules are written and tested (neverpass.go) but no rule runs it yet:
// the preload is not on the main branch.  TODO(KILN22 P19): add the rule, run
// the preload by package name from the package's own dependencies (two copies
// of the library mean no test gets its marker, which fails), and call
// judgeNeverPass.  Until then the rule name is unknown, so a declaration that
// asks for it fails; it can never read as a pass.
package npm

import (
	"errors"
	"path"
	"regexp"
	"sort"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

// Pins.  The repository's toolchain file pins the runtime.  The package
// manager is the one CI installs over the bundled one (.github/workflows/
// ci.yml, "Set up npm"), not the one that release ships with: the two pins
// move together, and a host with any other version is refused.
const (
	runtimeVersion = "v22.23.5"
	managerVersion = "11.13.0"
	ruleVersion    = "1"

	ruleInstall = "npm-ci"
	ruleBuild   = "ts-build"
	ruleTest    = "ts-node-test"

	// minPercent is the line and branch floor, per source file.
	minPercent = 95

	compiler = "node_modules/typescript/bin/tsc"

	// typescript is where the repository keeps this language's packages.
	typescript = "code/packages/typescript/"

	// dependencies is the one pattern an action may declare as an output:
	// the directory the install fills, as fixed by the lockfile.
	dependencies = "node_modules/**"
)

// locateManager evaluates to the path of the package manager's entry script,
// which sits beside the runtime in a different place on Windows
// (<dir>/node_modules) than elsewhere (<dir>/../lib/node_modules).  It is run
// with "-p", which prints the value; the snippet itself writes nothing.
const locateManager = `require("path").join(require("path").dirname(require.resolve("npm/package.json",` +
	`{paths:[require("path").join(require("path").dirname(process.execPath),"..","lib"),` +
	`require("path").dirname(process.execPath)]})),"bin","npm-cli.js")`

// installRoot evaluates to the runtime's installation directory, a place its
// processes may read.
const installRoot = `require("path").basename(require("path").dirname(process.execPath))==="bin"?` +
	`require("path").dirname(require("path").dirname(process.execPath)):require("path").dirname(process.execPath)`

// plainDir is what an outDir may be: it goes onto a command line.
var plainDir = regexp.MustCompile(`^[A-Za-z0-9_][A-Za-z0-9_./-]*$`)

// Pack is the npm and TypeScript pack.  It holds no state.
type Pack struct{}

// New returns the pack.
func New() Pack { return Pack{} }

// Describe names the pack and its rules.
func (Pack) Describe() kp.Description {
	return kp.Description{Name: "npm", Version: "1", Rules: []string{ruleInstall, ruleBuild, ruleTest},
		Fetched:    map[string]string{ruleInstall: dependencies},
		TestPrefix: "tests/", TestSuffix: ".test.ts",
		// The test library, the property engine, the fuzzer and the compiler
		// settings they extend judge the package's tests (KILN22 P18).
		JudgeSources: []string{typescript + "test-bootstrap/", typescript + "pbt/", typescript + "fuzz/",
			typescript + "tsconfig.base.json"},
		GatePaths: []string{typescript + "test-bootstrap-cli/", typescript + "host-"}}
}

// manifest is the part of package.json the pack reads.
type manifest struct {
	Name            string
	Dependencies    map[string]string
	DevDependencies map[string]string
	Others          []otherSpec // every spec a further field gives a name
	Redirects       bool        // it has "exports" or "imports"
}

// otherSpec is a spec that a field other than "dependencies" and
// "devDependencies" gives a name.  The field is one of three fixed words.
type otherSpec struct{ field, name, spec string }

// manifestKeys is every field a manifest may have.  It is an allow-list: the
// package manager makes dependency edges, or changes how it makes them, from
// more fields than the four that are named for it ("acceptDependencies",
// "peerDependenciesMeta", "workspaces", "bundleDependencies" and its other
// spelling), and a field nobody here has read about must fail rather than be
// passed over.  The match is exact, so another letter case is unknown too.
var manifestKeys = []string{"name", "version", "description", "keywords", "homepage", "bugs",
	"license", "author", "contributors", "repository", "private", "publishConfig", "engines",
	"type", "main", "module", "types", "bin", "files", "scripts", "exports", "imports",
	"dependencies", "devDependencies", "optionalDependencies", "peerDependencies", "overrides"}

// dependencyName is what a dependency may be called: a registry name in lower
// case ASCII.  The package manager files its edges under the name's NFKD form
// in lower case, so "A", "a" and a full-width "a" are one dependency to it and
// three to a map here (CWE-178).  Admitting only names that are already in
// that form makes exact comparison the same comparison.
var dependencyName = regexp.MustCompile(`^(@[a-z0-9~_-][a-z0-9._~-]*/)?[a-z0-9~_-][a-z0-9._~-]*$`)

// A spec that is not "file:" must be a version or a range of versions.  The
// package manager does not hold such a spec to the lockfile: a URL, a git
// address, an alias or a local archive is fetched and installed wherever the
// version it carries matches the locked one (CWE-494, CWE-829).  So this is the
// grammar of a range, and everything outside it is refused, the empty spec and
// every tag such as "latest" included:
//
//	range       = set { "||" set }
//	set         = partial " - " partial | comparator { " " comparator }
//	comparator  = [ "^" | "~" | "~>" | "<" | "<=" | ">" | ">=" | "=" ] partial
//	partial     = ["v"] number [ "." number [ "." number ["-" pre] ["+" build] ] ]
//	number      = "x" | "X" | "*" | digits
//
// The grammar is a little wider than a version parser's: it admits strings
// such as "99999999999999999999" or "1.2.3-..", which npm reads as the name of
// a registry dist-tag.  That is acceptable, because a dist-tag can only resolve
// from the registry, never from an address or a path the spec chooses.
const (
	rangeNumber     = `(?:[xX*]|[0-9]+)`
	rangePartial    = `v?` + rangeNumber + `(?:\.` + rangeNumber + `(?:\.` + rangeNumber + `(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?)?)?`
	rangeComparator = `(?:\^|~>?|[<>]=?|=)? *` + rangePartial
	rangeSet        = `(?:` + rangePartial + ` +- +` + rangePartial + `|` + rangeComparator + `(?: +` + rangeComparator + `)*)`
)

var semverRange = regexp.MustCompile(`^ *` + rangeSet + `(?: *\|\| *` + rangeSet + `)* *$`)

// versionRange reports whether a spec can only mean versions from the
// registry.  The package manager takes a name with an archive's suffix for a
// local file, and a pre-release could end in one.
func versionRange(spec string) bool {
	lower := strings.ToLower(strings.TrimRight(spec, " "))
	for _, archive := range []string{".tgz", ".tar.gz", ".tar"} {
		if strings.HasSuffix(lower, archive) {
			return false
		}
	}
	return semverRange.MatchString(spec)
}

// dependencyMap reads one dependency field and holds its names to dependencyName.
// Neither diagnostic repeats what the manifest wrote (CWE-117).
func dependencyMap(o object, field string) (map[string]string, error) {
	specs, err := stringMap(o, field)
	if err != nil {
		return nil, err
	}
	for name := range specs {
		if !dependencyName.MatchString(name) {
			return nil, errors.New(field + " holds a name that is not a lower-case package name")
		}
	}
	return specs, nil
}

func readManifest(read kp.Reader, name string) (manifest, error) {
	var m manifest
	o, err := readObject(read, name)
	if err != nil {
		return m, err
	}
	bad := func(detail string) (manifest, error) { return manifest{}, errors.New(name + ": " + detail) }
	for _, key := range sortedKeys(o) {
		if strings.EqualFold(key, "acceptDependencies") {
			return bad("acceptDependencies lets another spec satisfy a dependency")
		}
		if !contains(manifestKeys, key) {
			return bad("there is a field the pack does not know, or one spelled in another case")
		}
	}
	m.Name, _ = o["name"].(string)
	_, exports := o["exports"]
	_, imports := o["imports"]
	m.Redirects = exports || imports
	if m.Dependencies, err = dependencyMap(o, "dependencies"); err != nil {
		return bad(err.Error())
	}
	if m.DevDependencies, err = dependencyMap(o, "devDependencies"); err != nil {
		return bad(err.Error())
	}
	for _, field := range []string{"optionalDependencies", "peerDependencies"} {
		specs, err := dependencyMap(o, field)
		if err != nil {
			return bad(err.Error())
		}
		for _, dep := range sortedKeys(specs) {
			m.Others = append(m.Others, otherSpec{field, dep, specs[dep]})
		}
	}
	if v, present := o["overrides"]; present {
		tree, ok := v.(object)
		if !ok || !overrideSpecs(tree, "", &m.Others) {
			return bad("overrides must map lower-case package names, with any range, to strings and objects")
		}
	}
	return m, nil
}

// overrideSpecs walks an "overrides" tree and notes each spec with the name it
// replaces.  The tree's shapes, with the name each one gives a spec to:
//
//	{"a": "1"}              a
//	{"a@^2": "1"}           a      (the range after the name only selects)
//	{"a": {".": "1"}}       a      (the key "." is the object's own name)
//	{"b": {"a": "1"}}       a      (inside b's tree)
//
// The depth is bounded by the strict reader.  It reports false for a key that
// is not "." or a dependencyName with an optional "@" and versionRange, and for
// a value that is neither a string nor an object.
func overrideSpecs(tree object, parent string, out *[]otherSpec) bool {
	for _, key := range sortedKeys(tree) {
		dep := parent
		if key != "." {
			dep = key
			// A scope's "@" is the first byte; a range's comes later.
			if i := strings.Index(key[min(1, len(key)):], "@"); i >= 0 {
				dep = key[:i+1]
				// The selector is a spec too.
				if !versionRange(key[i+2:]) {
					return false
				}
			}
			if !dependencyName.MatchString(dep) {
				return false
			}
		}
		switch v := tree[key].(type) {
		case string:
			*out = append(*out, otherSpec{"overrides", dep, v})
		case object:
			if !overrideSpecs(v, dep, out) {
				return false
			}
		default:
			return false
		}
	}
	return true
}

// unshadowed refuses a manifest in which what a "file:" line says might not be
// what is installed (CWE-427): a name that "dependencies" and
// "devDependencies" take from two places, or a "file:" dependency that another
// field gives a different spec.  The messages name the field and nothing the
// manifest wrote (CWE-117).
//
// It also holds every other spec to versionRange.  A "file:" spec is allowed
// in "dependencies" and "devDependencies", where localDependencies holds it to
// a sibling directory, and elsewhere only as a copy of the one there.
func unshadowed(m manifest) error {
	for name, spec := range m.DevDependencies {
		if other, both := m.Dependencies[name]; both && other != spec {
			return errors.New("devDependencies takes a name of dependencies from another place")
		}
	}
	for _, group := range []map[string]string{m.Dependencies, m.DevDependencies} {
		for _, other := range m.Others {
			spec, listed := group[other.name]
			if listed && strings.HasPrefix(spec, "file:") && other.spec != spec {
				return errors.New("a file: dependency is given another spec in " + other.field)
			}
		}
	}
	const notRange = " holds a spec that is not a version or a range"
	for _, group := range []struct {
		field string
		specs map[string]string
	}{{"dependencies", m.Dependencies}, {"devDependencies", m.DevDependencies}} {
		for _, spec := range group.specs {
			if !strings.HasPrefix(spec, "file:") && !versionRange(spec) {
				return errors.New(group.field + notRange)
			}
		}
	}
	for _, other := range m.Others {
		copied := strings.HasPrefix(other.spec, "file:") &&
			(m.Dependencies[other.name] == other.spec || m.DevDependencies[other.name] == other.spec)
		if !copied && !versionRange(other.spec) {
			return errors.New(other.field + notRange)
		}
	}
	return nil
}

// Claim takes any directory that has a manifest.
func (Pack) Claim(files kp.FileList, read kp.Reader) (kp.Claim, bool) {
	if !files.Contains("package.json") {
		return kp.Claim{}, false
	}
	m, err := readManifest(read, "package.json")
	if err != nil {
		return kp.Claim{}, false
	}
	return kp.Claim{Package: m.Name}, true
}

// localDependencies maps a sibling directory's base name to its relative path,
// for every "file:" dependency.  Anything else under "file:" is refused: the
// pilot stages only siblings.
func localDependencies(m manifest) (map[string]string, error) {
	if err := unshadowed(m); err != nil {
		return nil, err
	}
	out := map[string]string{}
	for _, group := range []struct {
		field string
		specs map[string]string
	}{{"dependencies", m.Dependencies}, {"devDependencies", m.DevDependencies}} {
		for _, spec := range group.specs {
			rel, ok := strings.CutPrefix(spec, "file:")
			if !ok {
				continue
			}
			clean := path.Clean(rel)
			base := path.Base(clean)
			if clean != "../"+base || base == ".." {
				return nil, errors.New("a file: dependency in " + group.field + " must name a sibling directory")
			}
			out[base] = clean
		}
	}
	return out, nil
}

// fileNames maps each "file:" dependency's name to its directory.  It is for a
// manifest that localDependencies has accepted.
func fileNames(m manifest) map[string]string {
	out := map[string]string{}
	for _, group := range []map[string]string{m.Dependencies, m.DevDependencies} {
		for name, spec := range group {
			if rel, ok := strings.CutPrefix(spec, "file:"); ok {
				out[name] = path.Clean(rel)
			}
		}
	}
	return out
}

// LocalDependencies names each "file:" dependency of "dependencies" and
// "devDependencies" and its directory, for the gate's check that the test
// tooling is the judge's own (KILN22 section 5.1).  It refuses what Expand
// refuses of a manifest's dependency fields: an unknown field, a name that is
// not a lower-case package name, a name those two take from two places, and a
// "file:" dependency that "optionalDependencies", "peerDependencies" or
// "overrides" gives another spec, and any other spec that is not a version or a
// range.  It reads no lockfile: that the install puts
// the directory under the name is the lockfile check's to hold (lock.go).
func (Pack) LocalDependencies(read kp.Reader) (map[string]string, error) {
	m, err := readManifest(read, "package.json")
	if err != nil {
		return nil, err
	}
	if _, err := localDependencies(m); err != nil {
		return nil, err
	}
	return fileNames(m), nil
}

// directoryOf says where an action runs: "." for a plain name, or the sibling
// named after the colon.
func directoryOf(name string, deps map[string]string) (string, error) {
	_, dep, has := strings.Cut(name, ":")
	if !has {
		return ".", nil
	}
	dir, ok := deps[dep]
	if !ok {
		return "", errors.New("an action names a file: dependency that the manifest does not have")
	}
	return dir, nil
}

func contains(list []string, want string) bool {
	for _, v := range list {
		if v == want {
			return true
		}
	}
	return false
}

// Expand turns declared rules into argv.
func (p Pack) Expand(decl kp.Declaration, read kp.Reader) (kp.Fragment, error) {
	m, err := readManifest(read, "package.json")
	if err != nil {
		return kp.Fragment{}, err
	}
	// Either could give a name in a source another file than it says.
	if m.Redirects {
		return kp.Fragment{}, errors.New(`package.json may not have "exports" or "imports"`)
	}
	deps, err := localDependencies(m)
	if err != nil {
		return kp.Fragment{}, err
	}
	frag := kp.Fragment{
		Tools: []kp.Tool{
			{Name: "node", Version: runtimeVersion, Probe: []string{"node", "--version"}},
			{Name: "npm-cli", Version: managerVersion,
				Locate: []string{"node", "-p", locateManager},
				Probe:  []string{"node", "{npm-cli}", "--version"}},
		},
		ToolRoots:       []kp.Root{{Name: "node", Probe: []string{"node", "-p", installRoot}}},
		DependencyRoots: []string{"node_modules"},
	}
	installs := map[string]string{} // install action name -> directory
	for _, d := range decl.Actions {
		if d.Rule == ruleInstall {
			dir, err := directoryOf(d.Name, deps)
			if err != nil {
				return kp.Fragment{}, err
			}
			installs[d.Name] = dir
		}
	}
	compile := compilation{lists: compileLists{}, configs: map[string][]string{}, built: map[string]bool{},
		tested: map[string]bool{}, roles: decl.Files}
	for _, f := range sortedKeys(decl.Files) {
		if base := path.Base(f); base == ".npmrc" || base == "npm-shrinkwrap.json" {
			return kp.Fragment{}, errors.New(f + " would change what the install does, so the package may not have one")
		}
	}
	for _, d := range decl.Actions {
		dir, err := directoryOf(d.Name, deps)
		if err != nil {
			return kp.Fragment{}, err
		}
		a := kp.Action{
			Name: d.Name, Rule: d.Rule, RuleVersion: ruleVersion, Kind: kp.Exec, Dir: dir,
			Env:    []kp.Env{{Name: "UV_USE_IO_URING", Value: "0"}},
			Inputs: d.Inputs, Uses: d.Uses, Outputs: d.Outputs,
		}
		switch d.Rule {
		case ruleInstall:
			err = install(&a, d, dir, deps, fileNames(m), read)
		case ruleBuild:
			err = build(&a, d, dir, read, compile)
		case ruleTest:
			err = test(&a, d, dir, read, compile)
		default:
			err = errors.New("unknown rule " + d.Rule)
		}
		if err == nil && d.Rule != ruleInstall && !usesInstallIn(d.Uses, installs, dir) {
			err = errors.New("must use the " + ruleInstall + " action of its directory")
		}
		if err != nil {
			return kp.Fragment{}, errors.New("action " + d.Name + ": " + err.Error())
		}
		frag.Actions = append(frag.Actions, a)
	}
	// A package may split its tests over several actions.  Judge sees one
	// action at a time, so each is told the whole list.
	packageTests := testSources(decl.Actions)
	warrants := packageWarrants(decl.Actions, decl.Files)
	for i := range frag.Actions {
		if frag.Actions[i].Rule == ruleTest {
			frag.Actions[i].PackageTests = packageTests
			frag.Actions[i].PackageWarrants = warrants
		}
	}
	// Before anything runs.  Judge looks again, at every file that is on disk,
	// so one that cannot be read here is not passed over there.
	for _, f := range sortedKeys(decl.Files) {
		if strings.HasPrefix(f, "src/") || strings.HasPrefix(f, "tests/") {
			if data, err := read.ReadFile(f); err == nil {
				if err := sourceText(f, data); err != nil {
					return kp.Fragment{}, err
				}
				if found := mapComment(data); found != "" {
					return kp.Fragment{}, errors.New("source-map-comment: " + f + " contains " + found)
				}
			}
		}
	}
	if err := checkReferenced(decl, read); err != nil {
		return kp.Fragment{}, err
	}
	if err := compile.lists.check(decl.Files, compile.configs, compile.built, compile.tested); err != nil {
		return kp.Fragment{}, err
	}
	return frag, nil
}

// testSources are the test files the package's test actions run, sorted.
func testSources(actions []kp.Declared) []string {
	seen := map[string]bool{}
	for _, d := range actions {
		if d.Rule != ruleTest {
			continue
		}
		for _, in := range d.Inputs {
			if strings.HasSuffix(in, ".test.ts") {
				seen[in] = true
			}
		}
	}
	return sortedKeys(seen)
}

func usesInstallIn(uses []string, installs map[string]string, dir string) bool {
	for _, u := range uses {
		if d, ok := installs[u]; ok && d == dir {
			return true
		}
	}
	return false
}

// need reports the first of files that is not a declared input.
func need(d kp.Declared, files ...string) error {
	for _, f := range files {
		if !contains(d.Inputs, f) {
			return errors.New(f + " must be a declared input")
		}
	}
	return nil
}

// install is the only rule with network access.  Lifecycle scripts never run.
func install(a *kp.Action, d kp.Declared, dir string, deps, names map[string]string, read kp.Reader) error {
	a.Kind, a.Network = kp.Fetch, true
	a.PassEnv = []string{"NODE_EXTRA_CA_CERTS"}
	a.Argv = [][]string{{"node", "{npm-cli}", "ci", "--ignore-scripts", "--no-audit", "--no-fund",
		"--registry=" + registry}}
	want := path.Join(dir, dependencies)
	if len(d.Outputs) != 1 || d.Outputs[0] != want {
		return errors.New("outputs must be exactly " + want)
	}
	files := []string{path.Join(dir, "package.json"), path.Join(dir, "package-lock.json")}
	if dir == "." {
		var names []string
		for name := range deps {
			names = append(names, name)
		}
		sort.Strings(names)
		for _, name := range names {
			files = append(files, path.Join(deps[name], "package.json"))
		}
	}
	got := append([]string(nil), d.Inputs...)
	sort.Strings(got)
	listed := append([]string(nil), files...)
	sort.Strings(listed)
	if strings.Join(got, "\n") != strings.Join(listed, "\n") {
		return errors.New("an install reads exactly " + strings.Join(listed, ", "))
	}
	// The lockfile must link what this directory's manifest takes from a
	// directory, and may install nothing else under those names or the
	// package's own.
	own := names
	if dir != "." {
		m, err := readManifest(read, path.Join(dir, "package.json"))
		if err != nil {
			return err
		}
		if _, err := localDependencies(m); err != nil {
			return err
		}
		own = fileNames(m)
	}
	return checkLock(read, path.Join(dir, "package-lock.json"), own, names)
}

func build(a *kp.Action, d kp.Declared, dir string, read kp.Reader, c compilation) error {
	a.Argv = [][]string{{"node", compiler, "-p", "tsconfig.json"}}
	config := path.Join(dir, "tsconfig.json")
	if err := need(d, path.Join(dir, "package.json"), path.Join(dir, "package-lock.json"), config); err != nil {
		return err
	}
	cfg, err := readConfig(d, config, read)
	if err != nil {
		return err
	}
	if dir != "." {
		return dependencySources(a, d, dir, cfg)
	}
	if err := c.inputsMayCompile(d, false); err != nil {
		return err
	}
	c.note(d, config, cfg.Files, c.built)
	return nil
}

// dependencySources adds to a "dep:" action the files its dependency's
// configuration lists.  That list is the one source of truth, so the
// declaration does not copy it.
func dependencySources(a *kp.Action, d kp.Declared, dir string, cfg compilerConfig) error {
	if !strings.HasPrefix(d.Name, "dep:") {
		return errors.New("only a dep: action builds another directory")
	}
	for _, in := range d.Inputs {
		if isCode(in) {
			return mismatch(in + " is code: a dependency lists its own, and nothing else brings any")
		}
	}
	inputs := append([]string(nil), d.Inputs...)
	for _, f := range cfg.Files {
		if f == "" || f != path.Clean(f) || path.IsAbs(f) || f == ".." || strings.HasPrefix(f, "../") ||
			strings.ContainsAny(f, "*?[") || !isSource(f) {
			return mismatch(path.Join(dir, "tsconfig.json") + ` "files" may only list sources inside the dependency, not ` + f)
		}
		inputs = append(inputs, path.Join(dir, f))
	}
	a.Inputs = inputs
	return nil
}

// compileLists gathers, for each compiler configuration of the package, the
// TypeScript files of the package declared as inputs of the actions that
// compile with it.
type compileLists map[string]map[string]bool

func isSource(name string) bool {
	for _, ext := range []string{".ts", ".tsx", ".mts", ".cts"} {
		if strings.HasSuffix(name, ext) {
			return true
		}
	}
	return false
}

// isCode reports whether the runtime or the compiler could run or read a file
// as code.
func isCode(name string) bool {
	lower := strings.ToLower(name)
	for _, ext := range []string{".js", ".mjs", ".cjs", ".jsx", ".node", ".wasm"} {
		if strings.HasSuffix(lower, ext) {
			return true
		}
	}
	return isSource(lower)
}

func mismatch(detail string) error { return errors.New("compile-list-mismatch: " + detail) }

// readChain reads one configuration and everything it extends, returning the
// first and the paths of those it extends.  None may name files by pattern:
// the list the compiler gets is the "files" one.  allowed says whether a
// configuration may be read.
func readChain(config string, read kp.Reader, allowed func(string) error) (compilerConfig, []string, error) {
	var first compilerConfig
	var parents []string
	seen := map[string]bool{}
	for at := config; at != ""; {
		if seen[at] || len(seen) == 8 {
			return first, nil, mismatch(config + " extends itself or too many")
		}
		if err := allowed(at); err != nil {
			return first, nil, err
		}
		cfg, err := parseConfig(read, at)
		if err != nil {
			return first, nil, err
		}
		if cfg.Patterns {
			return first, nil, mismatch(at + ` may not have "include", "exclude" or "references"`)
		}
		if len(seen) == 0 {
			first = cfg
		} else {
			parents = append(parents, at)
			first.Strict = first.Strict || cfg.Strict
			if first.SourceMap == nil {
				first.SourceMap = cfg.SourceMap // the nearest one that says wins
			}
		}
		seen[at] = true
		parent := cfg.Extends
		if parent == "" {
			break
		}
		if !strings.HasPrefix(parent, "./") && !strings.HasPrefix(parent, "../") || !strings.HasSuffix(parent, ".json") {
			return first, nil, mismatch(at + " must extend a .json file by relative path")
		}
		at = path.Join(path.Dir(at), parent)
	}
	return first, parents, nil
}

// readConfig reads the configuration an action compiles with: all of its
// chain are declared inputs, and it states "files".
func readConfig(d kp.Declared, config string, read kp.Reader) (compilerConfig, error) {
	first, _, err := readChain(config, read, func(at string) error { return need(d, at) })
	if err == nil && len(first.Files) == 0 {
		err = mismatch(config + ` must state "files"`)
	}
	if err == nil && !first.Strict {
		err = mismatch(config + ` must be "strict": true, itself or by what it extends`)
	}
	return first, err
}

// isConfig reports whether a path is named like a compiler configuration.
func isConfig(name string) bool {
	base := path.Base(name)
	return strings.HasPrefix(base, "tsconfig") && strings.HasSuffix(base, ".json")
}

// checkReferenced checks every compiler configuration the declarations name,
// as an input or as a file of the package, whether or not an action compiles
// with it, so that a pattern cannot sit beside the lists.  Each states "files"
// unless another one extends it, and a package's configuration lists only its
// declared sources and tests.
func checkReferenced(decl kp.Declaration, read kp.Reader) error {
	named := map[string]bool{}
	for _, d := range decl.Actions {
		for _, in := range d.Inputs {
			if isConfig(in) {
				named[in] = true
			}
		}
	}
	for f := range decl.Files {
		if isConfig(f) {
			named[f] = true
		}
	}
	configs := map[string]compilerConfig{}
	extended := map[string]bool{}
	for _, name := range sortedKeys(named) {
		cfg, parents, err := readChain(name, read, func(string) error { return nil })
		if err != nil {
			return err
		}
		configs[name] = cfg
		for _, p := range parents {
			extended[p] = true
		}
	}
	for _, name := range sortedKeys(configs) {
		files := configs[name].Files
		if len(files) == 0 && !extended[name] {
			return mismatch(name + ` must state "files"`)
		}
		if !extended[name] && !configs[name].Strict {
			return mismatch(name + ` must be "strict": true, itself or by what it extends`)
		}
		if _, ours := decl.Files[name]; !ours {
			continue // a dependency's: its list is its own package's
		}
		for _, f := range files {
			listed := path.Join(path.Dir(name), f)
			if role := decl.Files[listed]; role != "source" && role != "test" {
				return mismatch(name + " lists " + f + ", which is not a declared source or test")
			}
		}
	}
	return nil
}

// add records that an action compiles with config, and which of the package's
// sources it declares.
func (l compileLists) add(d kp.Declared, dir, config string) {
	if l[config] == nil {
		l[config] = map[string]bool{}
	}
	for _, in := range d.Inputs {
		if rel, ours := inPackage(dir, in); ours && isSource(rel) {
			l[config][rel] = true
		}
	}
}

// inPackage gives an input's path within the package at dir.
func inPackage(dir, in string) (string, bool) {
	if dir != "." {
		return strings.CutPrefix(in, dir+"/")
	}
	return in, !strings.HasPrefix(in, "../")
}

// compilation is what the declared actions compile, gathered for check.
type compilation struct {
	lists         compileLists
	configs       map[string][]string // configuration -> its "files"
	built, tested map[string]bool     // package files a build or a test reads
	roles         map[string]string   // every declared file of the package
}

// inputsMayCompile keeps out of a compile or a test run every file that could
// put code there that is neither a source nor a test: in the package, only
// sources, a test run's test sources, and JSON; from outside it, no code.
// Nothing else is staged, so an import cannot reach it.
func (c compilation) inputsMayCompile(d kp.Declared, tests bool) error {
	for _, in := range d.Inputs {
		rel, ours := inPackage(".", in)
		role := c.roles[rel]
		switch {
		case !ours && isCode(in):
			return mismatch(in + " is code from outside the package")
		case !ours || role == "source" || strings.HasSuffix(in, ".json"):
		case tests && role == "test" && isSource(in):
		default:
			return mismatch(in + " is not a source, a test or JSON")
		}
	}
	return nil
}

func (c compilation) note(d kp.Declared, config string, files []string, read map[string]bool) {
	c.configs[config] = files
	c.lists.add(d, ".", config)
	for _, in := range d.Inputs {
		read[in] = true
	}
}

// check holds each configuration's "files" to the declarations, and the file
// records to what is compiled.
func (l compileLists) check(files map[string]string, configs map[string][]string, built, tested map[string]bool) error {
	for _, config := range sortedKeys(l) {
		var want []string
		for f := range l[config] {
			want = append(want, f)
		}
		got := append([]string(nil), configs[config]...)
		sort.Strings(want)
		sort.Strings(got)
		if strings.Join(got, "\n") != strings.Join(want, "\n") {
			return mismatch(config + ` "files" must list exactly the declared sources: ` + strings.Join(want, ", "))
		}
	}
	for _, f := range sortedKeys(files) {
		switch {
		case strings.HasPrefix(f, "src/") != (files[f] == "source"):
			return mismatch(f + ": a file has the role source if and only if it is under src/")
		case files[f] == "test" && isSource(f) && !strings.HasPrefix(f, "tests/"):
			return mismatch(f + " is a test and must be under tests/")
		case files[f] == "source" && !built[f]:
			return mismatch(f + " is a source that no build reads")
		case files[f] == "test" && isSource(f) && !tested[f]:
			return mismatch(f + " is a test that no test action reads")
		}
	}
	return nil
}

func sortedKeys[V any](m map[string]V) []string {
	keys := make([]string, 0, len(m))
	for k := range m {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	return keys
}

// test compiles exactly the declared test files and runs them with the two
// coverage floors.
func test(a *kp.Action, d kp.Declared, dir string, read kp.Reader, c compilation) error {
	if dir != "." {
		return errors.New("tests run in the package itself")
	}
	if len(d.Tests) == 0 {
		return errors.New("a test action must declare its test names")
	}
	config := "tsconfig." + d.Name + ".json"
	if err := need(d, "package.json", "package-lock.json", "tsconfig.json", config); err != nil {
		return err
	}
	var files []string
	for _, in := range d.Inputs {
		if strings.HasSuffix(in, ".test.ts") {
			if !strings.HasPrefix(in, "tests/") {
				return errors.New("test files live under tests/, not " + in)
			}
			files = append(files, in)
		}
	}
	if len(files) == 0 {
		return errors.New("no test files are declared")
	}
	sort.Strings(files)
	cfg, err := readConfig(d, config, read)
	if err != nil {
		return err
	}
	// The runtime credits coverage through the source map.  The compiler's own
	// is the only one that may say which lines ran.
	if cfg.SourceMap == nil || !*cfg.SourceMap {
		return mismatch(config + ` must have "sourceMap": true, itself or by what it extends`)
	}
	if err := c.inputsMayCompile(d, true); err != nil {
		return err
	}
	for _, f := range sortedKeys(c.roles) {
		if c.roles[f] == "source" && !contains(d.Inputs, f) {
			return mismatch(f + " is a source the test run does not stage")
		}
	}
	c.note(d, config, cfg.Files, c.tested)
	out := cfg.OutDir
	top, _, _ := strings.Cut(out, "/")
	if !plainDir.MatchString(out) || out != path.Clean(out) || top == "src" || top == "tests" || top == "node_modules" ||
		cfg.RootDir != "." {
		return errors.New(config + ` must set rootDir "." and an outDir that is a plain directory of its own`)
	}
	for _, o := range d.Outputs {
		if !strings.HasPrefix(o, out+"/") {
			return errors.New("every output is under " + out + ", not " + o)
		}
	}
	// Both include patterns are needed: with source maps the runtime applies
	// them to the compiled path and to the mapped one, and either alone gives
	// an empty report that passes at 100%.  The coverage records go to a file
	// in the run's scratch directory, written after the tests end.
	const records = "lcov.info"
	a.CoverageFile = records
	run := []string{"node", "--enable-source-maps", "--experimental-test-coverage",
		"--test-coverage-lines=95", "--test-coverage-branches=95",
		"--test-coverage-include=" + out + "/src/**", "--test-coverage-include=src/**/*.ts",
		"--test-coverage-exclude=../**", "--test-coverage-exclude=tests/**",
		"--test-coverage-exclude=" + out + "/tests/**",
		"--test-reporter=tap", "--test-reporter-destination=stdout",
		"--test-reporter=lcov", "--test-reporter-destination={tmp}/" + records,
		"--test"}
	for _, f := range files {
		js := out + "/" + strings.TrimSuffix(f, ".ts") + ".js"
		a.TestFiles = append(a.TestFiles, js)
		run = append(run, js)
	}
	a.Argv = [][]string{{"node", compiler, "-p", config}, run}
	// For the range judge (rangejudge.go): the runtime keeps its raw block
	// coverage, and the compiled files and maps are captured before any test
	// code runs.
	a.LastEnv = []kp.Env{{Name: rangeVariable, Value: "{tmp}/" + rangeDir}}
	a.RangeDir = rangeDir
	for _, f := range sortedKeys(c.roles) {
		if c.roles[f] == "source" && isSource(f) && f != barrel {
			js, sourceMap := builtPaths(out, f)
			a.BuiltFiles = append(a.BuiltFiles, js, sourceMap)
		}
	}
	a.Tests = d.Tests
	return nil
}
