package traced

// messages.go — the errors Classify returns for a malformed Config or Input
// ==========================================================================
//
// Classify reports everything a TRACE can do wrong as a reason in the
// record; its error return is only for a programming error in the caller:
// a Config or Input that breaks the rules in traced.go.  Those messages
// used to be fmt.Errorf calls.  They are kept here instead, as constants
// (KILN18 §3.5.1, issue #21842): one place to read every message, to check
// it, and one day to translate it, with no format verbs that could be
// misused.
//
// A message with no value in it is a sentinel error, made once.  A message
// that names a value is a prefix and a suffix around it; the value is
// quoted with strconv.Quote, which is exactly what fmt's %q did for a
// string, and counts are written with strconv.Itoa, as %d did.
// TestMessagesMatchTheFmtOutput checks every message byte for byte against
// the fmt call it replaced.

import (
	"errors"
	"strconv"
)

// msgPrefix starts every message, so a caller's log names the stage.
const msgPrefix = "traced: "

// Errors with no value in them.
const (
	msgNoPackageOrTrace = msgPrefix + "an action needs a package and at least one trace"
	msgNoRecipe         = msgPrefix + "the expected recipe lines are required"
	msgNilTrace         = msgPrefix + "nil trace"
	msgMissingServices  = msgPrefix + "Packages, Tree and FS are required"
)

var (
	errNoPackageOrTrace = errors.New(msgNoPackageOrTrace)
	errNoRecipe         = errors.New(msgNoRecipe)
	errNilTrace         = errors.New(msgNilTrace)
	errMissingServices  = errors.New(msgMissingServices)
)

// Errors that name a value: the message is prefix + value (+ middle +
// value) + suffix.
const (
	// ExecHeads must be empty or hold one entry per trace (<heads>, <traces> traces)
	msgExecHeadsPrefix = msgPrefix + "ExecHeads must be empty or hold one entry per trace ("
	msgExecHeadsMiddle = ", "
	msgExecHeadsSuffix = " traces)"

	// Root must be an absolute, clean path other than /, got "<root>"
	msgBadRootPrefix = msgPrefix + "Root must be an absolute, clean path other than /, got "

	// Home and Tmpdir must be empty or absolute and clean, got "<dir>"
	msgBadScrubbedDirPrefix = msgPrefix + "Home and Tmpdir must be empty or absolute and clean, got "

	// "<prefix>" is not a real directory (Root must be a resolved path)
	msgRootNotRealPrefix = msgPrefix
	msgRootNotRealSuffix = " is not a real directory (Root must be a resolved path)"

	// a scratch directory must be an absolute, clean path other than /, got "<dir>"
	msgBadScratchPrefix = msgPrefix + "a scratch directory must be an absolute, clean path other than /, got "

	// Home and Tmpdir must not be the checkout or inside it, got "<dir>"
	msgScrubbedInRootPrefix = msgPrefix + "Home and Tmpdir must not be the checkout or inside it, got "

	// host root "<root>" equals or contains Home/Tmpdir "<dir>"
	msgHostRootPrefix = msgPrefix + "host root "
	msgHostRootMiddle = " equals or contains Home/Tmpdir "
)

func errExecHeads(heads, traces int) error {
	return errors.New(msgExecHeadsPrefix + strconv.Itoa(heads) + msgExecHeadsMiddle + strconv.Itoa(traces) + msgExecHeadsSuffix)
}

func errBadRoot(root string) error {
	return errors.New(msgBadRootPrefix + strconv.Quote(root))
}

func errBadScrubbedDir(dir string) error {
	return errors.New(msgBadScrubbedDirPrefix + strconv.Quote(dir))
}

func errRootNotReal(prefix string) error {
	return errors.New(msgRootNotRealPrefix + strconv.Quote(prefix) + msgRootNotRealSuffix)
}

func errBadScratch(dir string) error {
	return errors.New(msgBadScratchPrefix + strconv.Quote(dir))
}

func errScrubbedInRoot(dir string) error {
	return errors.New(msgScrubbedInRootPrefix + strconv.Quote(dir))
}

func errHostRootHidesScrubbed(root, dir string) error {
	return errors.New(msgHostRootPrefix + strconv.Quote(root) + msgHostRootMiddle + strconv.Quote(dir))
}
