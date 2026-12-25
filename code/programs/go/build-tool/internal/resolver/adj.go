package resolver

// ADJ dependencies fail closed
// ============================
//
// Every other language has an ecosystem manifest that its own toolchain
// checks: a misspelled crate name fails `cargo build`. An ADJ package's graph
// edges come only from its BUILD comment,
//
//	# build-tool: deps=rust/adj-lang-cli,adj/facts/mathematics
//
// and the general parser drops a name it does not know. A dropped name is a
// missing edge: the dependency changes, the package is not rebuilt, and the
// build passes. So for ADJ three things are errors:
//
//  1. an entry that names no discovered package;
//  2. no entry for the ADJ tool that the package's BUILD runs;
//  3. a dependency declared in adj-package.json with no matching entry;
//  4. a "# build-tool:" line that is not a readable deps= line;
//  5. a Starlark BUILD. Its declared srcs narrow both change detection and
//     hashing, so one reviewed BUILD could leave every later edit of a
//     rulebook untested.

import (
	"fmt"
	"regexp"
	"sort"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/adjpkg"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	starlarkeval "github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/starlark"
)

// adjToolPackage is the package every ADJ BUILD runs (ADJ-PACKAGES §7.1).
const adjToolPackage = "rust/adj-lang-cli"

// buildToolLineRe finds every comment that was meant as a directive, readable
// or not, near-misses such as "# build_tool: deps=" and "# Build-Tool deps="
// included. Prose that merely mentions the build tool has neither the colon
// nor "deps" after the name.
var buildToolLineRe = regexp.MustCompile(`(?im)#[ \t]*build[-_ ]?tool[ \t]*(:|deps).*$`)

const adjDependencyCode = "ADJ_DEPENDENCY_INVALID"

// AdjDependencyError names the ADJ package and the entry at fault.
type AdjDependencyError struct {
	Code    string
	Package string
	Entry   string
	Reason  string
}

func (e *AdjDependencyError) Error() string {
	return fmt.Sprintf("%s: package=%s entry=%s: %s", e.Code, e.Package, e.Entry, e.Reason)
}

// checkAdjDeps validates one ADJ package. universe is every discovered
// package, so a -language run does not call a filtered-out package unknown.
func checkAdjDeps(pkg discovery.Package, universe []discovery.Package) error {
	invalid := func(entry, reason string) error {
		return &AdjDependencyError{Code: adjDependencyCode, Package: pkg.Name, Entry: entry, Reason: reason}
	}
	names := make(map[string]bool, len(universe))
	for _, other := range universe {
		names[other.Name] = true
	}

	if starlarkeval.IsStarlarkBuild(pkg.BuildContent) {
		return invalid("BUILD", "an ADJ package needs a shell BUILD, not a Starlark one")
	}
	for _, line := range buildToolLineRe.FindAllString(pkg.BuildContent, -1) {
		if !buildToolDepsRe.MatchString(line) {
			return invalid(strings.TrimSpace(line), "unreadable \"# build-tool:\" line")
		}
	}
	if unknown := UnresolvedBuildToolDeps(pkg, names); len(unknown) > 0 {
		return invalid(unknown[0], "deps= names no discovered package")
	}
	declared := make(map[string]bool)
	for _, name := range parseBuildToolDeps(pkg, names) {
		declared[name] = true
	}
	if !declared[adjToolPackage] {
		return invalid(adjToolPackage, "missing from the BUILD's \"# build-tool: deps=\" line")
	}

	manifest, _, err := adjpkg.ReadManifest(pkg.Path)
	if err != nil {
		return invalid(adjpkg.ManifestName, err.Error())
	}
	sort.Strings(manifest.Dependencies)
	for _, dependency := range manifest.Dependencies {
		name := "adj/" + dependency
		switch {
		case name == pkg.Name:
			return invalid(name, "adj-package.json depends on its own package")
		case !names[name]:
			return invalid(name, "adj-package.json dependency names no discovered package")
		case !declared[name]:
			return invalid(name, "in adj-package.json dependencies but missing from deps=")
		}
	}
	return nil
}
