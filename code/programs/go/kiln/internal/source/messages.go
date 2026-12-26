package source

// messages.go -- every sentence the source package writes, in one place.
//
// KILN18 §3.5.1 keeps kiln off the fmt package (issue #21842): its verbs
// read values through reflection, which is more authority than a message
// needs.  The words live here as constants, and small builders join them
// to the values with strconv and +.  Each builder takes exactly the types
// its call site passes, so the compiler checks that a number is written
// the way its old verb wrote it:
//
//	verb       value            replacement
//	----       -----            -----------
//	%d         int              strconv.Itoa                  (itoa)
//	%d         int64            strconv.FormatInt(v, 10)      (i64s)
//	%d         uint64           strconv.FormatUint(v, 10)     (u64s)
//	%q         string           strconv.Quote                 (quote)
//	%s         string           the string
//	%v         time.Duration    d.String()
//	%w         error            wrapped (below)
//
// Every %s value in this package is already a string: a path or pattern
// passed through short() (which drops control characters and clips to 40
// runes), a git mode read from the index (describe.go keeps the index as
// map[string][2]string), or a subcommand name.  git's stderr is not pasted
// as it is: see stderrText.
//
// This file has no build tag, so it compiles everywhere.  Some builders
// are used only by the linux/amd64 descriptor walk (inventory_linux_amd64.go,
// nativefile_linux_amd64.go, nativepin_linux_amd64.go); on other platforms
// they are simply unused, which Go allows for package-level declarations.
//
// TestMessagesMatchTheFmtOutput (messages_test.go) keeps every old fmt
// call and checks it against its builder, byte for byte.  Keeping the
// sentences here is also where a translation would start.

import (
	"errors"
	"io/fs"
	"strconv"
	"time"
	"unicode/utf8"
)

// wrapped is what fmt.Errorf builds for a format with exactly one %w: the
// whole text, fixed when the error is made, and the one error it unwraps
// to.  The %w may sit anywhere in the text; this package uses two shapes:
//
//	"<prefix>: %w"           wrap, below
//	"git %s: %w: %s"         wrapGit: the cause in the middle
//	"<op> %q: %w"            wrapPath: a *fs.PathError, rewritten
//
// errors.Is and errors.As walk through Unwrap, so a caller still finds the
// syscall.Errno, *exec.ExitError or fs.ErrNotExist underneath.  Every
// caller has checked that err is not nil.
type wrapped struct {
	msg string
	err error
}

func (e *wrapped) Error() string { return e.msg }
func (e *wrapped) Unwrap() error { return e.err }

// wrap is fmt.Errorf(prefix + ": %w", err).
func wrap(prefix string, err error) error {
	return &wrapped{msg: prefix + msgSep + err.Error(), err: err}
}

func itoa(v int) string     { return strconv.Itoa(v) }
func i64s(v int64) string   { return strconv.FormatInt(v, 10) }
func u64s(v uint64) string  { return strconv.FormatUint(v, 10) }
func quote(s string) string { return strconv.Quote(s) }

// The words.  Each constant is the literal text around one value, or a
// whole message when there is no value.
const (
	msgSep = ": "

	// Shared by several files.
	msgNotRegular        = ": not a regular file"
	msgIgnoreExceeds     = IgnoreFile + " exceeds the "
	msgByteLimit         = " byte limit"
	msgIgnoreLine        = IgnoreFile + " line "
	msgIgnoreMoreThan    = IgnoreFile + " has more than "
	msgPatterns          = " patterns"
	msgInvalidReadLimit  = "invalid native read limit"
	msgBytes             = " bytes"
	msgExceedsSpace      = " exceeds "
	msgChangedReading    = " changed while being read"
	msgChangedInventory  = " changed during inventory"
	msgIgnoreChangedRead = IgnoreFile + msgChangedReading
	msgIgnoreChangedInv  = IgnoreFile + msgChangedInventory

	// describe.go
	msgLsFilesMalformed = "git ls-files --stage: malformed record "
	msgNotTracked       = ": not tracked"
	msgUnmerged         = ": unmerged index entry"
	msgUnsupportedMode  = ": unsupported git mode "
	msgStatusMalformed  = "git status: malformed record "

	// git.go
	msgTimedOutAfter    = "timed out after "
	msgTruncated        = " [output truncated]" // also limitedBuffer's marker
	msgGit              = "git "
	msgGitPrintedMore   = "git printed more than "
	msgEmptyRevision    = "empty revision"
	msgRevision         = "revision "
	msgLooksLikeOption  = " looks like an option"
	msgContainsRange    = " contains a range"
	msgContainsControl  = " contains a control or space character"
	msgNotRegularNoLink = ": not a regular file (symlinks are not followed)"

	// pattern.go.  The last one was "empty or %q segment" of the constant
	// "..", so its quotes are written out here.
	msgEmptyPattern     = "empty pattern"
	msgPattern          = "pattern "
	msgLeadingSlash     = ": leading slash"
	msgMoreThan         = ": more than "
	msgSegments         = " segments"
	msgEmptyOrDotDotSeg = `: empty or ".." segment`

	// source.go
	msgPath           = "path "
	msgNotPortable    = ": backslash and colon are not portable"
	msgReservedDevice = ": reserved Windows device name "
	msgRoot           = "root"

	// inventory_linux_amd64.go
	msgInventoryExceeds    = "source inventory exceeds "
	msgEntries             = " entries"
	msgInventoryPathExceed = "source inventory path exceeds "
	msgComponents          = " components"
	msgInventoryPathsOver  = "source inventory paths exceed "
	msgParentTraversal     = "inventory root contains a parent traversal component"
	msgOpenRootComponent   = "open root component "
	msgOpenIgnore          = "open " + IgnoreFile
	msgInventory           = "inventory "
	inventoryDirName       = "inventory directory"
	msgOpenDirectory       = "open directory "
	msgDirectory           = "directory "
	msgIgnoreDisappeared   = IgnoreFile + " disappeared during inventory"
	msgReopenIgnore        = "reopen " + IgnoreFile
	msgNotInventoryFile    = ": not a regular inventory file"
	msgOpenInputAncestor   = "open input ancestor "
	msgOpenInput           = "open input "
	msgInput               = "input "
	msgChangedSinceInv     = " changed since inventory or is not regular"

	// nativefile_linux_amd64.go
	msgPinPathNotClean      = "pin path must be clean, absolute UTF-8"
	msgPinPathControl       = "pin path contains a control character"
	msgPinPathNoName        = "pin path has no file name"
	msgPinPathNotNormalized = "pin path is not normalized"
	msgOpenPinAncestor      = "open pin ancestor"
	msgOpenPin              = "open pin"
	msgPinExceeds           = "pin exceeds "
	msgPinChanged           = "pin changed while being read"

	// nativepin_linux_amd64.go
	msgInvalidNativePin      = "invalid native source pin"
	msgNativePinUnavailable  = "native source pin is unavailable"
	msgNativeNotRegular      = "native source is not a regular file"
	msgNativePinNotRegular   = "native pin is not regular"
	msgNativeChangedBefore   = "native source changed before readable acquisition"
	msgOpenProcfsFdDir       = "open trusted procfs descriptor directory"
	msgStatProcfs            = "stat trusted procfs"
	msgNeedsTrustedProcfs    = "native admission requires trusted current-process procfs"
	msgOpenExactInode        = "open exact native regular inode"
	msgInvalidReadableHandle = "invalid native readable handle"
	msgNativeChangedDuring   = "native source changed during readable acquisition"
)

// --- shared ----------------------------------------------------------------

// wrapPath rewrites an error from os or os.Root (#22449).  Those return a
// *fs.PathError whose text is "<op> <path>: <cause>" with the path pasted
// raw, and a name on disk may hold newlines, terminal escapes or bidi
// overrides.  The rewritten error writes p through pathText and keeps only
// the BARE cause underneath, so errors.Is(err, fs.ErrNotExist) and
// errors.Is(err, fs.ErrPermission) answer as before, while nothing in the
// chain still carries the raw path (errors.As for *fs.PathError no longer
// finds one, on purpose):
//
//	before   openat a<LF>b: permission denied
//	after    openat "ab": permission denied
//
// p is the name the caller knows the file by (normally repo-relative, so the
// 40 runes pathText keeps are the informative ones), not pe.Path.  Anything
// that is not a *fs.PathError, nil and io.EOF included, is returned as it is.
func wrapPath(p string, err error) error {
	pe, ok := err.(*fs.PathError)
	if !ok {
		return err
	}
	return &wrapped{msg: pe.Op + " " + pathText(p) + msgSep + pe.Err.Error(), err: pe.Err}
}

// errNotRegularFile is "%q: not a regular file" of pathText(p)
// (describe.go's Folder.Describe and git.go's openRegularIn).
func errNotRegularFile(p string) error { return errors.New(pathText(p) + msgNotRegular) }

// errIgnoreTooLarge is "%s exceeds the %d byte limit" of (IgnoreFile,
// MaxIgnoreBytes).  MaxIgnoreBytes is an untyped constant, which fmt saw as
// an int.  Both readers of the ignore file (folder.go and the linux/amd64
// inventory) say this, at two points of the inventory read.
func errIgnoreTooLarge() error {
	return errors.New(msgIgnoreExceeds + itoa(MaxIgnoreBytes) + msgByteLimit)
}

// wrapIgnoreLine is "%s line %d: %w" of (IgnoreFile, n, err): a pattern on
// line n failed ValidatePattern, whose error stays reachable.
func wrapIgnoreLine(n int, err error) error { return wrap(msgIgnoreLine+itoa(n), err) }

// errTooManyIgnorePatterns is "%s has more than %d patterns" of
// (IgnoreFile, MaxIgnorePatterns), an untyped constant fmt saw as an int.
func errTooManyIgnorePatterns() error {
	return errors.New(msgIgnoreMoreThan + itoa(MaxIgnorePatterns) + msgPatterns)
}

// --- describe.go -----------------------------------------------------------

// errLsFilesMalformed quotes a short() record: git's own record may hold any
// byte, and %q (strconv.Quote) makes the message one printable line.
func errLsFilesMalformed(rec string) error { return errors.New(msgLsFilesMalformed + quote(rec)) }

func errNotTracked(p string) error { return errors.New(pathText(p) + msgNotTracked) }

func errUnmerged(p string) error { return errors.New(pathText(p) + msgUnmerged) }

// errUnsupportedMode writes the mode as git printed it in the index (a
// string, so %s pasted it as it is).
func errUnsupportedMode(p, mode string) error {
	return errors.New(pathText(p) + msgUnsupportedMode + mode)
}

func errStatusMalformed(rec string) error { return errors.New(msgStatusMalformed + quote(rec)) }

// --- git.go ----------------------------------------------------------------

// wrapTimedOut is "timed out after %v: %w" of a time.Duration: %v of a
// Duration calls its String method ("10m0s", "1.5s").
func wrapTimedOut(d time.Duration, err error) error {
	return wrap(msgTimedOutAfter+d.String(), err)
}

// MaxGitStderrText is how many bytes of git's stderr one error message
// repeats.  MaxGitStderr (git.go) bounds what is kept in memory, 1 MiB, which
// is far too much to paste into one log line.
const MaxGitStderrText = 1 << 10

// stderrText writes git's stderr for an error message.  That text is not
// ours: git echoes file names, ref names and object contents that the
// repository chooses (`git fsck` is the clearest case).  So it is cut to
// MaxGitStderrText bytes, never in the middle of a UTF-8 sequence, and
// written through strconv.Quote, which turns every control character, bidi
// override and stray byte into a printable escape:
//
//	stderr                      message text
//	fatal: bad<LF><ESC>[2J      "fatal: bad\n\x1b[2J"
//	(2000 bytes of x)           "xxx...x" [output truncated]     1024 bytes
//
// The marker sits OUTSIDE the quotes, so stderr cannot forge it.
func stderrText(s string) string {
	if len(s) <= MaxGitStderrText {
		return quote(s)
	}
	cut := MaxGitStderrText
	// Back up to the start of a rune; at most utf8.UTFMax-1 steps, so that a
	// run of stray continuation bytes cannot walk the cut back to nothing.
	for back := 1; back < utf8.UTFMax && !utf8.RuneStart(s[cut]); back++ {
		cut--
	}
	return quote(s[:cut]) + msgTruncated
}

// wrapGit is "git %s: %w: %s" of (subcommand, err, stderrText(stderr)).  The
// cause sits in the middle of the text, which is why wrapped keeps the whole
// message rather than a prefix.  It unwraps to err only: when the call timed
// out, err is itself wrapTimedOut's error, so the chain is
// wrapGit -> wrapTimedOut -> the *exec.ExitError (or context error).
func wrapGit(sub string, err error, stderr string) error {
	return &wrapped{msg: msgGit + sub + msgSep + err.Error() + msgSep + stderrText(stderr), err: err}
}

// errGitPrintedMore is "git printed more than %d bytes" of limitedBuffer's
// int64 cap.
func errGitPrintedMore(limit int64) error {
	return errors.New(msgGitPrintedMore + i64s(limit) + msgBytes)
}

// The revision builders quote the caller's text in full (no short()): it
// was refused, and the person needs to see exactly what was refused.
func errRevisionOption(s string) error {
	return errors.New(msgRevision + quote(s) + msgLooksLikeOption)
}

func errRevisionRange(s string) error {
	return errors.New(msgRevision + quote(s) + msgContainsRange)
}

func errRevisionControl(s string) error {
	return errors.New(msgRevision + quote(s) + msgContainsControl)
}

func errNotRegularNoLink(p string) error {
	return errors.New(pathText(p) + msgNotRegularNoLink)
}

// --- pattern.go ------------------------------------------------------------

func errPatternLeadingSlash(p string) error {
	return errors.New(msgPattern + quote(p) + msgLeadingSlash)
}

// errPatternSegments writes MaxPatternSegments, an untyped constant that fmt
// saw as an int.
func errPatternSegments(p string) error {
	return errors.New(msgPattern + quote(p) + msgMoreThan + itoa(MaxPatternSegments) + msgSegments)
}

func errPatternEmptySegment(p string) error {
	return errors.New(msgPattern + quote(p) + msgEmptyOrDotDotSeg)
}

// --- source.go -------------------------------------------------------------

func errNotPortable(p string) error { return errors.New(msgPath + quote(p) + msgNotPortable) }

func errReservedName(p, seg string) error {
	return errors.New(msgPath + quote(p) + msgReservedDevice + quote(seg))
}

// wrapRoot is "root: %w": the root argument failed checkSourcePath.
func wrapRoot(err error) error { return wrap(msgRoot, err) }

// --- inventory_linux_amd64.go ----------------------------------------------

// The three metadata limits are uint64 fields of inventoryMetadataLimits,
// so %d wrote them with FormatUint.
func errInventoryEntries(limit uint64) error {
	return errors.New(msgInventoryExceeds + u64s(limit) + msgEntries)
}

func errInventoryComponents(limit uint64) error {
	return errors.New(msgInventoryPathExceed + u64s(limit) + msgComponents)
}

func errInventoryPathBytes(limit uint64) error {
	return errors.New(msgInventoryPathsOver + u64s(limit) + msgBytes)
}

// The builders below name a file the walk met on disk, or a path a caller
// asked for. Neither is trusted text: Readdirnames hands back any byte a
// file name may hold except '/' and NUL, and key.ValidatePath accepts
// control characters. So each name is written as pathText(name), never
// pasted raw (#22446):
//
//	file name on disk          message text
//	a<LF>b<ESC>[31m            "ab[31m"           controls dropped by short
//	(81 runes of x)            "xxx...x..."       40 runes, then "..."
//	"quoted"                   "\"quoted\""      strconv.Quote escapes
//
// A name can then neither break a log line nor drive a terminal, and the
// quotes show where it starts and ends, the same as errNotPortable and
// errReservedName, whose callers pass short(p).
func pathText(name string) string { return quote(short(name)) }

// wrapOpenRootComponent keeps the syscall.Errno reachable, so a caller can
// still ask errors.Is(err, syscall.ELOOP) of a symlinked component.
func wrapOpenRootComponent(part string, err error) error {
	return wrap(msgOpenRootComponent+pathText(part), err)
}

func wrapOpenIgnore(err error) error { return wrap(msgOpenIgnore, err) }

func wrapInventory(rel string, err error) error { return wrap(msgInventory+pathText(rel), err) }

func wrapOpenDirectory(rel string, err error) error {
	return wrap(msgOpenDirectory+pathText(rel), err)
}

func errDirectoryChanged(rel string) error {
	return errors.New(msgDirectory + pathText(rel) + msgChangedInventory)
}

func wrapReopenIgnore(err error) error { return wrap(msgReopenIgnore, err) }

func errNotInventoryFile(name string) error {
	return errors.New(pathText(name) + msgNotInventoryFile)
}

func wrapOpenInputAncestor(path string, err error) error {
	return wrap(msgOpenInputAncestor+pathText(path), err)
}

func wrapOpenInput(path string, err error) error { return wrap(msgOpenInput+pathText(path), err) }

func errInputChanged(path string) error {
	return errors.New(msgInput + pathText(path) + msgChangedSinceInv)
}

// errInputExceeds is "input %q exceeds %d bytes" of FreezeRegular's int64
// read limit, with the path shortened first.
func errInputExceeds(path string, limit int64) error {
	return errors.New(msgInput + pathText(path) + msgExceedsSpace + i64s(limit) + msgBytes)
}

func errInputChangedReading(path string) error {
	return errors.New(msgInput + pathText(path) + msgChangedReading)
}

// --- nativefile_linux_amd64.go ---------------------------------------------

// errPinExceeds is "pin exceeds %d bytes" of ReadNativeRegular's int64 limit.
func errPinExceeds(limit int64) error { return errors.New(msgPinExceeds + i64s(limit) + msgBytes) }
