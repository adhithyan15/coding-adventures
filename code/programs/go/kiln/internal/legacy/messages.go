package legacy

// messages.go -- every sentence the legacy planner writes, in one place.
//
// KILN18 §3.5.1 keeps kiln off the fmt package (issue #21842): its verbs
// read values through reflection, which is more authority than a message
// needs.  The words live here as constants, and small builders join them
// to the values with strconv and +.  Each builder takes exactly the types
// its call site passed to fmt, so the compiler checks that a value is
// written the way its old verb wrote it:
//
//	verb       value            replacement
//	----       -----            -----------
//	%d         int              strconv.Itoa                     (intText)
//	%d         int64            strconv.FormatInt(v, 10)         (int64Text)
//	%q         string           strconv.Quote                    (quote)
//	%s         string           the string
//	%v         []string         "[" + strings.Join(xs, " ") + "]" (listText)
//	%v         error            err.Error(), "<nil>" for nil     (withCause)
//	%w         error            wrapped (below)                  (wrap)
//
// Four of those deserve a word.
//
//   - %q of a string is strconv.Quote exactly: fmt's %q calls it when
//     neither the # nor the + flag is set, and this package never set
//     either.  Almost every quoted value went through short() first; the
//     builders do not rely on that, they quote whatever they are given.
//   - %d of an untyped constant (MaxGraphBytes, MaxStepsDepth, packageLimit
//     and the rest) is %d of an int: that is the type Go gives an untyped
//     constant passed to a ...any parameter.  readSmall's limit is an
//     int64, so policy.go's byte limit goes through int64Text.
//   - %v of OSes, a []string, is fmt's slice form: the elements as %v
//     writes a string (the bytes, unquoted), one space between them, in
//     square brackets; "[]" for an empty or nil slice.  Two messages use it
//     (checkPackage's "must name exactly" and ParseSteps' "is not one of").
//   - %v of an error is NOT %w.  fmt.Errorf("x: %v", err) returns a plain
//     error holding err's text, and errors.Unwrap of it is nil.  withCause
//     keeps that: it returns errors.New, so nothing that used to be
//     unreachable through errors.Is becomes reachable now.  fmt writes a
//     nil error as "<nil>", and so does causeText.  Only ParseSteps' bad
//     package path uses %v of an error, and it has checked the error is
//     not nil.
//
// # Where these texts go
//
// Every fmt call this file replaces was fmt.Errorf: the package never
// called Sprintf, Sprint or Fprintf.  So nothing here builds a planned
// build step, an argv, an environment entry, a path, a cache key or a
// digest input.  The keys are built elsewhere, without fmt: the
// `kiln:executor-args` value is strconv.Quote'd tokens joined by spaces
// (CanonicalExecutorArgs), and the digests come from internal/key.
//
// Two flows still make the exact bytes matter beyond a person reading
// them, and both are why every builder is checked byte for byte:
//
//   - An error of CurrentDigests (traced.go's "package %s: %w" and
//     "%s: %w" among them) is written, through short(), into the plan's
//     JSON as ManifestTry.Error (lookup.go).  The plan is an artifact other
//     tools read and compare.
//   - The %w chains decide things: IsRefusal (here, in internal/record and
//     internal/recmerge) finds a *Refusal with errors.As, and a caller that
//     asks errors.Is(err, fs.ErrNotExist) must still get its answer.  So
//     every %w site still wraps, and the one %v site still does not.
//
// TestMessagesMatchTheFmtOutput keeps every old fmt call and checks it
// against its builder.  Keeping the sentences here is also where a
// translation would start.

import (
	"errors"
	"strconv"
	"strings"
)

// wrapped is what fmt.Errorf builds for a format with exactly one %w: the
// whole text, fixed when the error is made, and the one error it unwraps
// to, so errors.Is and errors.As still reach the cause.  No message in this
// package wraps two errors (fmt's Unwrap() []error shape), so there is no
// type for that.
type wrapped struct {
	msg string
	err error
}

func (e *wrapped) Error() string { return e.msg }
func (e *wrapped) Unwrap() error { return e.err }

// wrap is fmt.Errorf(prefix + ": %w", err).  Every caller has checked that
// err is not nil; if one had not, the text is fmt's "%!w(<nil>)" and the
// error unwraps to nil, as fmt's does, rather than a panic.
func wrap(prefix string, err error) error {
	text := msgBadWrapNil
	if err != nil {
		text = err.Error()
	}
	return &wrapped{msg: prefix + msgSep + text, err: err}
}

// withCause is fmt.Errorf(prefix + ": %v", err): the same text as wrap, but
// a plain error that does not unwrap (see the note on %v at the top).
func withCause(prefix string, err error) error {
	return errors.New(prefix + msgSep + causeText(err))
}

// causeText is %v of an error: its text, or "<nil>" for a nil one.
func causeText(err error) string {
	if err == nil {
		return msgNil
	}
	return err.Error()
}

func intText(v int) string     { return strconv.Itoa(v) }
func int64Text(v int64) string { return strconv.FormatInt(v, 10) }
func quote(s string) string    { return strconv.Quote(s) }

// listText is %v of a []string: "[a b c]".
func listText(xs []string) string {
	return msgOpenBracket + strings.Join(xs, msgSpace) + msgCloseBracket
}

// sayQ is the commonest shape: words, one quoted value, more words.
func sayQ(head, v, tail string) error { return errors.New(head + quote(v) + tail) }

// The words.
const (
	msgSep          = ": "
	msgSpace        = " "
	msgNil          = "<nil>"
	msgBadWrapNil   = "%!w(<nil>)"
	msgOpenBracket  = "["
	msgCloseBracket = "]"

	// Shared heads.
	msgPackageSp   = "package "
	msgEnvP        = "env: "
	msgScrubbedP   = "scrubbed env: "
	msgHostRootsP  = "host-roots: "
	msgHostRoots   = "host-roots"
	msgLegacyPlanP = "legacy plan: "
	msgTracedKeyP  = "traced key: "
	msgStepsP      = "steps: "
	msgSteps       = "steps"
	msgGraph       = "graph"
	msgPlan        = "plan"
	msgProbe       = "probe"
	msgEnv         = "env"
	msgToolchains  = "toolchains"
	msgToolchainsP = "toolchains: "
	msgPins        = "pins"
	msgRoots       = "roots"

	// boundary.go
	msgSchemaVersion = ": schema_version "
	msgWant1         = ", want 1"
	msgBoundarySp    = ": boundary "
	msgAppliesTo     = "applies_to"
	msgRootWord      = "root"
	msgInputWord     = "input"

	// env.go and traced.go's scrubbed env
	msgNameSp        = "name "
	msgReservedColon = " contains ':', which is reserved for Kiln"
	msgInvalidName   = "invalid name "
	msgSecretLike    = " is secret-like and may not be keyed"
	msgVariableSp    = "variable "
	msgLooksSecret   = " is set, matches env.json and looks like a secret; unset it or narrow env.json"
	msgValueNotUTF8  = " holds a value that is not valid UTF-8"
	msgLooksCred     = " holds a value that looks like a credential; unset it or narrow env.json"

	// gate.go, record.go and traced.go
	msgNoPackageAt = msgTracedKeyP + "no package at "

	// graph.go, plan.go and steps.go: reading a file
	msgNotRegular   = ": not a regular file"
	msgExceedsThe   = " exceeds the "
	msgByteLimit    = " byte limit"
	msgSchemaSp     = ": schema "
	msgWantSp       = ", want "
	msgTrailingData = "unexpected data after the JSON value"

	// graph.go
	msgPackagesExceed  = " packages exceed the limit of "
	msgMoreThanSp      = "more than "
	msgEdges           = " edges (deps and dev_deps)"
	msgNotSortedByName = "packages not strictly sorted by name at "
	msgRelPath         = ": rel_path"
	msgPackagesSp      = "packages "
	msgAndSp           = " and "
	msgShareRelPath    = " share rel_path "
	msgBadLanguage     = ": bad language"
	msgMustNameExactly = "build_files and deps must name exactly "
	msgBuildFilesNo    = "build_files has no "
	msgEntrySuffix     = " entry"
	msgBuildFilesIdx   = "build_files["
	msgCloseIdx        = "]"
	msgDepsNo          = "deps has no "
	msgExtraInvalid    = "extra_toolchains: invalid entry "
	msgRepoInputs      = "repo_inputs"
	msgRepoInputGlobs  = "repo_input_globs"
	msgInvalidFileName = "invalid file name "
	msgNotSortedAt     = " not strictly sorted at "
	msgNamesUnknownPkg = " names unknown package "

	// hostroots.go
	msgRootsNotSorted   = msgHostRootsP + "roots not strictly sorted by path at "
	msgTooBroad         = " is too broad to be a root"
	msgRootSp           = " root "
	msgMayNotNameAll    = " may not name a tool, ecosystem or fetchers"
	msgToolRootSp       = msgHostRootsP + "tool root "
	msgMayNotNameEco    = " may not name an ecosystem or fetchers"
	msgNamesSp          = " names "
	msgNotPinned        = ", which toolchains.json does not pin"
	msgStateRootSp      = msgHostRootsP + "state root "
	msgMayNotNameTool   = " may not name a tool"
	msgNeedsEcosystem   = " needs an ecosystem"
	msgFetcher          = msgHostRootsP + "fetcher"
	msgRootQ            = msgHostRootsP + "root "
	msgUnknownKind      = " has unknown kind "
	msgEphemeralSp      = msgHostRootsP + "ephemeral "
	msgTwoLiteral       = " needs at least two literal segments before its first wildcard"
	msgPutsOnPath       = msgHostRootsP + "toolchains.json puts "
	msgOnThePathOf      = " on the PATH of "
	msgNoToolRootCovers = " but no tool root of that tool covers it"

	// jsonexact.go
	msgDuplicateKey = "duplicate key "
	msgKeySp        = "key "
	msgNotFieldName = " is not a field name (names are case-exact)"

	// lookup.go
	msgLookupNeedsStores = msgLegacyPlanP + "lookup needs a manifest store and a pass ledger"
	msgOneScope          = msgLegacyPlanP + "the manifest store and the pass ledger must have one scope, shared or local"
	msgLookupNeedsClock  = msgLegacyPlanP + "lookup needs a clock for manifest retention"
	msgRefusingLedger    = msgLegacyPlanP + "refusing --ledger with this tree source: it cannot check that the tree is clean " +
		"(a plain folder lists no untracked files), so a prediction could describe files nobody committed; use --source git"
	msgLookupRoot   = msgLegacyPlanP + "lookup root "
	msgMustBeAbs    = " must be an absolute path"
	msgSourceHost   = "source and host are required"
	msgUnknownOSSp  = "unknown os "
	msgUnknownArch  = "unknown arch "
	msgWantOSes     = " (want linux, darwin or windows)"
	msgUnsupArch    = "unsupported architecture "
	msgTreeNotClean = "tree is not clean: "
	msgUntrackedEg  = " untracked file(s), e.g. "
	msgRunPlanFirst = " (run legacy-plan before any BUILD)"
	msgNoReplace    = ": refusing to replace a symlink or non-regular file"

	// probe.go
	msgProbeRootRequired = "probe: the checkout root is required"
	msgProbeRemoving     = "probe: removing its working directory"

	// steps.go
	msgNestedDeeper  = "nested deeper than "
	msgLevels        = " levels"
	msgNullNotOK     = "null is not allowed"
	msgValues        = " values"
	msgStepsColon    = "steps:"
	msgNotUTF8       = msgStepsP + "not valid UTF-8"
	msgOSSp          = "os "
	msgIsNotOneOf    = " is not one of "
	msgPackagesNull  = msgStepsP + "packages is null"
	msgPackagesLimit = " packages, limit "
	msgNotSortedUniq = msgStepsP + "packages are not sorted and unique at "
	msgStepsIsNull   = ": steps is null"
	msgStepsLimit    = " steps, limit "
	msgStepSp        = ": step "
	msgIsEmpty       = " is empty"
	msgContainsFFFD  = " contains U+FFFD"
	msgIsSp          = " is "
	msgBytesLimit    = " bytes, limit "
	msgContainsNUL   = " contains NUL"

	// tool.go
	msgReplaceTarget = "go.mod replace target "
	msgUseTarget     = "go.work use target "
	msgHasBackslash  = " contains a backslash"
	msgTargetSp      = ": target "
	msgLeavesRepo    = " leaves the repository or names its root"
	msgGoWork        = "go.work"
	msgNotInTree     = ": not in the source tree"
	msgNoFilesInTree = ": no files in the source tree"

	// toolchains.go
	msgWantObject       = "want a JSON object"
	msgInvalidPath      = "invalid path "
	msgPathSp           = "path "
	msgListSeparator    = " contains a path-list separator"
	msgAbsOrHome        = " must be absolute or begin with $HOME"
	msgVarOrWildcard    = " has a variable or wildcard where none is allowed"
	msgIsNotClean       = " is not clean"
	msgHasA             = " has a "
	msgSegment          = " segment"
	msgMoreThanOneArg   = "more than one argument after "
	msgEmptyArgument    = "empty argument"
	msgArgumentSp       = "argument "
	msgNotVersionQuery  = " is not an allowed version query"
	msgEntries          = " entries"
	msgToolchainsMore   = msgToolchainsP + "more than "
	msgToolchainsBad    = msgToolchainsP + "invalid name "
	msgToolchainsTool   = msgToolchainsP + "tool "
	msgPinnedTo         = " is pinned to "
	msgAndTo            = " and to "
	msgTwoRootLists     = " has two different root lists"
	msgNotAnOS          = " is not linux, darwin or windows"
	msgPinsIdx          = "pins["
	msgRootsIdx         = "roots["
	msgPinsBadTool      = "pins: invalid tool name "
	msgIsNeither        = " is neither "
	msgNorExact         = " nor an exact version"
	msgProbes           = " probes"
	msgProbeSp          = "probe "
	msgBinaryPlus       = " must be a binary name plus at most "
	msgArguments        = " arguments"
	msgProbeOf          = "probe of "
	msgNotThisEntryPins = " is not one of this entry's pins"
	msgProbeNotPins     = ": not one of this entry's pins"
	msgRootsP           = "roots: "
	msgWant1To          = "want 1 to "
	msgDirectories      = " directories"
	msgListedTwice      = " is listed twice"

	// traced.go
	msgExecutorFlag  = "executor flag "
	msgNotNameToken  = " is not a -name[=value] token"
	msgEmptyOrTwice  = " is empty or given twice"
	msgCheckoutRoot  = msgTracedKeyP + "checkout root "
	msgGraphPackage  = msgTracedKeyP + "graph package "
	msgNotInTheTree  = ", which is not in the tree (stale graph?)"
	msgLegacySrcHost = msgLegacyPlanP + msgSourceHost
	msgTracedSrcHost = msgTracedKeyP + msgSourceHost
)

// --- shared ----------------------------------------------------------------

// errPackage is fmt.Errorf("package %s: %w", name, err): the name of a
// package (already short()) in front of its error.  gate.go, lookup.go,
// plan.go, planner.go and traced.go all say it.
func errPackage(name string, err error) error { return wrap(msgPackageSp+name, err) }

// errNoPackageAt is "traced key: no package at %q" (gate.go, record.go,
// traced.go).
func errNoPackageAt(rel string) error { return sayQ(msgNoPackageAt, rel, "") }

// errNotRegular is "<what> %s: not a regular file", for the graph, plan and
// steps files.
func errNotRegular(what, path string) error {
	return errors.New(what + msgSpace + path + msgNotRegular)
}

// errExceedsLimit is "<what> exceeds the %d byte limit": what is "graph",
// "plan <path>", "steps:" or a policy file's path.
func errExceedsLimit(what string, limit int64) error {
	return errors.New(what + msgExceedsThe + int64Text(limit) + msgByteLimit)
}

// errSchema is "<what>: schema %q, want %q".
func errSchema(what, got, want string) error {
	return errors.New(what + msgSchemaSp + quote(got) + msgWantSp + quote(want))
}

// errUnknownOS and errUnknownArch are BuildPlan's and NewTraced's option
// checks; head is "legacy plan: " or "traced key: ".
func errUnknownOS(head, os, tail string) error { return sayQ(head+msgUnknownOSSp, os, tail) }
func errUnknownArch(head, arch string) error   { return sayQ(head+msgUnknownArch, arch, "") }

// --- boundary.go -----------------------------------------------------------

func errBoundarySchemaVersion(path string, v int) error {
	return errors.New(path + msgSchemaVersion + intText(v) + msgWant1)
}

// errBoundaryField is fmt.Errorf("%s: boundary %q <field>: %w").
func errBoundaryField(path, id, field string, err error) error {
	return wrap(path+msgBoundarySp+quote(id)+msgSpace+field, err)
}

// --- env.go ----------------------------------------------------------------

func errEnvReservedName(head, n string) error { return sayQ(head+msgNameSp, n, msgReservedColon) }
func errEnvInvalidName(n string) error        { return sayQ(msgEnvP+msgInvalidName, n, "") }
func errEnvSecretLike(n string) error         { return sayQ(msgEnvP, n, msgSecretLike) }
func errEnvLooksSecret(n string) error        { return sayQ(msgEnvP+msgVariableSp, n, msgLooksSecret) }
func errEnvValueNotUTF8(head, n string) error { return sayQ(head+msgVariableSp, n, msgValueNotUTF8) }
func errEnvLooksCredential(n string) error    { return sayQ(msgEnvP+msgVariableSp, n, msgLooksCred) }

// --- graph.go --------------------------------------------------------------

func errPackagesExceed(n, limit int) error {
	return errors.New(intText(n) + msgPackagesExceed + intText(limit))
}
func errMoreEdges(limit int) error { return errors.New(msgMoreThanSp + intText(limit) + msgEdges) }

// errPackageIndex is fmt.Errorf("package %d: %w", i, err).
func errPackageIndex(i int, err error) error { return wrap(msgPackageSp+intText(i), err) }

func errNotSortedByName(n string) error { return sayQ(msgNotSortedByName, n, "") }

// errPackageQ is fmt.Errorf("package %q: %w", name, err).
func errPackageQ(name string, err error) error { return wrap(msgPackageSp+quote(name), err) }

// errPackageRelPath is fmt.Errorf("package %q: rel_path: %w", name, err).
func errPackageRelPath(name string, err error) error {
	return wrap(msgPackageSp+quote(name)+msgRelPath, err)
}

func errShareRelPath(a, b, rel string) error {
	return errors.New(msgPackagesSp + quote(a) + msgAndSp + quote(b) + msgShareRelPath + quote(rel))
}
func errBadLanguage(n string) error { return sayQ(msgPackageSp, n, msgBadLanguage) }
func errInvalidName(n string) error { return sayQ(msgInvalidName, n, "") }
func errMustNameExactly(oses []string) error {
	return errors.New(msgMustNameExactly + listText(oses))
}
func errBuildFilesNoEntry(plat string) error { return sayQ(msgBuildFilesNo, plat, msgEntrySuffix) }

// errBuildFilesIdx is fmt.Errorf("build_files[%s]: %w", plat, err).
func errBuildFilesIdx(plat string, err error) error {
	return wrap(msgBuildFilesIdx+plat+msgCloseIdx, err)
}
func errDepsNoEntry(plat string) error     { return sayQ(msgDepsNo, plat, msgEntrySuffix) }
func errExtraToolchain(tc string) error    { return sayQ(msgExtraInvalid, tc, "") }
func errInvalidFileName(n string) error    { return sayQ(msgInvalidFileName, n, "") }
func errNotSortedAt(what, x string) error  { return sayQ(what+msgNotSortedAt, x, "") }
func errNamesUnknown(what, x string) error { return sayQ(what+msgNamesUnknownPkg, x, "") }

// --- hostroots.go ----------------------------------------------------------

func errRootsNotSorted(p string) error { return sayQ(msgRootsNotSorted, p, "") }
func errTooBroad(p string) error       { return sayQ(msgHostRootsP, p, msgTooBroad) }

// errKindRootNamesTool is "host-roots: %s root %q may not name a tool,
// ecosystem or fetchers"; kind is the root's kind ("image", "ephemeral").
func errKindRootNamesTool(kind, p string) error {
	return sayQ(msgHostRootsP+kind+msgRootSp, p, msgMayNotNameAll)
}
func errToolRootEcosystem(p string) error { return sayQ(msgToolRootSp, p, msgMayNotNameEco) }
func errToolRootUnpinned(p, tool string) error {
	return errors.New(msgToolRootSp + quote(p) + msgNamesSp + quote(tool) + msgNotPinned)
}
func errStateRootTool(p string) error      { return sayQ(msgStateRootSp, p, msgMayNotNameTool) }
func errStateRootEcosystem(p string) error { return sayQ(msgStateRootSp, p, msgNeedsEcosystem) }
func errRootUnknownKind(p, kind string) error {
	return errors.New(msgRootQ + quote(p) + msgUnknownKind + quote(kind))
}
func errEphemeralLiteral(p string) error { return sayQ(msgEphemeralSp, p, msgTwoLiteral) }
func errPathNotCovered(d, tool string) error {
	return errors.New(msgPutsOnPath + quote(d) + msgOnThePathOf + quote(tool) + msgNoToolRootCovers)
}

// --- jsonexact.go ----------------------------------------------------------

func errDuplicateKey(k string) error { return sayQ(msgDuplicateKey, k, "") }
func errNotFieldName(k string) error { return sayQ(msgKeySp, k, msgNotFieldName) }

// --- lookup.go, plan.go and planner.go -------------------------------------

func errLookupRoot(root string) error { return sayQ(msgLookupRoot, root, msgMustBeAbs) }

// errTreeNotClean is refuseDirty's sentence: how many untracked files, and
// up to three of them, already short() and joined with ", ".
func errTreeNotClean(n int, shown string) error {
	return errors.New(msgTreeNotClean + intText(n) + msgUntrackedEg + shown + msgRunPlanFirst)
}
func errNoReplace(path string) error         { return errors.New(path + msgNoReplace) }
func errUnsupportedArch(goarch string) error { return sayQ(msgUnsupArch, goarch, "") }

// --- steps.go --------------------------------------------------------------

func errNestedDeeper(depth int) error {
	return errors.New(msgNestedDeeper + intText(depth) + msgLevels)
}
func errMoreValues(n int) error { return errors.New(msgMoreThanSp + intText(n) + msgValues) }
func errStepsOS(os string, oses []string) error {
	return errors.New(msgStepsP + msgOSSp + quote(os) + msgIsNotOneOf + listText(oses))
}
func errStepsPackages(n, limit int) error {
	return errors.New(msgStepsP + intText(n) + msgPackagesLimit + intText(limit))
}

// errStepsPackagePath is fmt.Errorf("steps: package %q: %v", p, err): %v,
// so the path error is text and does not unwrap.
func errStepsPackagePath(p string, err error) error {
	return withCause(msgStepsP+msgPackageSp+quote(p), err)
}
func errStepsNotSorted(p string) error { return sayQ(msgNotSortedUniq, p, "") }

// stepsPkg is "steps: package %q", the head of every per-package sentence.
func stepsPkg(p string) string { return msgStepsP + msgPackageSp + quote(p) }

func errStepsNull(p string) error { return errors.New(stepsPkg(p) + msgStepsIsNull) }
func errTooManySteps(p string, n, limit int) error {
	return errors.New(stepsPkg(p) + msgSep + intText(n) + msgStepsLimit + intText(limit))
}

// errStepSays is "steps: package %q: step %d<tail>".
func errStepSays(p string, j int, tail string) error {
	return errors.New(stepsPkg(p) + msgStepSp + intText(j) + tail)
}
func errStepTooLong(p string, j, n, limit int) error {
	return errStepSays(p, j, msgIsSp+intText(n)+msgBytesLimit+intText(limit))
}

// --- tool.go ---------------------------------------------------------------

func errReplaceBackslash(target string) error { return sayQ(msgReplaceTarget, target, msgHasBackslash) }
func errUseBackslash(d string) error          { return sayQ(msgUseTarget, d, msgHasBackslash) }
func errTargetLeaves(from, target string) error {
	return sayQ(from+msgTargetSp, target, msgLeavesRepo)
}
func errNotInTree(mod string) error     { return errors.New(mod + msgNotInTree) }
func errNoFilesInTree(dir string) error { return errors.New(dir + msgNoFilesInTree) }

// --- toolchains.go ---------------------------------------------------------

func errInvalidPath(p string) error    { return sayQ(msgInvalidPath, p, "") }
func errPathSays(p, tail string) error { return sayQ(msgPathSp, p, tail) }
func errPathSegment(p, seg string) error {
	return errors.New(msgPathSp + quote(p) + msgHasA + quote(seg) + msgSegment)
}
func errMoreThanOneArg(tool string) error { return sayQ(msgMoreThanOneArg, tool, "") }
func errNotVersionQuery(a string) error   { return sayQ(msgArgumentSp, a, msgNotVersionQuery) }
func errTooManyToolchains(n int) error {
	return errors.New(msgToolchainsMore + intText(n) + msgEntries)
}
func errToolchainsBadName(n string) error { return sayQ(msgToolchainsBad, n, "") }

// errToolchainsEntry is fmt.Errorf("toolchains: %s: %w", name, err).
func errToolchainsEntry(name string, err error) error { return wrap(msgToolchainsP+name, err) }
func errPinnedTwice(tool, old, v string) error {
	return errors.New(msgToolchainsTool + quote(tool) + msgPinnedTo + quote(old) + msgAndTo + quote(v))
}
func errTwoRootLists(tool string) error { return sayQ(msgToolchainsTool, tool, msgTwoRootLists) }
func errNotAnOS(o string) error         { return sayQ(msgOSSp, o, msgNotAnOS) }

// pinsIdx and rootsIdx are "pins[<tool>]" and "roots[<tool>]", unquoted, as
// the %s wrote them.
func pinsIdx(tool string) string  { return msgPinsIdx + tool + msgCloseIdx }
func rootsIdx(tool string) string { return msgRootsIdx + tool + msgCloseIdx }

func errPinsBadTool(tool string) error { return sayQ(msgPinsBadTool, tool, "") }
func errPinNotExact(tool, v string) error {
	return errors.New(pinsIdx(tool) + msgSep + quote(v) + msgIsNeither + quote(ImagePin) + msgNorExact)
}
func errMoreProbes(n int) error { return errors.New(msgMoreThanSp + intText(n) + msgProbes) }
func errProbeShape(argv string, most int) error {
	return errors.New(msgProbeSp + quote(argv) + msgBinaryPlus + intText(most) + msgArguments)
}
func errProbeNotPinned(argv0 string) error { return sayQ(msgProbeOf, argv0, msgProbeNotPins) }

// errProbeOf is fmt.Errorf("probe of %q: %w", argv0, err).
func errProbeOf(argv0 string, err error) error { return wrap(msgProbeOf+quote(argv0), err) }
func errRootsNotPinned(tool string) error      { return sayQ(msgRootsP, tool, msgNotThisEntryPins) }
func errRootsCount(tool string, most int) error {
	return errors.New(rootsIdx(tool) + msgSep + msgWant1To + intText(most) + msgDirectories)
}
func errRootsTwice(tool, d string) error { return sayQ(rootsIdx(tool)+msgSep, d, msgListedTwice) }

// --- traced.go -------------------------------------------------------------

func errExecutorFlag(f, tail string) error { return sayQ(msgExecutorFlag, f, tail) }
func errCheckoutRoot(root string) error    { return sayQ(msgCheckoutRoot, root, msgMustBeAbs) }
func errGraphNamesMissing(name, bf string) error {
	return errors.New(msgGraphPackage + name + msgNamesSp + bf + msgNotInTheTree)
}
