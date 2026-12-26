// Package kilnplugin is the boundary between Kiln's core and a language pack
// (KILN22 section 3, the smallest slice of KILN17's plugin API).
//
// # The split
//
//	core (kiln)                          pack (for example a package manager)
//	-----------------------------        ------------------------------------
//	tracked files, content hashes        what a manifest and lockfile mean
//	replay of the change log             which argv a rule name means
//	staging, running argv, judging loop  tool pins, probes and environment
//	the report                           how to read a test runner's output
//
// The core only ever handles paths, bytes, argv, environment pairs and
// digests.  Everything that knows a language lives behind [Pack].  That is why
// nothing in this package names a language, a tool or a file format: the
// neutral words are "tools", "tool roots" and "dependency roots".
//
// # Purity
//
// Every Pack method receives all of its input as values and returns values.
// A pack never opens a file, starts a process or reads the environment.  It
// asks: "which directory is my candidate?" through a [Reader] the core
// controls, and it says what should run through [Action] values that the core
// executes.  Think of a pack as a translator: it turns a short declaration
// ("unit: a test run over these files") into an exact recipe, and it later
// turns the recipe's raw output into a verdict.
//
// # Mapping onto KILN17's hooks
//
//	Pack.Describe    registration (name, version, rule names)
//	Pack.Claim       the claim hook: exactly one pack per directory
//	Pack.Expand      the expand hook: rules become actions
//	Pack.Judge       the evidence of each exec step
package kilnplugin

// Description identifies a pack and the rule names it can expand.
type Description struct {
	Name    string
	Version string
	Rules   []string
	// Fetched maps a fetch rule to the only pattern its outputs may declare,
	// such as a dependency directory a lockfile fills.
	Fetched map[string]string
	// TestPrefix and TestSuffix name the package's test files: a tracked file
	// under TestPrefix that ends in TestSuffix must be run by some test
	// action (KILN22 section 8.2 rule 7).
	TestPrefix, TestSuffix string
	// JudgeSources are prefixes of repository paths that are part of the
	// judge although they are not compiled into Kiln: the test tooling the
	// package's tests run on (section 5.1).  A gate serves them from the base
	// commit, so a change cannot alter the tooling that judges it.
	JudgeSources []string
	// GatePaths are further prefixes whose change means the judge itself is
	// changing.  JudgeSources are gate paths already.
	GatePaths []string
}

// Comparer is a pack that can also read what the package's older build file
// leaves behind, so that a gate can compare the two (KILN22 section 9).  Like
// [Pack] it is pure: it is given bytes and returns values.
type Comparer interface {
	// LegacyEnv is added to the environment of the older build's commands, so
	// that its test runner also writes a report and a coverage file.  Both
	// paths are absolute and use "/".
	LegacyEnv(reportFile, coverageFile string) []Env
	// LegacyResults reads those two files.  What it cannot account for is an
	// error.
	LegacyResults(report, coverage []byte) ([]Test, []Coverage, error)
}

// LocalDependent is a pack that can say which directories of the repository a
// package's manifest depends on.  A gate uses it to hold the test tooling to
// the judge's own sources (KILN22 section 5.1).  It is pure.
type LocalDependent interface {
	// LocalDependencies maps each dependency taken from a directory to that
	// directory, relative to the package.  A name the manifest also takes from
	// somewhere else is an error.
	LocalDependencies(read Reader) (map[string]string, error)
}

// EntryKind is what a directory entry is.  Links are never followed.
type EntryKind string

const (
	File    EntryKind = "file"
	Dir     EntryKind = "dir"
	Symlink EntryKind = "symlink"
	// Other is anything else, including an entry that cannot be read.
	Other EntryKind = "other"
)

// Entry is one name in a directory.
type Entry struct {
	Name string
	Kind EntryKind
}

// Reader gives a pack the text of the candidate package, and nothing else.
// Paths are relative to the package directory and use "/".  A path that leaves
// the directory with "../" is served only when the core has declared it as an
// input.
//
// hand-written mirror of the planned VER38 Warrant host contract
// host-text-read; to be replaced by a generated interface.
type Reader interface {
	// ReadFile returns the bytes of one tracked file.
	ReadFile(path string) ([]byte, error)
	// Glob returns the tracked files matching a pattern, sorted.
	Glob(pattern string) ([]string, error)
}

// Lister names what is in a directory of the candidate package, without
// following links.
//
// hand-written mirror of the planned VER38 Warrant host contract
// host-entry-list; to be replaced by a generated interface.
type Lister interface {
	// List returns the tracked entries directly under a directory of the
	// package ("." for the package itself), sorted by name.  A directory with
	// nothing tracked under it is empty.
	List(dir string) ([]Entry, error)
}

// FileList is the tracked files under a candidate directory, relative to it,
// sorted bytewise.
type FileList []string

// Contains reports whether the list holds path.
func (f FileList) Contains(path string) bool {
	for _, p := range f {
		if p == path {
			return true
		}
	}
	return false
}

// Claim is a pack saying "this directory is mine".
type Claim struct {
	// Package is the pack's own name for what it claimed, for the report.
	Package string
}

// Floors are the least a test action must report having done (KILN22 section
// 10.6).  Zero means the owner file says nothing about that count.
type Floors struct {
	Cases      int // cases executed by each property
	Iterations int // mutation calls of each fuzz target
	Accepted   int // inputs each fuzz target accepted
}

// Declared is one action as the package's change log declares it.  It names a
// rule and facts about the package; the pack turns it into argv.
type Declared struct {
	Name         string   // "install", "build", "unit", "dep:pbt", ...
	Rule         string   // the pack rule that expands it
	Inputs       []string // paths or patterns, relative to the package
	Uses         []string // actions whose outputs this one needs
	Outputs      []string // patterns this action may create
	Tests        []string // expected test names, "suite > test"
	RemovedTests []string // names deliberately dropped, listed in review
	Why          string   // why the action exists
}

// Declaration is every declared action of one package.
type Declaration struct {
	Actions []Declared
	// Files is every declared file of the package: path to role (source, test,
	// config or doc).
	Files map[string]string
}

// Tool is a program the pack needs, with the exact version it was pinned to.
//
// Locate, when set, is an argv whose single output line is the path of the
// tool, so that argv elsewhere may refer to it as "{name}".  It exists for
// tools that are scripts run by another tool and whose location differs
// between operating systems.
type Tool struct {
	Name    string
	Version string
	Locate  []string
	Probe   []string // prints the version
}

// Root is a host directory the tools may read.  A pure pack cannot know where
// a tool is installed, so it gives an argv that prints the directory.
type Root struct {
	Name  string
	Probe []string
}

// Kind says how the core treats an action.
type Kind string

const (
	// Fetch may use the network and fills dependency roots.  It is never a
	// verdict about the package's own sources.
	Fetch Kind = "fetch"
	// Exec runs with no network and is judged.
	Exec Kind = "exec"
)

// Env is one environment pair a rule adds to the empty environment.
type Env struct {
	Name, Value string
}

// Action is a fully expanded recipe.  All paths are relative to the package
// directory.
type Action struct {
	Name        string
	Rule        string
	RuleVersion string
	Kind        Kind
	// Dir is where the argv run, relative to the package ("." or a sibling).
	Dir string
	// Argv is run in order without a shell; the first failure stops it.  The
	// first word of each is a Tool name, resolved by the core.
	Argv [][]string
	Env  []Env
	// PassEnv names host variables forwarded to a fetch action only, such as
	// a proxy certificate bundle.
	PassEnv []string
	Inputs  []string
	// Absent are paths a tool is known to probe that must not exist.
	Absent  []string
	Uses    []string
	Outputs []string
	Network bool
	// Tests are the declared test names; non-nil marks a test action.
	Tests []string
	// TestFiles are the compiled test files handed to the runner.  A runner
	// result named after one of them is a file with no tests of its own.
	TestFiles []string
	// PackageTests are the test sources that any test action of the package
	// runs.  A package may split its tests over several actions, so a test
	// file on disk must be in this list, not in each action's own.
	PackageTests []string
	// PackageWarrants are the Warrant files of the package, so that a judge
	// can tell that an action has stopped declaring one.
	PackageWarrants []string
	// RetiredTests are declared test names that the package's owner file
	// retires: a judge that holds tests to a contract accepts them though the
	// contract no longer names them.  Accepts only; it requires nothing.
	RetiredTests []string
	// Floors are the evidence floors that the package's owner file raises.  A
	// judge holds its own floors and takes the higher of the two, so these can
	// only ask for more.
	Floors Floors
	// CoverageFile names the file the argv write in the run's private scratch
	// directory, which argv spell "{tmp}".  The core reads it for Judge.
	CoverageFile string
	// LastEnv is added to the environment of the last argv only; "{tmp}" in a
	// value is the scratch directory, as in argv.
	LastEnv []Env
	// RangeDir names a directory in the scratch directory that the last argv
	// writes raw coverage files into.  The core reads them for Judge.
	RangeDir string
	// BuiltFiles are files the earlier argv write that Judge needs as they
	// were before the last one ran.  The core reads them in between, and fails
	// the action if the last argv changes one.
	BuiltFiles []string
}

// Fragment is what one package expands to.
type Fragment struct {
	Tools           []Tool
	ToolRoots       []Root
	DependencyRoots []string
	Actions         []Action
}

// TestRunResult is what running an action's argv produced.
//
// hand-written mirror of the result of the planned VER38 Warrant host contract
// host-test-run {status, tap, lcov}; to be replaced by a generated type.
// Neither byte field is trusted: both can hold anything a test printed.
type TestRunResult struct {
	// Status is the exit status of the last argv that ran; -1 for a signal.
	Status int
	// TAP is that argv's standard output.
	TAP []byte
	// LCOV is the coverage file, or nil if none was asked for or written.
	LCOV []byte
	// Ranges are the files found in Action.RangeDir.
	Ranges [][]byte
	// Built holds each of Action.BuiltFiles that could be read before the last
	// argv, by the name the action gave it.
	Built map[string][]byte
	// WorkDir is the host's path of the directory the argv ran in, for a Judge
	// that must match what a tool reports by full path.
	WorkDir string
}

// Test is one leaf test result, named "suite > test".
type Test struct {
	Name   string
	Passed bool
}

// Coverage is one measured file, in hundredths of a percent so that no
// floating point decides a gate.
type Coverage struct {
	File   string
	Line   int
	Branch int
	// Range is the share of the file's code that ran, where it is measured.
	Range int
}

// Failure is one reason an action did not pass.
type Failure struct {
	Code   string
	Detail string
}

// Verdict is the judgement on one action.  Passed is true only when Failures
// is empty.
type Verdict struct {
	Passed   bool
	Tests    []Test
	Failures []Failure
	Coverage []Coverage
}

// Fail records a failure and clears Passed.
func (v *Verdict) Fail(code, detail string) {
	v.Passed = false
	v.Failures = append(v.Failures, Failure{Code: code, Detail: detail})
}

// Pack is a language pack.  Plugins are compiled in and assembled explicitly by
// the program; there is no registry and no init-time registration.
type Pack interface {
	Describe() Description
	Claim(files FileList, read Reader) (Claim, bool)
	Expand(decl Declaration, read Reader) (Fragment, error)
	// Judge turns a run of an action that did run to the end, and the sources,
	// into a verdict.  The core separately requires every argv to exit 0.
	Judge(action Action, result TestRunResult, read Reader, list Lister) (Verdict, error)
}
