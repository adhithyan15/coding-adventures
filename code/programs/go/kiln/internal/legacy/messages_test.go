package legacy

import (
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"math"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/source"
)

// The corpus every builder is checked with: the same hostile strings as the
// internal/sandbox slice.  Quotes, backslashes, newlines, NUL and other
// control bytes, stray fmt verbs, shell and list separators, invalid UTF-8,
// CJK, emoji, the line and paragraph separators, a byte-order mark, and
// lengths around short()'s 40 runes and far past it.  Most call sites pass
// short(x), which strips control characters, but the builders must not rely
// on that: several (r.Path, tool, path, mod, from) are passed raw.
var (
	msgTexts = []string{
		"", "plain", "/usr/lib", "a/b/c", `quo"te`, `back\slash`, `\"`, "two\nlines", "cr\rlf\r\n",
		"tab\there", "\x00", "nul\x00inside", "\x01\x1f\x7f", "\x1b[31mred", "ünïcødé", "日本語", "\xff\xfe",
		"\xc0\x80", "\xed\xa0\x80", "a\xffb", "\u2028\u2029", "\ufeff", "\U0001f600", "\ufffd",
		"50%d %w %v %q %s %x %#x %!", "%!w(<nil>)", "<nil>", "[linux darwin windows]", "pins[go]",
		"$HOME/.cargo", "a:b;c", "*", "; rm -rf /", ")(", "--", "-o", "-name=value",
		strings.Repeat("x", 39), strings.Repeat("x", 40), strings.Repeat("x", 41),
		strings.Repeat("x", 40) + "...", strings.Repeat("é", 40), strings.Repeat("ab\"\\\n\x00", 20000),
	}
	msgInts = []int{
		0, 1, -1, 2, 7, 9, 10, 255, 256, MaxGraphBytes, MaxPlanBytes, MaxStepsBytes, MaxStepsDepth,
		MaxStepsScalars, MaxStepsPerPkg, MaxStepLineSize, packageLimit, edgeLimit, maxToolchains,
		maxProbes, maxProbeArgs - 1, maxRootsPer, maxPolicyBytes,
		math.MaxInt32, math.MinInt32, math.MaxInt, math.MinInt,
	}
	msgInt64s = []int64{0, 1, -1, maxPolicyBytes, MaxPlanBytes, math.MaxInt32 + 1, math.MaxInt64, math.MinInt64}
	msgLists  = [][]string{
		nil, {}, {""}, {"", ""}, OSes, {"linux"}, {"a b", "c"}, {`"q"`, "\n", "\x00"}, {"%v", "[x]"},
		{"\xff", "日本"}, append(append([]string(nil), OSes...), "plan9"),
	}
)

// msgCauses are the errors the %v and %w builders are checked with,
// including the nil error fmt writes as "<nil>" for %v.
func msgCauses() []error {
	return []error{
		errors.New(""), errors.New(`cause "with" quotes`), errors.New("two\nlines \xff"),
		errors.New("50%d %w"), fmt.Errorf("deep: %w", fs.ErrNotExist), io.ErrUnexpectedEOF,
		&os.PathError{Op: "lstat", Path: "/no\nwhere", Err: fs.ErrNotExist},
		&Refusal{Reason: "host-unknown"},
		errors.Join(errors.New("a"), errors.New("b")), nil,
	}
}

// TestMessagesMatchTheFmtOutput: every builder and constant writes byte for
// byte what the fmt call it replaced wrote.  The expected values come from
// those very calls, copied from the code before the change, with the same
// constants in the same places (fmt is fine in tests: the ratchet counts
// only non-test files).
func TestMessagesMatchTheFmtOutput(t *testing.T) {
	n := 0
	check := func(got, want string) {
		t.Helper()
		n++
		if got != want {
			t.Errorf("got  %q\nwant %q", got, want)
		}
	}
	causes := msgCauses()

	// The sentences with no value at all.
	check(errors.New(msgTrailingData).Error(), fmt.Errorf("unexpected data after the JSON value").Error())
	check(errors.New(msgLookupNeedsStores).Error(), fmt.Errorf("legacy plan: lookup needs a manifest store and a pass ledger").Error())
	check(errors.New(msgOneScope).Error(), fmt.Errorf("legacy plan: the manifest store and the pass ledger must have one scope, shared or local").Error())
	check(errors.New(msgLookupNeedsClock).Error(), fmt.Errorf("legacy plan: lookup needs a clock for manifest retention").Error())
	check(errors.New(msgRefusingLedger).Error(), fmt.Errorf("legacy plan: refusing --ledger with this tree source: it cannot check that the tree is clean "+
		"(a plain folder lists no untracked files), so a prediction could describe files nobody committed; use --source git").Error())
	check(errors.New(msgLegacySrcHost).Error(), fmt.Errorf("legacy plan: source and host are required").Error())
	check(errors.New(msgProbeRootRequired).Error(), fmt.Errorf("probe: the checkout root is required").Error())
	check(errors.New(msgNullNotOK).Error(), fmt.Errorf("null is not allowed").Error())
	check(errors.New(msgNotUTF8).Error(), fmt.Errorf("steps: not valid UTF-8").Error())
	check(errors.New(msgPackagesNull).Error(), fmt.Errorf("steps: packages is null").Error())
	check(errors.New(msgWantObject).Error(), fmt.Errorf("want a JSON object").Error())
	check(errors.New(msgEmptyArgument).Error(), fmt.Errorf("empty argument").Error())
	check(errors.New(msgTracedSrcHost).Error(), fmt.Errorf("traced key: source and host are required").Error())

	// The sentences with only constants and numbers, at the values the
	// call sites pass.
	check(errExceedsLimit(msgGraph, MaxGraphBytes).Error(), fmt.Errorf("graph exceeds the %d byte limit", MaxGraphBytes).Error())
	check(errExceedsLimit(msgStepsColon, MaxStepsBytes).Error(), fmt.Errorf("steps: exceeds the %d byte limit", MaxStepsBytes).Error())
	check(errMoreEdges(edgeLimit).Error(), fmt.Errorf("more than %d edges (deps and dev_deps)", edgeLimit).Error())
	check(errNestedDeeper(MaxStepsDepth).Error(), fmt.Errorf("nested deeper than %d levels", MaxStepsDepth).Error())
	check(errMoreValues(MaxStepsScalars).Error(), fmt.Errorf("more than %d values", MaxStepsScalars).Error())
	check(errTooManyToolchains(maxToolchains).Error(), fmt.Errorf("toolchains: more than %d entries", maxToolchains).Error())
	check(errMoreProbes(maxProbes).Error(), fmt.Errorf("more than %d probes", maxProbes).Error())
	check(errNoFilesInTree(BuildToolPath).Error(), fmt.Errorf("%s: no files in the source tree", BuildToolPath).Error())
	check(errUnsupportedArch("riscv64").Error(), fmt.Errorf("unsupported architecture %q", "riscv64").Error())

	// %v of a []string, as checkPackage and DecodeSteps pass OSes.
	check(errMustNameExactly(OSes).Error(), fmt.Errorf("build_files and deps must name exactly %v", OSes).Error())
	check(errMustNameExactly(OSes).Error(), "build_files and deps must name exactly [linux darwin windows]")
	for _, l := range msgLists {
		check(listText(l), fmt.Sprintf("%v", l))
		check(errMustNameExactly(l).Error(), fmt.Errorf("build_files and deps must name exactly %v", l).Error())
		for _, s := range msgTexts {
			check(errStepsOS(s, l).Error(), fmt.Errorf("steps: os %q is not one of %v", s, l).Error())
		}
	}

	for _, s := range msgTexts {
		u := s + "/v"
		w := "w" + s

		// shared.
		check(errNoPackageAt(s).Error(), fmt.Errorf("traced key: no package at %q", s).Error())
		check(errNotRegular(msgGraph, s).Error(), fmt.Errorf("graph %s: not a regular file", s).Error())
		check(errNotRegular(msgPlan, s).Error(), fmt.Errorf("plan %s: not a regular file", s).Error())
		check(errNotRegular(msgSteps, s).Error(), fmt.Errorf("steps %s: not a regular file", s).Error())
		check(errExceedsLimit(msgPlan+msgSpace+s, MaxPlanBytes).Error(), fmt.Errorf("plan %s exceeds the %d byte limit", s, MaxPlanBytes).Error())
		check(errSchema(msgGraph, s, GraphSchema).Error(), fmt.Errorf("graph: schema %q, want %q", s, GraphSchema).Error())
		check(errSchema(msgPlan, s, PlanSchema).Error(), fmt.Errorf("plan: schema %q, want %q", s, PlanSchema).Error())
		check(errSchema(msgSteps, s, StepsSchema).Error(), fmt.Errorf("steps: schema %q, want %q", s, StepsSchema).Error())
		check(errSchema(msgSteps, s, u).Error(), fmt.Errorf("steps: schema %q, want %q", s, u).Error())
		check(errUnknownOS(msgLegacyPlanP, s, msgWantOSes).Error(), fmt.Errorf("legacy plan: unknown os %q (want linux, darwin or windows)", s).Error())
		check(errUnknownArch(msgLegacyPlanP, s).Error(), fmt.Errorf("legacy plan: unknown arch %q", s).Error())
		check(errUnknownOS(msgTracedKeyP, s, "").Error(), fmt.Errorf("traced key: unknown os %q", s).Error())
		check(errUnknownArch(msgTracedKeyP, s).Error(), fmt.Errorf("traced key: unknown arch %q", s).Error())
		check(errUnsupportedArch(s).Error(), fmt.Errorf("unsupported architecture %q", s).Error())

		// env.go and traced.go's scrubbed env.
		check(errEnvReservedName(msgEnvP, s).Error(), fmt.Errorf("env: name %q contains ':', which is reserved for Kiln", s).Error())
		check(errEnvInvalidName(s).Error(), fmt.Errorf("env: invalid name %q", s).Error())
		check(errEnvSecretLike(s).Error(), fmt.Errorf("env: %q is secret-like and may not be keyed", s).Error())
		check(errEnvLooksSecret(s).Error(), fmt.Errorf("env: variable %q is set, matches env.json and looks like a secret; unset it or narrow env.json", s).Error())
		check(errEnvValueNotUTF8(msgEnvP, s).Error(), fmt.Errorf("env: variable %q holds a value that is not valid UTF-8", s).Error())
		check(errEnvLooksCredential(s).Error(), fmt.Errorf("env: variable %q holds a value that looks like a credential; unset it or narrow env.json", s).Error())
		check(errEnvReservedName(msgScrubbedP, s).Error(), fmt.Errorf("scrubbed env: name %q contains ':', which is reserved for Kiln", s).Error())
		check(errEnvValueNotUTF8(msgScrubbedP, s).Error(), fmt.Errorf("scrubbed env: variable %q holds a value that is not valid UTF-8", s).Error())

		// graph.go.
		check(errNotSortedByName(s).Error(), fmt.Errorf("packages not strictly sorted by name at %q", s).Error())
		check(errShareRelPath(s, u, w).Error(), fmt.Errorf("packages %q and %q share rel_path %q", s, u, w).Error())
		check(errBadLanguage(s).Error(), fmt.Errorf("package %q: bad language", s).Error())
		check(errInvalidName(s).Error(), fmt.Errorf("invalid name %q", s).Error())
		check(errBuildFilesNoEntry(s).Error(), fmt.Errorf("build_files has no %q entry", s).Error())
		check(errDepsNoEntry(s).Error(), fmt.Errorf("deps has no %q entry", s).Error())
		check(errExtraToolchain(s).Error(), fmt.Errorf("extra_toolchains: invalid entry %q", s).Error())
		check(errInvalidFileName(s).Error(), fmt.Errorf("invalid file name %q", s).Error())
		check(errNotSortedAt(s, u).Error(), fmt.Errorf("%s not strictly sorted at %q", s, u).Error())
		check(errNamesUnknown(s, u).Error(), fmt.Errorf("%s names unknown package %q", s, u).Error())

		// hostroots.go.
		check(errRootsNotSorted(s).Error(), fmt.Errorf("host-roots: roots not strictly sorted by path at %q", s).Error())
		check(errTooBroad(s).Error(), fmt.Errorf("host-roots: %q is too broad to be a root", s).Error())
		for _, kind := range []string{RootImage, RootEphemeral, w} {
			check(errKindRootNamesTool(kind, s).Error(), fmt.Errorf("host-roots: %s root %q may not name a tool, ecosystem or fetchers", kind, s).Error())
		}
		check(errToolRootEcosystem(s).Error(), fmt.Errorf("host-roots: tool root %q may not name an ecosystem or fetchers", s).Error())
		check(errToolRootUnpinned(s, u).Error(), fmt.Errorf("host-roots: tool root %q names %q, which toolchains.json does not pin", s, u).Error())
		check(errStateRootTool(s).Error(), fmt.Errorf("host-roots: state root %q may not name a tool", s).Error())
		check(errStateRootEcosystem(s).Error(), fmt.Errorf("host-roots: state root %q needs an ecosystem", s).Error())
		check(errRootUnknownKind(s, u).Error(), fmt.Errorf("host-roots: root %q has unknown kind %q", s, u).Error())
		check(errEphemeralLiteral(s).Error(), fmt.Errorf("host-roots: ephemeral %q needs at least two literal segments before its first wildcard", s).Error())
		check(errPathNotCovered(s, u).Error(), fmt.Errorf("host-roots: toolchains.json puts %q on the PATH of %q but no tool root of that tool covers it", s, u).Error())

		// jsonexact.go.
		check(errDuplicateKey(s).Error(), fmt.Errorf("duplicate key %q", s).Error())
		check(errNotFieldName(s).Error(), fmt.Errorf("key %q is not a field name (names are case-exact)", s).Error())

		// lookup.go and plan.go.
		check(errLookupRoot(s).Error(), fmt.Errorf("legacy plan: lookup root %q must be an absolute path", s).Error())
		check(errTreeNotClean(len(s), s).Error(), fmt.Errorf("tree is not clean: %d untracked file(s), e.g. %s (run legacy-plan before any BUILD)", len(s), s).Error())
		check(errNoReplace(s).Error(), fmt.Errorf("%s: refusing to replace a symlink or non-regular file", s).Error())

		// steps.go.
		check(errStepsNotSorted(s).Error(), fmt.Errorf("steps: packages are not sorted and unique at %q", s).Error())
		check(errStepsNull(s).Error(), fmt.Errorf("steps: package %q: steps is null", s).Error())

		// tool.go.
		check(errReplaceBackslash(s).Error(), fmt.Errorf("go.mod replace target %q contains a backslash", s).Error())
		check(errUseBackslash(s).Error(), fmt.Errorf("go.work use target %q contains a backslash", s).Error())
		check(errTargetLeaves(s, u).Error(), fmt.Errorf("%s: target %q leaves the repository or names its root", s, u).Error())
		check(errTargetLeaves(msgGoWork, u).Error(), fmt.Errorf("%s: target %q leaves the repository or names its root", "go.work", u).Error())
		check(errNotInTree(s).Error(), fmt.Errorf("%s: not in the source tree", s).Error())
		check(errNoFilesInTree(s).Error(), fmt.Errorf("%s: no files in the source tree", s).Error())

		// toolchains.go.
		check(errInvalidPath(s).Error(), fmt.Errorf("invalid path %q", s).Error())
		check(errPathSays(s, msgListSeparator).Error(), fmt.Errorf("path %q contains a path-list separator", s).Error())
		check(errPathSays(s, msgAbsOrHome).Error(), fmt.Errorf("path %q must be absolute or begin with $HOME", s).Error())
		check(errPathSays(s, msgVarOrWildcard).Error(), fmt.Errorf("path %q has a variable or wildcard where none is allowed", s).Error())
		check(errPathSays(s, msgIsNotClean).Error(), fmt.Errorf("path %q is not clean", s).Error())
		check(errPathSegment(s, u).Error(), fmt.Errorf("path %q has a %q segment", s, u).Error())
		check(errMoreThanOneArg(s).Error(), fmt.Errorf("more than one argument after %q", s).Error())
		check(errNotVersionQuery(s).Error(), fmt.Errorf("argument %q is not an allowed version query", s).Error())
		check(errToolchainsBadName(s).Error(), fmt.Errorf("toolchains: invalid name %q", s).Error())
		check(errPinnedTwice(s, u, w).Error(), fmt.Errorf("toolchains: tool %q is pinned to %q and to %q", s, u, w).Error())
		check(errTwoRootLists(s).Error(), fmt.Errorf("toolchains: tool %q has two different root lists", s).Error())
		check(errNotAnOS(s).Error(), fmt.Errorf("os %q is not linux, darwin or windows", s).Error())
		check(errPinsBadTool(s).Error(), fmt.Errorf("pins: invalid tool name %q", s).Error())
		check(errPinNotExact(s, u).Error(), fmt.Errorf("pins[%s]: %q is neither %q nor an exact version", s, u, ImagePin).Error())
		check(errProbeNotPinned(s).Error(), fmt.Errorf("probe of %q: not one of this entry's pins", s).Error())
		check(errRootsNotPinned(s).Error(), fmt.Errorf("roots: %q is not one of this entry's pins", s).Error())
		check(errRootsTwice(s, u).Error(), fmt.Errorf("roots[%s]: %q is listed twice", s, u).Error())

		// traced.go.
		check(errExecutorFlag(s, msgNotNameToken).Error(), fmt.Errorf("executor flag %q is not a -name[=value] token", s).Error())
		check(errExecutorFlag(s, msgEmptyOrTwice).Error(), fmt.Errorf("executor flag %q is empty or given twice", s).Error())
		check(errCheckoutRoot(s).Error(), fmt.Errorf("traced key: checkout root %q must be an absolute path", s).Error())
		check(errGraphNamesMissing(s, u).Error(), fmt.Errorf("traced key: graph package %s names %s, which is not in the tree (stale graph?)", s, u).Error())

		for _, v := range msgInts {
			check(errBoundarySchemaVersion(BoundaryPath, v).Error(), fmt.Errorf("%s: schema_version %d, want 1", BoundaryPath, v).Error())
			check(errBoundarySchemaVersion(s, v).Error(), fmt.Errorf("%s: schema_version %d, want 1", s, v).Error())
			check(errTreeNotClean(v, s).Error(), fmt.Errorf("tree is not clean: %d untracked file(s), e.g. %s (run legacy-plan before any BUILD)", v, s).Error())
			check(errTooManySteps(s, v, MaxStepsPerPkg).Error(), fmt.Errorf("steps: package %q: %d steps, limit %d", s, v, MaxStepsPerPkg).Error())
			check(errStepSays(s, v, msgIsEmpty).Error(), fmt.Errorf("steps: package %q: step %d is empty", s, v).Error())
			check(errStepSays(s, v, msgContainsFFFD).Error(), fmt.Errorf("steps: package %q: step %d contains U+FFFD", s, v).Error())
			check(errStepSays(s, v, msgContainsNUL).Error(), fmt.Errorf("steps: package %q: step %d contains NUL", s, v).Error())
			check(errStepTooLong(s, v, v^1, MaxStepLineSize).Error(), fmt.Errorf("steps: package %q: step %d is %d bytes, limit %d", s, v, v^1, MaxStepLineSize).Error())
			check(errProbeShape(s, v).Error(), fmt.Errorf("probe %q must be a binary name plus at most %d arguments", s, v).Error())
			check(errRootsCount(s, v).Error(), fmt.Errorf("roots[%s]: want 1 to %d directories", s, v).Error())
		}
		for _, v := range msgInt64s {
			check(errExceedsLimit(s, v).Error(), fmt.Errorf("%s exceeds the %d byte limit", s, v).Error())
		}

		for _, c := range causes {
			// The one %v of an error: DecodeSteps' bad package path.
			check(errStepsPackagePath(s, c).Error(), fmt.Errorf("steps: package %q: %v", s, c).Error())
			check(withCause(s, c).Error(), fmt.Errorf("%s: %v", s, c).Error())
			if c == nil {
				// Every %w site has checked its error is not nil; the nil
				// case is TestWrappedUnwrapsLikeFmt's.
				continue
			}
			check(wrap(s, c).Error(), fmt.Errorf("%s: %w", s, c).Error())
			check(errPackage(s, c).Error(), fmt.Errorf("package %s: %w", s, c).Error())
			check(errBoundaryField(BoundaryPath, s, msgAppliesTo, c).Error(), fmt.Errorf("%s: boundary %q applies_to: %w", BoundaryPath, s, c).Error())
			check(errBoundaryField(BoundaryPath, s, msgRootWord, c).Error(), fmt.Errorf("%s: boundary %q root: %w", BoundaryPath, s, c).Error())
			check(errBoundaryField(BoundaryPath, s, msgInputWord, c).Error(), fmt.Errorf("%s: boundary %q input: %w", BoundaryPath, s, c).Error())
			check(errPackageQ(s, c).Error(), fmt.Errorf("package %q: %w", s, c).Error())
			check(errPackageRelPath(s, c).Error(), fmt.Errorf("package %q: rel_path: %w", s, c).Error())
			check(errBuildFilesIdx(s, c).Error(), fmt.Errorf("build_files[%s]: %w", s, c).Error())
			check(wrap(msgHostRootsP+s, c).Error(), fmt.Errorf("host-roots: %s: %w", s, c).Error())
			check(errToolchainsEntry(s, c).Error(), fmt.Errorf("toolchains: %s: %w", s, c).Error())
			check(wrap(pinsIdx(s), c).Error(), fmt.Errorf("pins[%s]: %w", s, c).Error())
			check(errProbeOf(s, c).Error(), fmt.Errorf("probe of %q: %w", s, c).Error())
			check(wrap(rootsIdx(s), c).Error(), fmt.Errorf("roots[%s]: %w", s, c).Error())
			for _, v := range msgInts {
				check(errPackageIndex(v, c).Error(), fmt.Errorf("package %d: %w", v, c).Error())
			}
		}
	}

	// The %w sites whose prefix is a constant.
	for _, c := range causes {
		if c == nil {
			continue
		}
		check(wrap(BoundaryPath, c).Error(), fmt.Errorf("%s: %w", BoundaryPath, c).Error())
		check(wrap(msgEnv, c).Error(), fmt.Errorf("env: %w", c).Error())
		check(wrap(msgGraph, c).Error(), fmt.Errorf("graph: %w", c).Error())
		check(wrap(msgRepoInputs, c).Error(), fmt.Errorf("repo_inputs: %w", c).Error())
		check(wrap(msgRepoInputGlobs, c).Error(), fmt.Errorf("repo_input_globs: %w", c).Error())
		check(wrap(msgHostRoots, c).Error(), fmt.Errorf("host-roots: %w", c).Error())
		check(wrap(msgFetcher, c).Error(), fmt.Errorf("host-roots: fetcher: %w", c).Error())
		for _, what := range []string{"ephemeral", "absent-ok"} {
			check(wrap(msgHostRootsP+what, c).Error(), fmt.Errorf("host-roots: %s: %w", what, c).Error())
		}
		check(wrap(msgPlan, c).Error(), fmt.Errorf("plan: %w", c).Error())
		check(wrap(PinnedPath, c).Error(), fmt.Errorf("%s: %w", PinnedPath, c).Error())
		check(wrap(NeverPath, c).Error(), fmt.Errorf("%s: %w", NeverPath, c).Error())
		check(wrap(ToolchainsPath, c).Error(), fmt.Errorf("%s: %w", ToolchainsPath, c).Error())
		check(wrap(EnvPath, c).Error(), fmt.Errorf("%s: %w", EnvPath, c).Error())
		check(wrap(HostRootsPath, c).Error(), fmt.Errorf("%s: %w", HostRootsPath, c).Error())
		check(wrap(msgProbe, c).Error(), fmt.Errorf("probe: %w", c).Error())
		check(wrap(msgProbeRemoving, c).Error(), fmt.Errorf("probe: removing its working directory: %w", c).Error())
		check(wrap(msgSteps, c).Error(), fmt.Errorf("steps: %w", c).Error())
		check(wrap(msgGoWork, c).Error(), fmt.Errorf("go.work: %w", c).Error())
		check(wrap(msgToolchains, c).Error(), fmt.Errorf("toolchains: %w", c).Error())
		check(wrap(msgPins, c).Error(), fmt.Errorf("pins: %w", c).Error())
		check(wrap(msgRoots, c).Error(), fmt.Errorf("roots: %w", c).Error())
	}

	for _, v := range msgInts {
		check(errExceedsLimit(msgGraph, int64(v)).Error(), fmt.Errorf("graph exceeds the %d byte limit", v).Error())
		check(errExceedsLimit(msgStepsColon, int64(v)).Error(), fmt.Errorf("steps: exceeds the %d byte limit", v).Error())
		check(errMoreEdges(v).Error(), fmt.Errorf("more than %d edges (deps and dev_deps)", v).Error())
		check(errNestedDeeper(v).Error(), fmt.Errorf("nested deeper than %d levels", v).Error())
		check(errMoreValues(v).Error(), fmt.Errorf("more than %d values", v).Error())
		check(errTooManyToolchains(v).Error(), fmt.Errorf("toolchains: more than %d entries", v).Error())
		check(errMoreProbes(v).Error(), fmt.Errorf("more than %d probes", v).Error())
		for _, w := range msgInts {
			check(errPackagesExceed(v, w).Error(), fmt.Errorf("%d packages exceed the limit of %d", v, w).Error())
			check(errStepsPackages(v, w).Error(), fmt.Errorf("steps: %d packages, limit %d", v, w).Error())
		}
	}
	t.Logf("%d byte checks", n)
}

// TestWrappedUnwrapsLikeFmt: each %w builder unwraps to exactly the error
// fmt's %w named, so errors.Unwrap, errors.Is and errors.As agree with the
// fmt error; the %v builder, like fmt's, unwraps to nothing.
func TestWrappedUnwrapsLikeFmt(t *testing.T) {
	var syntax *json.SyntaxError
	if err := json.Unmarshal([]byte("{"), new(any)); !errors.As(err, &syntax) {
		t.Fatalf("no *json.SyntaxError to wrap: %v", err)
	}
	inner := fmt.Errorf("deep: %w", fs.ErrNotExist)
	pathErr := &os.PathError{Op: "open", Path: "/x", Err: fs.ErrPermission}
	refusal := &Refusal{Reason: "host-unknown"}
	for _, cause := range []error{inner, syntax, io.ErrUnexpectedEOF, pathErr, refusal} {
		for _, c := range []struct {
			got, old error
		}{
			{wrap("name", cause), fmt.Errorf("%s: %w", "name", cause)},
			{wrap(msgGraph, cause), fmt.Errorf("graph: %w", cause)},
			{wrap(msgHostRoots, cause), fmt.Errorf("host-roots: %w", cause)},
			{wrap(EnvPath, cause), fmt.Errorf("%s: %w", EnvPath, cause)},
			{wrap(msgProbeRemoving, cause), fmt.Errorf("probe: removing its working directory: %w", cause)},
			{errPackage("p", cause), fmt.Errorf("package %s: %w", "p", cause)},
			{errPackageIndex(3, cause), fmt.Errorf("package %d: %w", 3, cause)},
			{errPackageQ("p", cause), fmt.Errorf("package %q: %w", "p", cause)},
			{errPackageRelPath("p", cause), fmt.Errorf("package %q: rel_path: %w", "p", cause)},
			{errBoundaryField(BoundaryPath, "b", msgRootWord, cause), fmt.Errorf("%s: boundary %q root: %w", BoundaryPath, "b", cause)},
			{errBuildFilesIdx("linux", cause), fmt.Errorf("build_files[%s]: %w", "linux", cause)},
			{errToolchainsEntry("go", cause), fmt.Errorf("toolchains: %s: %w", "go", cause)},
			{errProbeOf("go", cause), fmt.Errorf("probe of %q: %w", "go", cause)},
			{wrap(pinsIdx("go"), cause), fmt.Errorf("pins[%s]: %w", "go", cause)},
			{wrap(rootsIdx("go"), cause), fmt.Errorf("roots[%s]: %w", "go", cause)},
			// Nested, as traced.go's packageDigest wraps planner.go's errors.
			{errPackage("p", wrap("f", cause)), fmt.Errorf("package %s: %w", "p", fmt.Errorf("%s: %w", "f", cause))},
			// The %v builders.
			{withCause("what", cause), fmt.Errorf("%s: %v", "what", cause)},
			{errStepsPackagePath("p", cause), fmt.Errorf("steps: package %q: %v", "p", cause)},
		} {
			if c.got.Error() != c.old.Error() {
				t.Errorf("text %q, fmt's %q", c.got, c.old)
			}
			gu, ou := errors.Unwrap(c.got), errors.Unwrap(c.old)
			if (gu == nil) != (ou == nil) || gu != nil && gu.Error() != ou.Error() {
				t.Errorf("%q unwraps to %v, fmt's to %v", c.got, gu, ou)
			}
			if _, many := c.old.(interface{ Unwrap() []error }); many {
				t.Errorf("%q: fmt built a multi-%%w error, which this package never mirrors", c.old)
			}
			for _, target := range []error{fs.ErrNotExist, fs.ErrPermission, io.ErrUnexpectedEOF, cause, inner} {
				if errors.Is(c.got, target) != errors.Is(c.old, target) {
					t.Errorf("%q: errors.Is(%v) = %v, fmt's %v", c.got, target, errors.Is(c.got, target), errors.Is(c.old, target))
				}
			}
			var g, o *json.SyntaxError
			if errors.As(c.got, &g) != errors.As(c.old, &o) || g != o {
				t.Errorf("%q: errors.As(*json.SyntaxError) differs from fmt's", c.got)
			}
			var gp, op *os.PathError
			if errors.As(c.got, &gp) != errors.As(c.old, &op) || gp != op {
				t.Errorf("%q: errors.As(*os.PathError) differs from fmt's", c.got)
			}
			// IsRefusal is how internal/record and lookup tell a refusal from
			// a failure: it must see through exactly what fmt's did.
			gr, gok := IsRefusal(c.got)
			or, ook := IsRefusal(c.old)
			if gok != ook || gr != or {
				t.Errorf("%q: IsRefusal = %v, fmt's %v", c.got, gok, ook)
			}
		}
	}
	// A wrap unwraps to the very error it was given, not a copy.
	if errors.Unwrap(wrap("x", inner)) != inner {
		t.Error("wrap does not unwrap to its cause")
	}
	// withCause is %v: nothing to unwrap, so the cause is unreachable.
	if errors.Unwrap(withCause("x", inner)) != nil || errors.Is(withCause("x", inner), fs.ErrNotExist) {
		t.Error("withCause must not unwrap, as fmt's percent-v did not")
	}
	// A nil %w (no call site passes one) is fmt's text and unwraps to nil,
	// rather than a panic.
	var none error
	got, old := wrap("x", none), fmt.Errorf("x: %w", none)
	if got.Error() != old.Error() || errors.Unwrap(got) != nil || errors.Unwrap(old) != nil {
		t.Errorf("nil %%w: %q unwraps to %v; fmt's %q to %v", got, errors.Unwrap(got), old, errors.Unwrap(old))
	}
}

// TestWrappedCauseReachableEndToEnd: through the package's real entry
// points, a %w cause is still reachable and the one %v cause still is not,
// and each text is what fmt wrote.
func TestWrappedCauseReachableEndToEnd(t *testing.T) {
	// readSmall's "%s: %w": a missing policy file still answers
	// errors.Is(fs.ErrNotExist).
	src := source.NewFolder(t.TempDir())
	_, err := readSmall(src, EnvPath, maxPolicyBytes)
	if err == nil {
		t.Fatal("readSmall of a missing file succeeded")
	}
	if !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("readSmall: %q no longer reaches fs.ErrNotExist", err)
	}
	if cause := errors.Unwrap(err); cause == nil || err.Error() != fmt.Errorf("%s: %w", EnvPath, cause).Error() {
		t.Errorf("readSmall: %q is not fmt's text over its cause %v", err, cause)
	}

	// DecodeSteps' "steps: %w" over the token check: the decoder's
	// io.ErrUnexpectedEOF is still reachable with errors.Is.
	_, err = DecodeSteps([]byte(`{"schema": `))
	if err == nil || err.Error() != "steps: unexpected EOF" {
		t.Fatalf("DecodeSteps of truncated JSON: %v", err)
	}
	if !errors.Is(err, io.ErrUnexpectedEOF) {
		t.Errorf("DecodeSteps: %q no longer reaches io.ErrUnexpectedEOF", err)
	}

	// ParseToolchains' "toolchains: %s: %w" over "os %q ...": the chain
	// holds, and the inner text is fmt's.
	_, err = ParseToolchains([]byte(`{"go": {"os": ["plan9"]}}`))
	if err == nil {
		t.Fatal("ParseToolchains accepted os plan9")
	}
	if err.Error() != `toolchains: go: os "plan9" is not linux, darwin or windows` {
		t.Errorf("ParseToolchains: %q", err)
	}
	if inner := errors.Unwrap(err); inner == nil || err.Error() != fmt.Errorf("toolchains: %s: %w", "go", inner).Error() {
		t.Errorf("ParseToolchains: %q does not wrap its entry error as fmt did", err)
	}

	// DecodeSteps' one %v: a bad package path is text, not a chain.
	doc := `{"schema":"` + StepsSchema + `","os":"linux","packages":[{"package":"../x","steps":["a"]}]}`
	_, err = DecodeSteps([]byte(doc))
	if err == nil || !strings.HasPrefix(err.Error(), `steps: package "../x": `) {
		t.Fatalf("DecodeSteps of a bad package path: %v", err)
	}
	if errors.Unwrap(err) != nil {
		t.Errorf("DecodeSteps' %%v error %q became unwrappable", err)
	}

	// A file a caller cannot read: the *os.PathError the folder source
	// returned is still the one errors.As finds.
	dir := t.TempDir()
	if err := os.WriteFile(filepath.Join(dir, "x"), nil, 0o600); err != nil {
		t.Fatal(err)
	}
	_, err = readSmall(source.NewFolder(dir), "x/y", maxPolicyBytes)
	if err == nil {
		t.Fatal("readSmall through a file succeeded")
	}
	var pe *os.PathError
	_, oerr := source.NewFolder(dir).Open("x/y")
	if errors.As(oerr, &pe) {
		var gotPE *os.PathError
		if !errors.As(err, &gotPE) {
			t.Errorf("readSmall: %q lost the *os.PathError", err)
		}
	}
	if err.Error() != fmt.Errorf("%s: %w", "x/y", oerr).Error() {
		t.Errorf("readSmall: %q, fmt would say %q", err, fmt.Errorf("%s: %w", "x/y", oerr))
	}
}
