//go:build linux && amd64

package sandbox

import (
	"errors"
	"fmt"
	"syscall"
	"testing"
)

// TestErrnoMessagesMatchFmt: the kernel's own error values, which most of
// sandbox_linux_amd64.go's %v sites pass, written as fmt wrote them.  An
// Errno fmt printed with %v went through its Error method, as causeText
// does, including a number the table has no name for.
func TestErrnoMessagesMatchFmt(t *testing.T) {
	for _, e := range []syscall.Errno{syscall.EBADF, syscall.EINVAL, syscall.ENOSYS, syscall.EPERM, syscall.Errno(0), syscall.Errno(4095), syscall.Errno(^uintptr(0))} {
		for _, c := range []struct{ got, want error }{
			{withCause(msgRootCloexec, e), fmt.Errorf("cannot mark the root's descriptors close-on-exec: %v", e)},
			{withCause(msgUnshareFS, e), fmt.Errorf("unshare(CLONE_FS): %v", e)},
			{withCause(msgCallerCloexec, e), fmt.Errorf("cannot mark caller descriptors close-on-exec before native supervisor: %v", e)},
			{withCause(msgExecP+"--stdout-fd 5"+msgFGetfl, e), fmt.Errorf("sandbox-exec: %s: F_GETFL: %v", "--stdout-fd 5", e)},
			{errFcntl(7, e), fmt.Errorf("fcntl %d: %v", 7, e)},
			{errCapbsetDrop(40, e), fmt.Errorf("PR_CAPBSET_DROP %d: %v", uintptr(40), e)},
			{wrap(msgPidfdFailed, e), fmt.Errorf("atomic pidfd validation failed: %w", e)},
			{errExec("cc", e), fmt.Errorf("exec %q: %w", "cc", e)},
		} {
			if c.got.Error() != c.want.Error() {
				t.Errorf("got  %q\nwant %q", c.got, c.want)
			}
		}
	}
	// The status waitNativeInit writes with %#x is a WaitStatus as uint32.
	for _, ws := range []syscall.WaitStatus{0, 0x7f, 0x137f, 0xffff, syscall.WaitStatus(^uint32(0))} {
		got := errWait4Nonterminal(1, uint32(ws)).Error()
		want := fmt.Errorf("Wait4 returned a nonterminal status for init %d: %#x", 1, uint32(ws)).Error()
		if got != want {
			t.Errorf("got  %q\nwant %q", got, want)
		}
	}
}

// TestWrappedCauseReachableEndToEnd: a real %w call path still hands its
// cause to errors.Is.  execStep with no PATH has no candidate to try, so it
// execs nothing and returns its "exec %q: %w" error around ENOENT; the
// native init gate, given a descriptor that is not open, wraps the write's
// EBADF.
func TestWrappedCauseReachableEndToEnd(t *testing.T) {
	err := execStep([]string{"kiln-no-such-command"}, nil)
	if err == nil || err.Error() != `exec "kiln-no-such-command": no such file or directory` {
		t.Fatalf("execStep: %v", err)
	}
	if !errors.Is(err, syscall.ENOENT) {
		t.Errorf("execStep's error %q no longer reaches ENOENT", err)
	}
	var errno syscall.Errno
	if !errors.As(err, &errno) || errno != syscall.ENOENT {
		t.Errorf("execStep's error %q: errors.As(Errno) = %v", err, errno)
	}

	// A descriptor number far past any open one: the ready write fails.
	const closed = 1 << 20
	err = waitNativeInitGateFDs(closed, closed)
	if err == nil || err.Error() != "native init could not report ready: bad file descriptor" {
		t.Fatalf("waitNativeInitGateFDs: %v", err)
	}
	if !errors.Is(err, syscall.EBADF) {
		t.Errorf("waitNativeInitGateFDs's error %q no longer reaches EBADF", err)
	}

	// And a %v site on the same platform still does not wrap: a liveness
	// check of a closed descriptor.
	err = checkPipeAlive(closed)
	if err == nil || err.Error() != "liveness pipe: bad file descriptor" {
		t.Fatalf("checkPipeAlive: %v", err)
	}
	if errors.Is(err, syscall.EBADF) || errors.Unwrap(err) != nil {
		t.Errorf("checkPipeAlive's %%v error %q became reachable", err)
	}
}
