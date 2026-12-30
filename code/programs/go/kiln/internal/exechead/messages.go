package exechead

// messages.go -- every sentence the exechead package writes, in one place.
//
// KILN18 §3.5.1 keeps kiln off the fmt package (issue #21842): its verbs
// read struct fields and call methods through reflection, which is more
// authority than a message needs.  So the words live here as constants,
// and small builders join them to the values with strconv, hex and +.
//
// Each builder writes exactly the bytes the fmt call it replaced wrote:
//
//	verb       value           replacement
//	----       -----           -----------
//	%d         int             strconv.Itoa
//	%d         int64           strconv.FormatInt(v, 10)
//	%q         string, []byte  strconv.Quote
//	%s         Status          string(s)      (Status has no String method)
//	%s         time.Duration   d.String()
//	%v         error           err.Error()    (syscall.Errno included)
//	%#x        byte            "0x" + strconv.FormatUint(v, 16)
//	%+v        notifSizes      sizesText      ("{notif:1 resp:2 data:3}")
//	%w         error           prefixedError  (same text, and Unwrap)
//
// TestMessagesMatchTheFmtOutput keeps each old fmt call and checks it
// against its builder, byte for byte.
//
// The one place the bytes can differ is a recovered panic value: see
// panicText.  Keeping every sentence here is also what a translation would
// start from.

import (
	"errors"
	"strconv"
	"time"
)

// The words.  Each constant is the literal text around one value.
const (
	msgPrefix = "exechead: "
	msgSep    = ": "

	msgFileIs         = msgPrefix + "the file is "
	msgOverCap        = " bytes, over the cap of "
	msgLine           = msgPrefix + "line "
	msgIsEmpty        = " is empty"
	msgIs             = " is "
	msgHeaderLine     = msgPrefix + "line 1 (the header)"
	msgMoreThan       = msgPrefix + "more than "
	msgNotifLines     = " notification lines"
	msgBelongsToStep  = "the file belongs to step "
	msgNot            = ", not "
	msgSeqIs          = "seq is "
	msgWantGap        = " (a gap, a repeat or a reorder)"
	msgWant           = ", want "
	msgStatus         = "status "
	msgNotEleven      = " is not one of the eleven"
	msgA              = "a "
	msgMayNotCarry    = " line may not carry dev, ino, head or sha256"
	msgCarries        = " line carries dev, ino, head or sha256"
	msgHead           = "head: "
	msgHeadOf         = "a head of "
	msgBytesTheMost   = " bytes (the most is "
	msgCloseParen     = ")"
	msgLineOf         = msgPrefix + "a line of "
	msgBytesOverCap   = " bytes is over the cap of "
	msgSeq            = "seq "
	msgTid            = "tid "
	msgTgidComma      = ", tgid "
	msgSyscall        = "syscall "
	msgPathOf         = "a path of "
	msgVersion        = "version "
	msgStep           = "step "
	msgWritingSidecar = msgPrefix + "writing the sidecar"

	msgTgidQuoted     = "Tgid "
	msgNotifSizesCall = msgPrefix + "seccomp(GET_NOTIF_SIZES): "
	msgSizesDiffer    = msgPrefix + "the kernel's seccomp notification sizes are "
	msgHardCodes      = ", this build hard-codes "
	msgSizesNotif     = "{notif:"
	msgSizesResp      = " resp:"
	msgSizesData      = " data:"
	msgSizesClose     = "}"

	msgSocketpair        = msgPrefix + "socketpair"
	msgUname             = msgPrefix + "uname"
	msgNoListener        = "no listener within "
	msgRcvTimeo          = "SO_RCVTIMEO"
	msgReceivingListener = "receiving the listener"
	msgDescriptors       = " descriptors arrived, want exactly 1"
	msgDataBytes         = " data bytes arrived (first "
	msgWantLK            = "), want exactly one 'L' or 'K'"
	msgHexPrefix         = "0x"
	msgControlMessage    = "control message"
	msgReadingTgid       = "reading the thread group of "
	msgExecByThread      = "exec by thread "
	msgBlockedFor        = " blocked in execve for over "

	msgReceiverPanicked  = "the receiver panicked: "
	msgProcessorPanicked = "the processor panicked: "
	msgPollerPanicked    = "a poller panicked: "
	msgWatchdogPanicked  = "the watchdog panicked: "

	// msgPanicUnprintable stands in for a panic value that panicText will
	// not render: see there.
	msgPanicUnprintable = "(a panic value that is not an error, a Stringer or a string)"
)

// prefixedError is "<prefix>: <cause>", the text fmt.Errorf("%s: %w")
// wrote, and like that error it unwraps to the cause, so errors.Is and
// errors.As still reach it.  Every caller has already checked that the
// cause is not nil.
type prefixedError struct {
	prefix string
	err    error
}

func (e *prefixedError) Error() string { return e.prefix + msgSep + e.err.Error() }
func (e *prefixedError) Unwrap() error { return e.err }

// wrap is fmt.Errorf(prefix + ": %w", err).
func wrap(prefix string, err error) error { return &prefixedError{prefix: prefix, err: err} }

// --- decode.go -------------------------------------------------------------

func errFileTooLarge(size int, limit int64) error {
	return errors.New(msgFileIs + strconv.Itoa(size) + msgOverCap + strconv.FormatInt(limit, 10))
}

func errLineEmpty(n int) error { return errors.New(msgLine + strconv.Itoa(n) + msgIsEmpty) }

func errLineTooLong(n, size int) error {
	return errors.New(msgLine + strconv.Itoa(n) + msgIs + strconv.Itoa(size) + msgOverCap + strconv.Itoa(MaxLineBytes))
}

func errTooManyLines(limit int) error {
	return errors.New(msgMoreThan + strconv.Itoa(limit) + msgNotifLines)
}

func wrapLine(n int, err error) error { return wrap(msgLine+strconv.Itoa(n), err) }

func errOtherStep(got, want int) error {
	return errors.New(msgBelongsToStep + strconv.Itoa(got) + msgNot + strconv.Itoa(want))
}

func errSeqGap(got, want int) error {
	return errors.New(msgSeqIs + strconv.Itoa(got) + msgWant + strconv.Itoa(want) + msgWantGap)
}

// errStatusNotEleven takes text already passed through clip.
func errStatusNotEleven(clipped string) error {
	return errors.New(msgStatus + strconv.Quote(clipped) + msgNotEleven)
}

func errMayNotCarry(s Status) error { return errors.New(msgA + string(s) + msgMayNotCarry) }

func errCarries(s Status) error { return errors.New(msgA + string(s) + msgCarries) }

// errHead was "head: %v": the cause's text, not the cause itself, so it
// does not unwrap.
func errHead(err error) error { return errors.New(msgHead + err.Error()) }

func errHeadTooLarge(size int) error {
	return errors.New(msgHeadOf + strconv.Itoa(size) + msgBytesTheMost + strconv.Itoa(HeadLimit) + msgCloseParen)
}

// --- writer.go -------------------------------------------------------------

func errLineOverCap(size int) error {
	return errors.New(msgLineOf + strconv.Itoa(size) + msgBytesOverCap + strconv.Itoa(MaxLineBytes))
}

func errSeq(seq int) error { return errors.New(msgSeq + strconv.Itoa(seq)) }

func errTidTgid(tid, tgid int) error {
	return errors.New(msgTid + strconv.Itoa(tid) + msgTgidComma + strconv.Itoa(tgid))
}

// errSyscall takes text already passed through clip.
func errSyscall(clipped string) error { return errors.New(msgSyscall + strconv.Quote(clipped)) }

func errPathTooLong(size int) error {
	return errors.New(msgPathOf + strconv.Itoa(size) + msgBytesTheMost + strconv.Itoa(PathMax-1) + msgCloseParen)
}

func errVersion(v int) error {
	return errors.New(msgVersion + strconv.Itoa(v) + msgWant + strconv.Itoa(Version))
}

func errStep(step int) error { return errors.New(msgStep + strconv.Itoa(step)) }

// --- kernel_linux_amd64.go -------------------------------------------------

// errTgid is fmt's %q of the bytes after "Tgid:", which quotes them as a
// string.
func errTgid(rest []byte) error { return errors.New(msgTgidQuoted + strconv.Quote(string(rest))) }

// errNotifSizesCall: %v of a syscall.Errno is its Error text.
func errNotifSizesCall(e error) error { return errors.New(msgNotifSizesCall + e.Error()) }

// sizesText is %+v of notifSizes{notif, resp, data}.  It takes the three
// fields, not the struct, because notifSizes exists only on linux/amd64
// and this file builds everywhere.
func sizesText(notif, resp, data uint16) string {
	return msgSizesNotif + strconv.FormatUint(uint64(notif), 10) +
		msgSizesResp + strconv.FormatUint(uint64(resp), 10) +
		msgSizesData + strconv.FormatUint(uint64(data), 10) + msgSizesClose
}

// errNotifSizesDiffer takes the two sizes already rendered by sizesText.
func errNotifSizesDiffer(got, want string) error {
	return errors.New(msgSizesDiffer + got + msgHardCodes + want)
}

// --- supervisor_linux_amd64.go ---------------------------------------------

func errNoListener(d time.Duration) error { return errors.New(msgNoListener + d.String()) }

func errDescriptorCount(n int) error { return errors.New(strconv.Itoa(n) + msgDescriptors) }

// errDataBytes: %#x of a byte is "0x" and the lowercase hex digits with no
// padding, so 0 is "0x0" and 0x0a is "0xa".
func errDataBytes(n int, first byte) error {
	return errors.New(strconv.Itoa(n) + msgDataBytes + msgHexPrefix + strconv.FormatUint(uint64(first), 16) + msgWantLK)
}

func readingTgidText(tid int, err error) string {
	return msgReadingTgid + strconv.Itoa(tid) + msgSep + err.Error()
}

func stuckText(tid int, d time.Duration) string {
	return msgExecByThread + strconv.Itoa(tid) + msgBlockedFor + d.String()
}

// panicText renders a recovered panic value for a diagnostic.  It matches
// fmt's %v for the values a panic carries in practice, checked in the
// order fmt checks them:
//
//   - an error (every runtime panic is a runtime.Error): its Error text;
//   - a value with a String method: its String text;
//   - a string: the string itself.
//
// Anything else (a number, a struct, a nil pointer...) gets the fixed
// msgPanicUnprintable, where fmt would have printed the value.  So does a
// value whose Error or String method itself panics: fmt would print
// "%!v(PANIC=...)" there.  panicText recovers instead, because it runs
// inside a recover handler already, and a second panic there would kill
// the process rather than degrade the step.
func panicText(r any) (text string) {
	defer func() {
		if recover() != nil {
			text = msgPanicUnprintable
		}
	}()
	switch v := r.(type) {
	case error:
		return v.Error()
	case interface{ String() string }:
		return v.String()
	case string:
		return v
	}
	return msgPanicUnprintable
}
