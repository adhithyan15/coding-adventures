package source

import (
	"context"
	"errors"
	"fmt"
	"io/fs"
	"math"
	"os/exec"
	"syscall"
	"testing"
	"time"
)

// TestMessagesMatchTheFmtOutput: every builder and constant writes byte for
// byte what the fmt call it replaced wrote.  The expected values come from
// those very calls (fmt is fine in tests: the ratchet counts only non-test
// files).  The strings cover what %q could quote differently from a naive
// join: quotes, backslashes, control characters, invalid UTF-8, non-ASCII,
// a line separator and stray format verbs.
func TestMessagesMatchTheFmtOutput(t *testing.T) {
	checks := 0
	check := func(got, want string) {
		t.Helper()
		checks++
		if got != want {
			t.Errorf("got  %q\nwant %q", got, want)
		}
	}
	texts := []string{"", "plain", "a/b/c.go", `quo"te`, `back\slash`, "two\nlines", "tab\there", "\x00\x7f", "ünïcødé ✓", "\xff\xfe", "\u2028", "50%d %w %s", "con.txt", "--output=/x", "a..b"}
	ints := []int{0, 1, -1, 64, 4095, math.MaxInt, math.MinInt}
	int64s := []int64{0, 1, -1, 1 << 20, 1 << 30, math.MaxInt64, math.MinInt64}
	uint64s := []uint64{0, 1, 128, 1_048_576, 128 << 20, math.MaxUint64}
	durations := []time.Duration{0, time.Nanosecond, 1500 * time.Millisecond, DefaultGitTimeout, -time.Second, math.MaxInt64, math.MinInt64}
	cause := errors.New(`cause "with" quotes`)

	// Messages that carry no value.
	for _, c := range []struct{ got, want string }{
		{errors.New(msgEmptyRevision).Error(), fmt.Errorf("empty revision").Error()},
		{errors.New(msgEmptyPattern).Error(), fmt.Errorf("empty pattern").Error()},
		{errors.New(msgParentTraversal).Error(), fmt.Errorf("inventory root contains a parent traversal component").Error()},
		{errors.New(msgIgnoreChangedRead).Error(), fmt.Errorf("%s changed while being read", IgnoreFile).Error()},
		{errors.New(msgIgnoreChangedInv).Error(), fmt.Errorf("%s changed during inventory", IgnoreFile).Error()},
		{errors.New(msgIgnoreDisappeared).Error(), fmt.Errorf("%s disappeared during inventory", IgnoreFile).Error()},
		{errors.New(msgInvalidReadLimit).Error(), fmt.Errorf("invalid native read limit").Error()},
		{errors.New(msgPinPathNotClean).Error(), fmt.Errorf("pin path must be clean, absolute UTF-8").Error()},
		{errors.New(msgPinPathControl).Error(), fmt.Errorf("pin path contains a control character").Error()},
		{errors.New(msgPinPathNoName).Error(), fmt.Errorf("pin path has no file name").Error()},
		{errors.New(msgPinPathNotNormalized).Error(), fmt.Errorf("pin path is not normalized").Error()},
		{errors.New(msgPinChanged).Error(), fmt.Errorf("pin changed while being read").Error()},
		{errors.New(msgInvalidNativePin).Error(), fmt.Errorf("invalid native source pin").Error()},
		{errors.New(msgNativePinUnavailable).Error(), fmt.Errorf("native source pin is unavailable").Error()},
		{errors.New(msgNativeNotRegular).Error(), fmt.Errorf("native source is not a regular file").Error()},
		{errors.New(msgNativePinNotRegular).Error(), fmt.Errorf("native pin is not regular").Error()},
		{errors.New(msgNativeChangedBefore).Error(), fmt.Errorf("native source changed before readable acquisition").Error()},
		{errors.New(msgNeedsTrustedProcfs).Error(), fmt.Errorf("native admission requires trusted current-process procfs").Error()},
		{errors.New(msgInvalidReadableHandle).Error(), fmt.Errorf("invalid native readable handle").Error()},
		{errors.New(msgNativeChangedDuring).Error(), fmt.Errorf("native source changed during readable acquisition").Error()},
		{errIgnoreTooLarge().Error(), fmt.Errorf("%s exceeds the %d byte limit", IgnoreFile, MaxIgnoreBytes).Error()},
		{errTooManyIgnorePatterns().Error(), fmt.Errorf("%s has more than %d patterns", IgnoreFile, MaxIgnorePatterns).Error()},
	} {
		check(c.got, c.want)
	}

	// Messages that carry a string, and the %w prefixes that carry one.
	for _, s := range texts {
		check(errNotRegularFile(s).Error(), fmt.Errorf("%q: not a regular file", short(s)).Error())
		check(errLsFilesMalformed(s).Error(), fmt.Errorf("git ls-files --stage: malformed record %q", s).Error())
		check(errNotTracked(s).Error(), fmt.Errorf("%q: not tracked", short(s)).Error())
		check(errUnmerged(s).Error(), fmt.Errorf("%q: unmerged index entry", short(s)).Error())
		check(errStatusMalformed(s).Error(), fmt.Errorf("git status: malformed record %q", s).Error())
		check(errRevisionOption(s).Error(), fmt.Errorf("revision %q looks like an option", s).Error())
		check(errRevisionRange(s).Error(), fmt.Errorf("revision %q contains a range", s).Error())
		check(errRevisionControl(s).Error(), fmt.Errorf("revision %q contains a control or space character", s).Error())
		check(errNotRegularNoLink(s).Error(), fmt.Errorf("%q: not a regular file (symlinks are not followed)", short(s)).Error())
		check(errPatternLeadingSlash(s).Error(), fmt.Errorf("pattern %q: leading slash", s).Error())
		check(errPatternSegments(s).Error(), fmt.Errorf("pattern %q: more than %d segments", s, MaxPatternSegments).Error())
		check(errPatternEmptySegment(s).Error(), fmt.Errorf("pattern %q: empty or %q segment", s, "..").Error())
		check(errNotPortable(s).Error(), fmt.Errorf("path %q: backslash and colon are not portable", s).Error())
		check(errDirectoryChanged(s).Error(), fmt.Errorf("directory %q changed during inventory", short(s)).Error())
		check(errNotInventoryFile(s).Error(), fmt.Errorf("%q: not a regular inventory file", short(s)).Error())
		check(errInputChanged(s).Error(), fmt.Errorf("input %q changed since inventory or is not regular", short(s)).Error())
		check(errInputChangedReading(s).Error(), fmt.Errorf("input %q changed while being read", short(s)).Error())
		check(wrapOpenRootComponent(s, cause).Error(), fmt.Errorf("open root component %q: %w", short(s), cause).Error())
		check(wrapInventory(s, cause).Error(), fmt.Errorf("inventory %q: %w", short(s), cause).Error())
		check(wrapOpenDirectory(s, cause).Error(), fmt.Errorf("open directory %q: %w", short(s), cause).Error())
		check(wrapOpenInputAncestor(s, cause).Error(), fmt.Errorf("open input ancestor %q: %w", short(s), cause).Error())
		check(wrapOpenInput(s, cause).Error(), fmt.Errorf("open input %q: %w", short(s), cause).Error())
		for _, u := range texts {
			check(errUnsupportedMode(s, u).Error(), fmt.Errorf("%q: unsupported git mode %s", short(s), u).Error())
			check(errReservedName(s, u).Error(), fmt.Errorf("path %q: reserved Windows device name %q", s, u).Error())
			check(wrapGit(s, cause, u).Error(), fmt.Errorf("git %s: %w: %s", s, cause, u).Error())
		}
		// The cause's own text may be anything; %w pastes it unquoted.
		inner := errors.New(s)
		check(wrapRoot(inner).Error(), fmt.Errorf("root: %w", inner).Error())
		check(wrapOpenIgnore(inner).Error(), fmt.Errorf("open %s: %w", IgnoreFile, inner).Error())
		check(wrapReopenIgnore(inner).Error(), fmt.Errorf("reopen %s: %w", IgnoreFile, inner).Error())
		check(wrap(msgOpenPinAncestor, inner).Error(), fmt.Errorf("open pin ancestor: %w", inner).Error())
		check(wrap(msgOpenPin, inner).Error(), fmt.Errorf("open pin: %w", inner).Error())
		check(wrap(msgOpenProcfsFdDir, inner).Error(), fmt.Errorf("open trusted procfs descriptor directory: %w", inner).Error())
		check(wrap(msgStatProcfs, inner).Error(), fmt.Errorf("stat trusted procfs: %w", inner).Error())
		check(wrap(msgOpenExactInode, inner).Error(), fmt.Errorf("open exact native regular inode: %w", inner).Error())
	}

	// A syscall.Errno is what the linux/amd64 walk wraps; %w writes its
	// Error() text, as wrap does.
	for _, e := range []syscall.Errno{0, syscall.ENOENT, syscall.ELOOP, syscall.ENOTDIR, 0xffff} {
		check(wrapOpenRootComponent("usr", e).Error(), fmt.Errorf("open root component %q: %w", "usr", e).Error())
		check(wrap(msgOpenPin, e).Error(), fmt.Errorf("open pin: %w", e).Error())
	}

	for _, n := range ints {
		check(wrapIgnoreLine(n, cause).Error(), fmt.Errorf("%s line %d: %w", IgnoreFile, n, cause).Error())
	}
	for _, v := range int64s {
		check(errGitPrintedMore(v).Error(), fmt.Errorf("git printed more than %d bytes", v).Error())
		check(errInputExceeds("a/b", v).Error(), fmt.Errorf("input %q exceeds %d bytes", "a/b", v).Error())
		check(errPinExceeds(v).Error(), fmt.Errorf("pin exceeds %d bytes", v).Error())
	}
	for _, v := range uint64s {
		check(errInventoryEntries(v).Error(), fmt.Errorf("source inventory exceeds %d entries", v).Error())
		check(errInventoryComponents(v).Error(), fmt.Errorf("source inventory path exceeds %d components", v).Error())
		check(errInventoryPathBytes(v).Error(), fmt.Errorf("source inventory paths exceed %d bytes", v).Error())
	}
	for _, d := range durations {
		check(wrapTimedOut(d, cause).Error(), fmt.Errorf("timed out after %v: %w", d, cause).Error())
		// git.go wraps the timed-out error again: check the nested text.
		check(wrapGit("fsck", wrapTimedOut(d, cause), "stderr: x").Error(),
			fmt.Errorf("git %s: %w: %s", "fsck", fmt.Errorf("timed out after %v: %w", d, cause), "stderr: x").Error())
	}
	t.Logf("%d byte-for-byte checks", checks)
}

// TestWrappedUnwrapsLikeFmt: each wrapper unwraps to exactly the error the
// fmt call's single %w named, and errors.Is / errors.As see through it the
// same way, including git.go's double wrap (a timeout inside "git %s").
func TestWrappedUnwrapsLikeFmt(t *testing.T) {
	inner := fmt.Errorf("deep: %w", fs.ErrNotExist)
	exitErr := &exec.ExitError{}
	timedOut := wrapTimedOut(time.Second, exitErr)
	oldTimedOut := fmt.Errorf("timed out after %v: %w", time.Second, exitErr)
	for _, c := range []struct {
		name     string
		got, old error
	}{
		{"wrap", wrap(msgOpenPin, inner), fmt.Errorf("open pin: %w", inner)},
		{"wrapRoot", wrapRoot(inner), fmt.Errorf("root: %w", inner)},
		{"wrapIgnoreLine", wrapIgnoreLine(3, inner), fmt.Errorf("%s line %d: %w", IgnoreFile, 3, inner)},
		{"wrapOpenRootComponent", wrapOpenRootComponent("x", syscall.ELOOP), fmt.Errorf("open root component %q: %w", "x", syscall.ELOOP)},
		{"wrapOpenInput", wrapOpenInput("p", syscall.ENOENT), fmt.Errorf("open input %q: %w", "p", syscall.ENOENT)},
		{"wrapTimedOut", timedOut, oldTimedOut},
		{"wrapGit", wrapGit("status", inner, "e"), fmt.Errorf("git %s: %w: %s", "status", inner, "e")},
		{"wrapGit(timedOut)", wrapGit("fsck", timedOut, "e"), fmt.Errorf("git %s: %w: %s", "fsck", oldTimedOut, "e")},
		{"wrapGit(ctx)", wrapGit("fsck", wrapTimedOut(time.Second, context.DeadlineExceeded), ""), fmt.Errorf("git %s: %w: %s", "fsck", fmt.Errorf("timed out after %v: %w", time.Second, context.DeadlineExceeded), "")},
	} {
		if c.got.Error() != c.old.Error() {
			t.Errorf("%s: text %q, fmt's %q", c.name, c.got, c.old)
		}
		// Walk both chains in step: each link's text matches, and the two
		// chains reach the same leaf error (the same value) at the same depth.
		g, o := c.got, c.old
		for depth := 0; g != nil || o != nil; depth++ {
			if g == nil || o == nil {
				t.Errorf("%s: chain lengths differ at depth %d", c.name, depth)
				break
			}
			if g.Error() != o.Error() {
				t.Errorf("%s: depth %d text %q, fmt's %q", c.name, depth, g, o)
			}
			if depth > 0 && errors.Unwrap(g) == nil && g != o {
				t.Errorf("%s: leaf %v is not fmt's leaf %v", c.name, g, o)
			}
			g, o = errors.Unwrap(g), errors.Unwrap(o)
		}
		for _, target := range []error{fs.ErrNotExist, syscall.ENOENT, syscall.ELOOP, exitErr, context.DeadlineExceeded, errors.New("other")} {
			if errors.Is(c.got, target) != errors.Is(c.old, target) {
				t.Errorf("%s: errors.Is(%v) differs from fmt's", c.name, target)
			}
		}
		var gotExit, oldExit *exec.ExitError
		if errors.As(c.got, &gotExit) != errors.As(c.old, &oldExit) || gotExit != oldExit {
			t.Errorf("%s: errors.As(*exec.ExitError) differs from fmt's", c.name)
		}
		var gotErrno, oldErrno syscall.Errno
		if errors.As(c.got, &gotErrno) != errors.As(c.old, &oldErrno) || gotErrno != oldErrno {
			t.Errorf("%s: errors.As(syscall.Errno) differs from fmt's", c.name)
		}
	}

	// The direct case the brief names: errors.Unwrap gives the inner error.
	if errors.Unwrap(wrapRoot(inner)) != inner {
		t.Error("wrapRoot does not unwrap to its cause")
	}
	if errors.Unwrap(wrapGit("fsck", timedOut, "")) != timedOut || errors.Unwrap(timedOut) != error(exitErr) {
		t.Error("wrapGit(wrapTimedOut(...)) does not unwrap one link at a time")
	}
	if !errors.Is(wrapGit("fsck", timedOut, ""), exitErr) {
		t.Error("errors.Is does not reach the *exec.ExitError through both wrappers")
	}
}
