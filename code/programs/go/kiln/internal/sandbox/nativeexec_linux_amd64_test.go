//go:build linux && amd64

package sandbox

import (
	"bytes"
	"errors"
	"io"
	"os"
	"os/exec"
	"strings"
	"syscall"
	"testing"
	"time"
)

func TestNativeInitGateWaitsForRelease(t *testing.T) {
	var gate, ready [2]int
	openNativeTestPipe(t, &gate)
	defer closeNativeTestPipe(&gate)
	openNativeTestPipe(t, &ready)
	defer closeNativeTestPipe(&ready)

	done := make(chan error, 1)
	go func() { done <- waitNativeInitGateFDs(gate[0], ready[1]) }()
	var b [1]byte
	if err := readNativeTestByte(ready[0], &b); err != nil {
		t.Fatal(err)
	}
	if b[0] != nativeInitReady {
		t.Fatalf("ready byte = %q, want %q", b[0], nativeInitReady)
	}
	select {
	case err := <-done:
		t.Fatalf("gate returned before release: %v", err)
	default:
	}
	if _, err := syscall.Write(gate[1], []byte{nativeGateRelease}); err != nil {
		t.Fatal(err)
	}
	if err := <-done; err != nil {
		t.Fatal(err)
	}
	gate[0], ready[1] = -1, -1
}

func TestNativeInitGateEOFIsNotAuthorization(t *testing.T) {
	var gate, ready [2]int
	openNativeTestPipe(t, &gate)
	defer closeNativeTestPipe(&gate)
	openNativeTestPipe(t, &ready)
	defer closeNativeTestPipe(&ready)
	done := make(chan error, 1)
	go func() { done <- waitNativeInitGateFDs(gate[0], ready[1]) }()
	var b [1]byte
	if err := readNativeTestByte(ready[0], &b); err != nil {
		t.Fatal(err)
	}
	if err := syscall.Close(gate[1]); err != nil {
		t.Fatal(err)
	}
	gate[1] = -1
	if err := <-done; err == nil {
		t.Fatal("gate EOF was accepted as authorization")
	}
	gate[0], ready[1] = -1, -1
}

func openNativeTestPipe(t *testing.T, pipe *[2]int) {
	t.Helper()
	if err := syscall.Pipe2(pipe[:], syscall.O_CLOEXEC); err != nil {
		t.Fatal(err)
	}
}

func closeNativeTestPipe(pipe *[2]int) {
	for i := range pipe {
		if pipe[i] >= 0 {
			_ = syscall.Close(pipe[i])
			pipe[i] = -1
		}
	}
}

func readNativeTestByte(fd int, b *[1]byte) error {
	for {
		n, err := syscall.Read(fd, b[:])
		if err == syscall.EINTR {
			continue
		}
		if err != nil {
			return err
		}
		if n != 1 {
			return syscall.EIO
		}
		return nil
	}
}

func TestAtomicPidfdKillsAndWaitsExactChild(t *testing.T) {
	pidfd := -1
	pid, err := syscall.ForkExec("/bin/sleep", []string{"sleep", "60"}, &syscall.ProcAttr{
		Env:   []string{},
		Files: []uintptr{0, 1, 2},
		Sys:   &syscall.SysProcAttr{Setsid: true, PidFD: &pidfd},
	})
	if err != nil {
		if pidfd >= 0 {
			_ = syscall.Close(pidfd)
		}
		t.Fatalf("ForkExec with atomic CLONE_PIDFD failed: %v", err)
	}
	child := &nativeInitChild{pid: pid, pidfd: pidfd, aliveWrite: -1, gateWrite: -1, readyRead: -1}
	defer child.close()
	if err := verifyNativePidfd(pidfd); err != nil {
		_ = signalNativePidfd(pidfd, syscall.SIGKILL)
		_, _ = waitNativeInit(pid)
		t.Fatalf("verify atomic pidfd: %v", err)
	}
	status, err := killAndWaitNativeInit(child)
	if err != nil {
		t.Fatal(err)
	}
	if status != 128+uint8(syscall.SIGKILL) {
		t.Fatalf("terminal Wait4 status = %d, want %d", status, 128+uint8(syscall.SIGKILL))
	}
}

func TestMissingPidfdFailsClosed(t *testing.T) {
	if err := verifyNativePidfd(-1); err == nil {
		t.Fatal("missing atomic pidfd was accepted")
	}
}

func TestNativeReadyCancellationWaitsForReaderBeforeClosingItsFD(t *testing.T) {
	var ready [2]int
	openNativeTestPipe(t, &ready)
	defer closeNativeTestPipe(&ready)
	child := startNativeWaitTestChild(t, "/bin/sleep", "60")
	child.readyRead = ready[0]
	ready[0] = -1
	events := make(chan nativeControlEvent, 1)
	events <- nativeControlEvent{command: nativeCancelByte}
	type outcome struct {
		isReady   bool
		status    uint8
		cancelled bool
		err       error
	}
	done := make(chan outcome, 1)
	go func() {
		isReady, status, cancelled, err := waitNativeInitReady(child, events)
		done <- outcome{isReady, status, cancelled, err}
	}()
	deadline := time.NewTimer(5 * time.Second)
	ticker := time.NewTicker(5 * time.Millisecond)
	defer deadline.Stop()
	defer ticker.Stop()
	for {
		if err := signalNativePidfd(child.pidfd, 0); err == syscall.ESRCH {
			break
		}
		select {
		case <-ticker.C:
		case <-deadline.C:
			_ = signalNativePidfd(child.pidfd, syscall.SIGKILL)
			_, _ = waitNativeInit(child.pid)
			t.Fatal("pre-READY cancellation did not kill exact child")
		}
	}
	select {
	case out := <-done:
		t.Fatalf("ready reader was not joined before returning: %+v", out)
	default:
	}
	if err := syscall.Close(ready[1]); err != nil {
		t.Fatal(err)
	}
	ready[1] = -1
	out := <-done
	if out.err != nil || out.isReady || !out.cancelled || out.status != 128+uint8(syscall.SIGKILL) {
		t.Fatalf("pre-READY cancellation result = %+v", out)
	}
}

func TestNativeInvalidReadyFDReturnsErrorWithoutSlicePanic(t *testing.T) {
	var b [1]byte
	if _, err := readNativeFD(-1, b[:]); err == nil {
		t.Fatal("readNativeFD(-1) succeeded")
	}
}

func TestNativeAckFDClosedReaderStillKillsAndWaitsInit(t *testing.T) {
	var pipe [2]int
	openNativeTestPipe(t, &pipe)
	defer closeNativeTestPipe(&pipe)
	ack, err := duplicateNativeAckWriterFrom(pipe[1])
	if err != nil {
		t.Fatal(err)
	}
	defer ack.Close()
	if ack.Fd() <= 2 {
		t.Fatalf("ack descriptor %d is not private above stdio", ack.Fd())
	}
	if err := syscall.Close(pipe[0]); err != nil {
		t.Fatal(err)
	}
	pipe[0] = -1
	if err := syscall.Close(pipe[1]); err != nil {
		t.Fatal(err)
	}
	pipe[1] = -1
	child := startNativeWaitTestChild(t, "/bin/sleep", "60")
	status, waited, err := announceNativeInitParked(ack, child)
	if !errors.Is(err, syscall.EPIPE) || !waited || status != 128+uint8(syscall.SIGKILL) {
		t.Fatalf("lost parked frame: status=%d waited=%t err=%v", status, waited, err)
	}
}

func TestNativeClosedGateReportsFailureOnlyAfterExactWait(t *testing.T) {
	var gate [2]int
	openNativeTestPipe(t, &gate)
	defer closeNativeTestPipe(&gate)
	if err := syscall.Close(gate[0]); err != nil {
		t.Fatal(err)
	}
	gate[0] = -1
	child := startNativeWaitTestChild(t, "/bin/sleep", "60")
	child.gateWrite = gate[1]
	gate[1] = -1
	released, status, err := releaseNativeInitGate(child)
	if err != nil {
		t.Fatal(err)
	}
	if released || status != uint8(ExitFailure) {
		t.Fatalf("closed gate result released=%t status=%d", released, status)
	}
}

func TestNativeGateCloseErrorStillReportsFailureAfterWaitAndNeverReclosesFD(t *testing.T) {
	var gate [2]int
	openNativeTestPipe(t, &gate)
	defer closeNativeTestPipe(&gate)
	child := startNativeWaitTestChild(t, "/bin/sleep", "60")
	child.gateWrite = gate[1]
	gate[1] = -1
	var replacement int = -1
	closeWithError := func(fd int) error {
		if err := syscall.Close(fd); err != nil {
			return err
		}
		var err error
		replacement, err = syscall.Open("/dev/null", syscall.O_RDONLY|syscall.O_CLOEXEC, 0)
		if err != nil {
			return err
		}
		return syscall.EBADF
	}
	released, status, err := releaseNativeInitGateWithCloser(child, closeWithError)
	if err != nil {
		t.Fatal(err)
	}
	if released || status != uint8(ExitFailure) || child.gateWrite != -1 {
		t.Fatalf("gate close-error result released=%t status=%d gateFD=%d", released, status, child.gateWrite)
	}
	if replacement < 0 {
		t.Fatal("close hook did not install replacement descriptor")
	}
	defer syscall.Close(replacement)
	if _, _, errno := syscall.Syscall(syscall.SYS_FCNTL, uintptr(replacement), syscall.F_GETFD, 0); errno != 0 {
		t.Fatalf("replacement descriptor was closed during cleanup: %v", errno)
	}
	child.close()
	if _, _, errno := syscall.Syscall(syscall.SYS_FCNTL, uintptr(replacement), syscall.F_GETFD, 0); errno != 0 {
		t.Fatalf("child.close retried gate close and closed reused descriptor: %v", errno)
	}
}

func TestNativeSupervisorPipeSetupClosesBothStdinPipeEndsOnStdoutFailure(t *testing.T) {
	cmd := exec.Command("/bin/true")
	cmd.Stdout = io.Discard // force Cmd.StdoutPipe to fail after StdinPipe succeeds.
	fromParent, toParent, err := openNativeSupervisorPipes(cmd)
	if err == nil || fromParent != nil || toParent != nil {
		t.Fatalf("pipe setup = (%v, %v, %v), want both ends nil and error", fromParent, toParent, err)
	}
	if cmd.Stdin != nil {
		t.Fatalf("failed setup retained child stdin reader: %#v", cmd.Stdin)
	}

	// Directly retain both descriptor numbers and exercise the same cleanup
	// helper used by the failure path, proving neither pipe end remains open.
	other := exec.Command("/bin/true")
	parent, err := other.StdinPipe()
	if err != nil {
		t.Fatal(err)
	}
	parentFile := parent.(*os.File)
	parentFD := int(parentFile.Fd())
	childFile := other.Stdin.(*os.File)
	childFD := int(childFile.Fd())
	closeNativeSupervisorInput(other, parentFile)
	for name, fd := range map[string]int{"parent writer": parentFD, "Cmd child reader": childFD} {
		if _, _, errno := syscall.Syscall(syscall.SYS_FCNTL, uintptr(fd), syscall.F_GETFD, 0); errno != syscall.EBADF {
			t.Errorf("%s fd=%d remains open: errno=%v", name, fd, errno)
		}
	}
}

func TestNativeAuthorizedWaitCancelsExactInitOnControlAndCancelRace(t *testing.T) {
	for _, tc := range []struct {
		name           string
		event          nativeControlEvent
		close          bool
		wantCancelled  bool
		wantExitStatus uint8
	}{
		{name: "cancel kills exact child and waits", event: nativeControlEvent{command: nativeCancelByte}, wantCancelled: true, wantExitStatus: 128 + uint8(syscall.SIGKILL)},
		{name: "duplicate authorize fails closed", event: nativeControlEvent{command: nativeAuthorizeByte}, wantExitStatus: uint8(ExitFailure)},
		{name: "malformed control fails closed", event: nativeControlEvent{err: errors.New("malformed")}, wantExitStatus: uint8(ExitFailure)},
		{name: "control EOF kills exact child", close: true, wantCancelled: true, wantExitStatus: 128 + uint8(syscall.SIGKILL)},
	} {
		t.Run(tc.name, func(t *testing.T) {
			child := startNativeWaitTestChild(t, "/bin/sleep", "60")
			events := make(chan nativeControlEvent, 1)
			if tc.close {
				close(events)
			} else {
				events <- tc.event
			}
			status, cancelled, err := waitAuthorizedNativeInit(child, events)
			if err != nil {
				t.Fatal(err)
			}
			if cancelled != tc.wantCancelled || status != tc.wantExitStatus {
				t.Fatalf("wait result status=%d cancelled=%t", status, cancelled)
			}
		})
	}
	t.Run("cancel racing successful exit remains latched", func(t *testing.T) {
		child := startNativeWaitTestChild(t, "/bin/true")
		events := make(chan nativeControlEvent, 1)
		events <- nativeControlEvent{command: nativeCancelByte}
		status, cancelled, err := waitAuthorizedNativeInit(child, events)
		if err != nil {
			t.Fatal(err)
		}
		if !cancelled || (status != 0 && status != 128+uint8(syscall.SIGKILL)) {
			t.Fatalf("wait result status=%d cancelled=%t", status, cancelled)
		}
	})
}

func startNativeWaitTestChild(t *testing.T, executable string, args ...string) *nativeInitChild {
	t.Helper()
	pidfd := -1
	argv := append([]string{executable}, args...)
	pid, err := syscall.ForkExec(executable, argv, &syscall.ProcAttr{
		Env:   []string{},
		Files: []uintptr{0, 1, 2},
		Sys:   &syscall.SysProcAttr{Setsid: true, PidFD: &pidfd},
	})
	if err != nil {
		if pidfd >= 0 {
			_ = syscall.Close(pidfd)
		}
		t.Fatalf("ForkExec %s: %v", executable, err)
	}
	child := &nativeInitChild{pid: pid, pidfd: pidfd, aliveWrite: -1, gateWrite: -1, readyRead: -1}
	t.Cleanup(child.close)
	if err := verifyNativePidfd(child.pidfd); err != nil {
		_ = signalNativePidfd(child.pidfd, syscall.SIGKILL)
		_, _ = waitNativeInit(child.pid)
		t.Fatalf("verify atomic pidfd: %v", err)
	}
	return child
}

func TestNativeSupervisorFrameAndTerminalValidation(t *testing.T) {
	tests := []struct {
		name       string
		wire       []byte
		wantKinds  []nativeFrameByte
		wantErrors int
	}{
		{name: "ready then valid terminal", wire: []byte{byte(nativeFrameSupervisorReady), byte(nativeFrameTerminal), 0, 0}, wantKinds: []nativeFrameByte{nativeFrameSupervisorReady, nativeFrameTerminal}},
		{name: "truncated terminal", wire: []byte{byte(nativeFrameTerminal), 0}, wantErrors: 1},
		{name: "unknown frame", wire: []byte{0xff}, wantErrors: 1},
		{name: "duplicate byte after terminal", wire: []byte{byte(nativeFrameTerminal), 0, 0, byte(nativeFrameTerminal)}, wantErrors: 1},
		{name: "oversized ready flood", wire: []byte{1, 1, 1, 1, 1, 1}, wantKinds: []nativeFrameByte{1, 1, 1, 1, 1}, wantErrors: 1},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			frames := make(chan nativeSupervisorFrame, nativeMaxSupervisorBytes+1)
			done := make(chan struct{})
			go readNativeSupervisorFrames(bytes.NewReader(tt.wire), frames, done)
			<-done
			var kinds []nativeFrameByte
			errs := 0
			for frame := range frames {
				if frame.err != nil {
					errs++
				} else {
					kinds = append(kinds, frame.kind)
				}
			}
			if errs != tt.wantErrors || len(kinds) != len(tt.wantKinds) {
				t.Fatalf("frames=%v errors=%d, want kinds=%v errors=%d", kinds, errs, tt.wantKinds, tt.wantErrors)
			}
			for i := range kinds {
				if kinds[i] != tt.wantKinds[i] {
					t.Fatalf("frame kinds=%v, want %v", kinds, tt.wantKinds)
				}
			}
		})
	}
	terminal := nativeSupervisorFrame{kind: nativeFrameTerminal}
	for _, tt := range []struct {
		name                      string
		ready, parked, authorized bool
		cancelled                 bool
		exitCode                  uint8
		wantErr                   bool
	}{
		{name: "cancelled before parked", ready: true, cancelled: true},
		{name: "cancelled while parked", ready: true, parked: true, cancelled: true},
		{name: "pre-authorization failure", ready: true, exitCode: uint8(ExitFailure)},
		{name: "success after authorization", ready: true, parked: true, authorized: true},
		{name: "success before authorization", ready: true, wantErr: true},
		{name: "terminal before ready", wantErr: true},
		{name: "authorization without parked init", ready: true, authorized: true, wantErr: true},
	} {
		t.Run("terminal state/"+tt.name, func(t *testing.T) {
			frame := terminal
			frame.cancelled = tt.cancelled
			frame.exitCode = tt.exitCode
			err := validateNativeTerminalFrame(tt.ready, tt.parked, tt.authorized, frame)
			if (err != nil) != tt.wantErr {
				t.Fatalf("validation error = %v, wantErr %t", err, tt.wantErr)
			}
		})
	}
}

func TestNativeSpawnFailureClassification(t *testing.T) {
	for _, tt := range []struct {
		name          string
		forkAttempted bool
		trusted       bool
	}{
		{name: "pipe setup before ForkExec", trusted: true},
		{name: "ForkExec error path is unknown", forkAttempted: true, trusted: false},
	} {
		t.Run(tt.name, func(t *testing.T) {
			err := &nativeSpawnError{forkAttempted: tt.forkAttempted, err: errors.New("fixture")}
			if got := nativeSpawnFailureIsTrustedPreSpawn(err); got != tt.trusted {
				t.Fatalf("trusted pre-spawn = %t, want %t", got, tt.trusted)
			}
		})
	}
	if nativeSpawnFailureIsTrustedPreSpawn(errors.New("unclassified error")) {
		t.Fatal("unclassified spawn error was treated as trusted refusal")
	}
}

func TestNativeControlReaderCapsCommandsAndRejectsDuplicatesByState(t *testing.T) {
	events, ready := readNativeControl(bytes.NewReader([]byte{nativeCancelByte, nativeAuthorizeByte, nativeAuthorizeByte}))
	<-ready
	for _, want := range []nativeControlEvent{
		{command: nativeCancelByte},
		{command: nativeAuthorizeByte},
	} {
		if got := <-events; got != want {
			t.Fatalf("control event = %+v, want %+v", got, want)
		}
	}
	last := <-events
	if last.err == nil || !strings.Contains(last.err.Error(), "two-command control bound") {
		t.Fatalf("third control command was not rejected: %+v", last)
	}
}
