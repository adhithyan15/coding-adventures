package exechead

import (
	"errors"
	"fmt"
	"io"
	"io/fs"
	"math"
	"syscall"
	"testing"
	"time"
)

// TestMessagesMatchTheFmtOutput: every builder writes byte for byte what the
// fmt call it replaced wrote.  The expected values come from those very fmt
// calls (fmt is fine in tests: the ratchet counts only non-test files).
func TestMessagesMatchTheFmtOutput(t *testing.T) {
	check := func(got, want string) {
		t.Helper()
		if got != want {
			t.Errorf("got  %q\nwant %q", got, want)
		}
	}
	ints := []int{0, 1, -1, 41, MaxLineBytes, math.MaxInt, math.MinInt}
	texts := []string{"", "plain", `quo"te`, `back\slash`, "two\nlines", "\x00\x7f", "ünï", "\xff\xfe", "\u2028", "50%d %w"}
	cause := errors.New(`cause "with" quotes`)

	for _, a := range ints {
		for _, b := range ints {
			check(errFileTooLarge(a, int64(b)).Error(), fmt.Errorf("exechead: the file is %d bytes, over the cap of %d", a, int64(b)).Error())
			check(errLineTooLong(a, b).Error(), fmt.Errorf("exechead: line %d is %d bytes, over the cap of %d", a, b, MaxLineBytes).Error())
			check(errOtherStep(a, b).Error(), fmt.Errorf("the file belongs to step %d, not %d", a, b).Error())
			check(errSeqGap(a, b).Error(), fmt.Errorf("seq is %d, want %d (a gap, a repeat or a reorder)", a, b).Error())
			check(errTidTgid(a, b).Error(), fmt.Errorf("tid %d, tgid %d", a, b).Error())
			check(readingTgidText(a, cause), fmt.Sprintf("reading the thread group of %d: %v", a, cause))
		}
		check(errFileTooLarge(a, math.MinInt64).Error(), fmt.Errorf("exechead: the file is %d bytes, over the cap of %d", a, int64(math.MinInt64)).Error())
		check(errLineEmpty(a).Error(), fmt.Errorf("exechead: line %d is empty", a).Error())
		check(errTooManyLines(a).Error(), fmt.Errorf("exechead: more than %d notification lines", a).Error())
		check(wrapLine(a, cause).Error(), fmt.Errorf("exechead: line %d: %w", a, cause).Error())
		check(errHeadTooLarge(a).Error(), fmt.Errorf("a head of %d bytes (the most is %d)", a, HeadLimit).Error())
		check(errLineOverCap(a).Error(), fmt.Errorf("exechead: a line of %d bytes is over the cap of %d", a, MaxLineBytes).Error())
		check(errSeq(a).Error(), fmt.Errorf("seq %d", a).Error())
		check(errPathTooLong(a).Error(), fmt.Errorf("a path of %d bytes (the most is %d)", a, PathMax-1).Error())
		check(errVersion(a).Error(), fmt.Errorf("version %d, want %d", a, Version).Error())
		check(errStep(a).Error(), fmt.Errorf("step %d", a).Error())
		check(errDescriptorCount(a).Error(), fmt.Errorf("%d descriptors arrived, want exactly 1", a).Error())
		for _, b := range []byte{0, 1, 0x0a, 'K', 'L', 0x7f, 0x80, 0xff} {
			check(errDataBytes(a, b).Error(), fmt.Errorf("%d data bytes arrived (first %#x), want exactly one 'L' or 'K'", a, b).Error())
		}
		for _, d := range []time.Duration{0, time.Nanosecond, 1500 * time.Millisecond, 90 * time.Minute, -time.Second, math.MaxInt64} {
			check(stuckText(a, d), fmt.Sprintf("exec by thread %d blocked in execve for over %s", a, d))
			check(errNoListener(d).Error(), fmt.Errorf("no listener within %s", d).Error())
		}
	}

	for _, s := range texts {
		check(errStatusNotEleven(s).Error(), fmt.Errorf("status %q is not one of the eleven", s).Error())
		check(errMayNotCarry(Status(s)).Error(), fmt.Errorf("a %s line may not carry dev, ino, head or sha256", Status(s)).Error())
		check(errCarries(Status(s)).Error(), fmt.Errorf("a %s line carries dev, ino, head or sha256", Status(s)).Error())
		check(errSyscall(s).Error(), fmt.Errorf("syscall %q", s).Error())
		check(errTgid([]byte(s)).Error(), fmt.Errorf("Tgid %q", []byte(s)).Error())
		check(errHead(errors.New(s)).Error(), fmt.Errorf("head: %v", errors.New(s)).Error())
		check(msgReceiverPanicked+panicText(s), fmt.Sprintf("the receiver panicked: %v", s))
	}
	check(errTgid(nil).Error(), fmt.Errorf("Tgid %q", []byte(nil)).Error())

	for _, p := range []struct {
		prefix string
		got    error
	}{
		{"exechead: line 1 (the header)", wrap(msgHeaderLine, cause)},
		{"exechead: writing the sidecar", wrap(msgWritingSidecar, cause)},
		{"exechead: socketpair", wrap(msgSocketpair, cause)},
		{"exechead: uname", wrap(msgUname, cause)},
		{"SO_RCVTIMEO", wrap(msgRcvTimeo, cause)},
		{"receiving the listener", wrap(msgReceivingListener, cause)},
		{"control message", wrap(msgControlMessage, cause)},
	} {
		check(p.got.Error(), fmt.Errorf("%s: %w", p.prefix, cause).Error())
	}

	for _, e := range []syscall.Errno{0, syscall.EINVAL, syscall.ENOSYS, 9999} {
		check(errNotifSizesCall(e).Error(), fmt.Errorf("exechead: seccomp(GET_NOTIF_SIZES): %v", e).Error())
	}

	// %+v of a struct with the same unexported fields as notifSizes, which
	// only exists on linux/amd64.
	type sizes struct{ notif, resp, data uint16 }
	for _, z := range []sizes{{}, {80, 24, 64}, {math.MaxUint16, 1, 0}} {
		got := sizesText(z.notif, z.resp, z.data)
		check(got, fmt.Sprintf("%+v", z))
		want := sizesText(1, 2, 3)
		check(errNotifSizesDiffer(got, want).Error(),
			fmt.Errorf("exechead: the kernel's seccomp notification sizes are %+v, this build hard-codes %+v", z, sizes{1, 2, 3}).Error())
	}
}

type stringer struct{ s string }

func (v stringer) String() string { return v.s }

type both struct{}

func (both) Error() string  { return "the error text" }
func (both) String() string { return "the string text" }

type panicky struct{}

func (panicky) Error() string { panic("boom") }

// TestPanicText: panicText matches %v for an error, a Stringer and a string
// (an error wins over a String method, as in fmt), and writes the fixed
// placeholder for anything else, including a method that panics.
func TestPanicText(t *testing.T) {
	var rerr error
	func() {
		defer func() { rerr, _ = recover().(error) }()
		var m map[string]int
		m["x"] = 1
	}()
	if rerr == nil {
		t.Fatal("no runtime error recovered")
	}
	for _, v := range []any{rerr, io.EOF, fs.ErrNotExist, stringer{"str"}, both{}, "a string", ""} {
		if got, want := panicText(v), fmt.Sprintf("%v", v); got != want {
			t.Errorf("panicText(%T) = %q, want %q", v, got, want)
		}
	}
	for _, v := range []any{42, 3.5, true, struct{}{}, []int{1}, (*int)(nil), panicky{}} {
		if got := panicText(v); got != msgPanicUnprintable {
			t.Errorf("panicText(%T) = %q, want the placeholder", v, got)
		}
	}
}

// TestWrapKeepsTheCause: wrap, like %w, leaves the cause reachable, while
// errHead (which was %v) does not.
func TestWrapKeepsTheCause(t *testing.T) {
	err := wrapLine(3, fs.ErrNotExist)
	if !errors.Is(err, fs.ErrNotExist) || errors.Unwrap(err) != fs.ErrNotExist {
		t.Fatal("wrap does not keep the cause")
	}
	var errno syscall.Errno
	if !errors.As(wrap(msgSocketpair, syscall.EMFILE), &errno) || errno != syscall.EMFILE {
		t.Fatal("errors.As does not reach the errno")
	}
	if errors.Unwrap(errHead(fs.ErrNotExist)) != nil {
		t.Fatal("errHead must not unwrap: the old message formatted the cause, it did not wrap it")
	}
}
