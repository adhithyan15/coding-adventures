//go:build linux && amd64

package main

import (
	"context"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"syscall"
	"testing"
	"time"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/sandbox"
)

const (
	nativeTestReady  = byte(1)
	nativeTestParked = byte(2)
	nativeTestRefuse = byte(3)
	nativeTestDone   = byte(4)
	nativeTestCancel = byte('C')
	nativeTestAuth   = byte('A')
)

const (
	nativeParentDeathDriverTestCommand = "test-native-parent-death-driver"
	nativePreReadyTestArgvLiteral      = "--test-native-pause-before-ready"
	nativePreReadyTestScript           = `: native pre-ready fixture; printf entered > "$1"; exec sleep 60`
	nativeParentDeathTestArgvLiteral   = "--test-native-parent-death"
	nativeParentDeathTestScript        = `setsid flock -x "$1" sh -c 'printf entered > "$1"; exec sleep 60' sh "$2" & wait`
)

type nativeStepOutcome struct {
	result sandbox.NativeStepResult
	err    error
}

func isNativeSupervisorTestMode(args []string) bool {
	return len(args) > 7 && strings.HasPrefix(args[7], "test-native-")
}

// runNativeSupervisorTestHelper is only compiled into the Go test binary. It
// supplies deterministic transport barriers for the parent API tests without
// adding a production bypass to the native supervisor command.
func runNativeSupervisorTestHelper(args []string) int {
	if len(args) < 8 {
		return 90
	}
	mode := args[5]
	writeMarker := func(name, value string) bool {
		return publishNativeTestFile(filepath.Join(".", name), []byte(value)) == nil
	}
	write := func(b ...byte) bool {
		n, err := os.Stdout.Write(b)
		return err == nil && n == len(b)
	}
	readControl := func() (byte, error) {
		var b [1]byte
		_, err := io.ReadFull(os.Stdin, b[:])
		return b[0], err
	}
	waitRelease := func(name, value string) bool {
		ticker := time.NewTicker(5 * time.Millisecond)
		defer ticker.Stop()
		timeout := time.NewTimer(10 * time.Second)
		defer timeout.Stop()
		for {
			if got, err := os.ReadFile(filepath.Join(".", name)); err == nil && string(got) == value {
				return true
			}
			select {
			case <-ticker.C:
			case <-timeout.C:
				return false
			}
		}
	}
	checkNoEarlyControl := func() bool {
		var readSet syscall.FdSet
		readSet.Bits[0] = 1
		timeout := syscall.Timeval{}
		n, err := syscall.Select(1, &readSet, nil, nil, &timeout)
		return err == nil && n == 0
	}

	switch mode {
	case "test-native-before-ready-refusal", "test-native-before-ready-cancel-terminal":
		if !writeMarker("native-test-started", "started") {
			return 91
		}
		command, err := readControl()
		if err != nil || command != nativeTestCancel {
			return 92
		}
		if !write(nativeTestReady) {
			return 93
		}
		if mode == "test-native-before-ready-refusal" {
			if !write(nativeTestRefuse) {
				return 94
			}
			return 0
		}
		return boolStatus(write(nativeTestDone, 137, 1))

	case "test-native-fd-sentinel":
		if len(args) < 8 || nativeTestHasFDForPath(args[7]) {
			return 107
		}
		if !write(nativeTestReady, nativeTestRefuse) {
			return 108
		}
		return 0

	case "test-native-cancel-write-closed-refusal":
		if !write(nativeTestReady) {
			return 109
		}
		if !writeMarker("native-test-control-pipe-id", nativeTestPipeIdentity(os.Stdin)) {
			return 110
		}
		_ = os.Stdin.Close() // force the parent's later CANCEL write to EPIPE.
		if !writeMarker("native-test-control-closed", "closed") || !waitRelease("native-test-release", "terminal") {
			return 111
		}
		if !write(nativeTestRefuse) {
			return 112
		}
		return 0

	case "test-native-cancel-write-closed-terminal":
		if !write(nativeTestReady) || !writeMarker("native-test-ready", "ready") || !waitRelease("native-test-release", "park") {
			return 112
		}
		if !checkNoEarlyControl() || !write(nativeTestParked) {
			return 113
		}
		command, err := readControl()
		if err != nil || command != nativeTestAuth {
			return 114
		}
		if !writeMarker("native-test-control-pipe-id", nativeTestPipeIdentity(os.Stdin)) {
			return 115
		}
		_ = os.Stdin.Close() // after AUTH, cancellation can race a valid terminal ack.
		if !writeMarker("native-test-control-closed", "closed") || !waitRelease("native-test-release", "terminal") {
			return 116
		}
		if !write(nativeTestDone, 0, 0) {
			return 117
		}
		return 0

	case "test-native-oversized-frame":
		if !write(nativeTestReady, nativeTestReady, nativeTestReady, nativeTestReady, nativeTestReady, nativeTestReady) {
			return 95
		}
		return 0

	case "test-native-parked-success", "test-native-cancel-v-success", "test-native-lost-ack", "test-native-truncated-ack", "test-native-out-of-order-success", "test-native-trailing-frame":
		if mode == "test-native-out-of-order-success" {
			if !write(nativeTestReady, nativeTestDone, 0, 0) {
				return 95
			}
			return 0
		}
		if !write(nativeTestReady) || !writeMarker("native-test-ready", "ready") || !waitRelease("native-test-release", "park") {
			return 96
		}
		if !checkNoEarlyControl() {
			return 97
		}
		if !write(nativeTestParked) {
			return 98
		}
		command, err := readControl()
		if err != nil || command != nativeTestAuth {
			return 99
		}
		if mode == "test-native-lost-ack" {
			return 0
		}
		if mode == "test-native-truncated-ack" {
			if !write(nativeTestDone) {
				return 100
			}
			return 0
		}
		if mode == "test-native-trailing-frame" {
			if !write(nativeTestDone, 0, 0, nativeTestDone) {
				return 101
			}
			return 0
		}
		if !writeMarker("native-test-authorized", "authorized") {
			return 102
		}
		if mode == "test-native-cancel-v-success" {
			command, err = readControl()
			if err != nil || command != nativeTestCancel {
				return 103
			}
		} else if !waitRelease("native-test-release", "terminal") {
			return 104
		}
		return boolStatus(write(nativeTestDone, 0, 0))
	default:
		return 105
	}
}

func nativeTestHasFDForPath(path string) bool {
	want, err := os.Stat(path)
	if err != nil {
		return false
	}
	wantStat, ok := want.Sys().(*syscall.Stat_t)
	if !ok {
		return false
	}
	entries, err := os.ReadDir("/proc/self/fd")
	if err != nil {
		return false
	}
	for _, entry := range entries {
		st, err := os.Stat(filepath.Join("/proc/self/fd", entry.Name()))
		if err != nil {
			continue
		}
		got, ok := st.Sys().(*syscall.Stat_t)
		if ok && got.Dev == wantStat.Dev && got.Ino == wantStat.Ino {
			return true
		}
	}
	return false
}

func boolStatus(ok bool) int {
	if ok {
		return 0
	}
	return 106
}

func runNativePreReadyInitTestHook(args []string) (int, bool) {
	separator := -1
	for i, arg := range args {
		if arg == "--" {
			separator = i
			break
		}
	}
	if separator < 0 || len(args) <= separator+7 ||
		args[separator+1] != "sh" || args[separator+2] != "-c" ||
		args[separator+3] != nativePreReadyTestScript || args[separator+4] != nativePreReadyTestArgvLiteral {
		return 0, false
	}
	runtime.LockOSThread()
	if syscall.Getpid() != 1 || syscall.Gettid() != 1 {
		return 120, true
	}
	markerPath, barrierPath := args[separator+6], args[separator+7]
	fd, err := syscall.Open(barrierPath, syscall.O_RDWR|syscall.O_CLOEXEC, 0)
	if err != nil {
		return 121, true
	}
	defer syscall.Close(fd)
	if err := syscall.Flock(fd, syscall.LOCK_EX|syscall.LOCK_NB); err == nil {
		_ = syscall.Flock(fd, syscall.LOCK_UN)
		return 122, true // the test parent did not hold the barrier as intended.
	} else if err != syscall.EWOULDBLOCK && err != syscall.EAGAIN {
		return 123, true
	}
	if err := publishNativeTestFile(markerPath, []byte("pid1-paused-before-ready")); err != nil {
		return 124, true
	}
	for {
		err = syscall.Flock(fd, syscall.LOCK_EX)
		if err == syscall.EINTR {
			continue
		}
		if err != nil {
			return 125, true
		}
		return 126, true // cleanup release is a failure, never a fake cancellation.
	}
}

func nativeTestPipeIdentity(file *os.File) string {
	var stat syscall.Stat_t
	if err := syscall.Fstat(int(file.Fd()), &stat); err != nil {
		return "invalid"
	}
	return fmt.Sprintf("%d:%d", stat.Dev, stat.Ino)
}

func parseNativeTestPipeIdentity(value string) (uint64, uint64, error) {
	parts := strings.Split(value, ":")
	if len(parts) != 2 {
		return 0, 0, fmt.Errorf("invalid pipe identity %q", value)
	}
	dev, err := strconv.ParseUint(parts[0], 10, 64)
	if err != nil {
		return 0, 0, err
	}
	ino, err := strconv.ParseUint(parts[1], 10, 64)
	if err != nil {
		return 0, 0, err
	}
	return dev, ino, nil
}

func nativeTestHasPipeIdentity(dev, ino uint64) (bool, error) {
	entries, err := os.ReadDir("/proc/self/fd")
	if err != nil {
		return false, err
	}
	for _, entry := range entries {
		fd, err := strconv.Atoi(entry.Name())
		if err != nil {
			continue
		}
		var stat syscall.Stat_t
		if err := syscall.Fstat(fd, &stat); err != nil {
			continue // the descriptor may have closed since readdir.
		}
		if uint64(stat.Dev) == dev && stat.Ino == ino {
			return true, nil
		}
	}
	return false, nil
}

func waitNativeTestPipeIdentity(t *testing.T, dev, ino uint64, wantPresent bool) {
	t.Helper()
	ticker := time.NewTicker(5 * time.Millisecond)
	defer ticker.Stop()
	timeout := time.NewTimer(10 * time.Second)
	defer timeout.Stop()
	for {
		present, err := nativeTestHasPipeIdentity(dev, ino)
		if err != nil {
			t.Fatalf("inspect native control pipe identity: %v", err)
		}
		if present == wantPresent {
			return
		}
		select {
		case <-ticker.C:
		case <-timeout.C:
			t.Fatalf("control pipe identity present=%t, want %t", present, wantPresent)
		}
	}
}

func publishNativeTestFile(path string, data []byte) error {
	tmp, err := os.CreateTemp(filepath.Dir(path), ".native-test-marker-*")
	if err != nil {
		return err
	}
	tmpPath := tmp.Name()
	defer os.Remove(tmpPath)
	if _, err := tmp.Write(data); err != nil {
		_ = tmp.Close()
		return err
	}
	if err := tmp.Close(); err != nil {
		return err
	}
	return os.Rename(tmpPath, path)
}

func runNativeParentDeathDriver(args []string) int {
	if len(args) != 6 {
		return 125
	}
	runner, err := os.Executable()
	if err != nil {
		return 126
	}
	workspace, lockPath, toolMarker, completionPath := args[2], args[3], args[4], args[5]
	result, runErr := sandbox.RunNativeStep(context.Background(), sandbox.NativeStepRequest{
		RunnerPath: runner, ConfigPath: args[0], ConfigSHA256: args[1],
		Action: "pkg", Workspace: workspace,
		Argv: []string{"sh", "-c", nativeParentDeathTestScript, nativeParentDeathTestArgvLiteral, lockPath, toolMarker},
	})
	_ = publishNativeTestFile(completionPath, []byte(fmt.Sprintf("%+v %v", result, runErr)))
	return 0
}

func runNativeParentDeathSupervisorHook(args []string, stderr io.Writer) int {
	status := sandbox.RunNativeSupervisor(args, stderr)
	childState := nativeSupervisorNoChildrenState()
	_ = publishNativeTestFile("native-supervisor-returned", []byte(childState))
	if !waitNativeSupervisorRelease() {
		return 127
	}
	_ = publishNativeTestFile("native-supervisor-finished", []byte("finished"))
	return status
}

func isNativeParentDeathSupervisor(args []string) bool {
	return len(args) > 10 && args[5] == "pkg" && args[6] == "--" &&
		args[7] == "sh" && args[8] == "-c" && args[9] == nativeParentDeathTestScript && args[10] == nativeParentDeathTestArgvLiteral
}

func nativeSupervisorNoChildrenState() string {
	for {
		pid, err := syscall.Wait4(-1, nil, syscall.WNOHANG, nil)
		if err == syscall.EINTR {
			continue
		}
		if err == syscall.ECHILD {
			return "ECHILD"
		}
		if err != nil {
			return "ERROR:" + err.Error()
		}
		if pid == 0 {
			return "PID0"
		}
		return "PID:" + strconv.Itoa(pid)
	}
}

func waitNativeSupervisorRelease() bool {
	ticker := time.NewTicker(5 * time.Millisecond)
	defer ticker.Stop()
	timeout := time.NewTimer(30 * time.Second)
	defer timeout.Stop()
	for {
		if got, err := os.ReadFile("native-supervisor-release"); err == nil && string(got) == "release" {
			return true
		}
		select {
		case <-ticker.C:
		case <-timeout.C:
			return false
		}
	}
}

func nativeProtocolRequest(t *testing.T, workspace, action string) sandbox.NativeStepRequest {
	t.Helper()
	runner, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	return sandbox.NativeStepRequest{
		RunnerPath: runner, ConfigPath: filepath.Join(workspace, "unused-config.json"),
		ConfigSHA256: strings.Repeat("0", 64), Action: action, Workspace: workspace,
		Argv: []string{"true"},
	}
}

func waitNativeTestMarker(t *testing.T, workspace, name, want string, done <-chan nativeStepOutcome) {
	t.Helper()
	ticker := time.NewTicker(5 * time.Millisecond)
	defer ticker.Stop()
	timeout := time.NewTimer(10 * time.Second)
	defer timeout.Stop()
	for {
		if got, err := os.ReadFile(filepath.Join(workspace, name)); err == nil && string(got) == want {
			return
		}
		select {
		case <-ticker.C:
		case outcome := <-done:
			t.Fatalf("step ended before marker %s=%q: result %+v, error %v", name, want, outcome.result, outcome.err)
		case <-timeout.C:
			t.Fatalf("timed out waiting for %s=%q", name, want)
		}
	}
}

func writeNativeTestRelease(t *testing.T, workspace, value string) {
	t.Helper()
	if err := os.WriteFile(filepath.Join(workspace, "native-test-release"), []byte(value), 0o600); err != nil {
		t.Fatal(err)
	}
}

func TestSandboxNativeParentCancelsBeforeReadyWithoutAuthorization(t *testing.T) {
	workspace := t.TempDir()
	req := nativeProtocolRequest(t, workspace, "test-native-before-ready-refusal")
	ctx, cancel := context.WithCancel(context.Background())
	done := make(chan nativeStepOutcome, 1)
	go func() {
		result, err := sandbox.RunNativeStep(ctx, req)
		done <- nativeStepOutcome{result, err}
	}()
	waitNativeTestMarker(t, workspace, "native-test-started", "started", done)
	cancel()
	outcome := <-done
	if !errors.Is(outcome.err, sandbox.ErrNativeStepCancelled) || !outcome.result.Cancelled || !outcome.result.Refused || !outcome.result.Quiescent || outcome.result.Spawned {
		t.Fatalf("pre-ready cancel outcome = %+v, %v", outcome.result, outcome.err)
	}
}

func TestSandboxNativeParentAcceptsCancelledTerminalBeforeAuthorization(t *testing.T) {
	workspace := t.TempDir()
	req := nativeProtocolRequest(t, workspace, "test-native-before-ready-cancel-terminal")
	ctx, cancel := context.WithCancel(context.Background())
	done := make(chan nativeStepOutcome, 1)
	go func() {
		result, err := sandbox.RunNativeStep(ctx, req)
		done <- nativeStepOutcome{result, err}
	}()
	waitNativeTestMarker(t, workspace, "native-test-started", "started", done)
	cancel()
	outcome := <-done
	if !errors.Is(outcome.err, sandbox.ErrNativeStepCancelled) || !outcome.result.Cancelled || !outcome.result.Quiescent || !outcome.result.Spawned {
		t.Fatalf("pre-authorization terminal outcome = %+v, %v", outcome.result, outcome.err)
	}
}

func TestSandboxNativeParentEmitsAuthorizationOnlyAfterParked(t *testing.T) {
	workspace := t.TempDir()
	req := nativeProtocolRequest(t, workspace, "test-native-parked-success")
	done := make(chan nativeStepOutcome, 1)
	go func() {
		result, err := sandbox.RunNativeStep(context.Background(), req)
		done <- nativeStepOutcome{result, err}
	}()
	waitNativeTestMarker(t, workspace, "native-test-ready", "ready", done)
	writeNativeTestRelease(t, workspace, "park")
	waitNativeTestMarker(t, workspace, "native-test-authorized", "authorized", done)
	writeNativeTestRelease(t, workspace, "terminal")
	outcome := <-done
	if outcome.err != nil || !outcome.result.Spawned || !outcome.result.Quiescent || outcome.result.Cancelled || outcome.result.ExitCode != 0 {
		t.Fatalf("authorized success outcome = %+v, %v", outcome.result, outcome.err)
	}
}

func TestSandboxNativeParentCancellationWinsTerminalSuccess(t *testing.T) {
	workspace := t.TempDir()
	req := nativeProtocolRequest(t, workspace, "test-native-cancel-v-success")
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	done := make(chan nativeStepOutcome, 1)
	go func() {
		result, err := sandbox.RunNativeStep(ctx, req)
		done <- nativeStepOutcome{result, err}
	}()
	waitNativeTestMarker(t, workspace, "native-test-ready", "ready", done)
	writeNativeTestRelease(t, workspace, "park")
	waitNativeTestMarker(t, workspace, "native-test-authorized", "authorized", done)
	cancel()
	outcome := <-done
	if !errors.Is(outcome.err, sandbox.ErrNativeStepCancelled) || !outcome.result.Spawned || !outcome.result.Quiescent || !outcome.result.Cancelled {
		t.Fatalf("cancel-versus-success outcome = %+v, %v", outcome.result, outcome.err)
	}
}

func TestSandboxNativeParentCancelWriteEPIPEKeepsPositiveProof(t *testing.T) {
	t.Run("authorized terminal", func(t *testing.T) {
		workspace := t.TempDir()
		req := nativeProtocolRequest(t, workspace, "test-native-cancel-write-closed-terminal")
		ctx, cancel := context.WithCancel(context.Background())
		defer cancel()
		done := make(chan nativeStepOutcome, 1)
		go func() {
			result, err := sandbox.RunNativeStep(ctx, req)
			done <- nativeStepOutcome{result, err}
		}()
		waitNativeTestMarker(t, workspace, "native-test-ready", "ready", done)
		writeNativeTestRelease(t, workspace, "park")
		waitNativeTestMarker(t, workspace, "native-test-control-closed", "closed", done)
		pipeIdentity := waitNativeFile(t, workspace, "native-test-control-pipe-id", func(got string) bool {
			_, _, err := parseNativeTestPipeIdentity(got)
			return err == nil
		})
		dev, ino, err := parseNativeTestPipeIdentity(pipeIdentity)
		if err != nil {
			t.Fatal(err)
		}
		waitNativeTestPipeIdentity(t, dev, ino, true)
		cancel() // The fake S closed its reader; this CANCEL write returns EPIPE.
		waitNativeTestPipeIdentity(t, dev, ino, false)
		writeNativeTestRelease(t, workspace, "terminal")
		outcome := <-done
		if !errors.Is(outcome.err, sandbox.ErrNativeStepCancelled) || !outcome.result.Spawned || !outcome.result.Quiescent || !outcome.result.Cancelled || outcome.result.ExitCode != 0 {
			t.Fatalf("terminal after CANCEL EPIPE = %+v, %v", outcome.result, outcome.err)
		}
	})

	t.Run("pre-spawn refusal", func(t *testing.T) {
		workspace := t.TempDir()
		req := nativeProtocolRequest(t, workspace, "test-native-cancel-write-closed-refusal")
		ctx, cancel := context.WithCancel(context.Background())
		defer cancel()
		done := make(chan nativeStepOutcome, 1)
		go func() {
			result, err := sandbox.RunNativeStep(ctx, req)
			done <- nativeStepOutcome{result, err}
		}()
		waitNativeTestMarker(t, workspace, "native-test-control-closed", "closed", done)
		pipeIdentity := waitNativeFile(t, workspace, "native-test-control-pipe-id", func(got string) bool {
			_, _, err := parseNativeTestPipeIdentity(got)
			return err == nil
		})
		dev, ino, err := parseNativeTestPipeIdentity(pipeIdentity)
		if err != nil {
			t.Fatal(err)
		}
		waitNativeTestPipeIdentity(t, dev, ino, true)
		cancel() // A closed reader returns EPIPE; the refusal proof is still valid.
		waitNativeTestPipeIdentity(t, dev, ino, false)
		writeNativeTestRelease(t, workspace, "terminal")
		outcome := <-done
		if !errors.Is(outcome.err, sandbox.ErrNativeStepCancelled) || !outcome.result.Refused || !outcome.result.Quiescent || outcome.result.Spawned || !outcome.result.Cancelled {
			t.Fatalf("refusal after CANCEL EPIPE = %+v, %v", outcome.result, outcome.err)
		}
	})
}

func TestSandboxNativeParentTreatsLostAndMalformedAckAsUnknown(t *testing.T) {
	for _, mode := range []string{"test-native-lost-ack", "test-native-truncated-ack", "test-native-out-of-order-success", "test-native-trailing-frame", "test-native-oversized-frame"} {
		t.Run(mode, func(t *testing.T) {
			workspace := t.TempDir()
			req := nativeProtocolRequest(t, workspace, mode)
			done := make(chan nativeStepOutcome, 1)
			go func() {
				result, err := sandbox.RunNativeStep(context.Background(), req)
				done <- nativeStepOutcome{result, err}
			}()
			if mode != "test-native-out-of-order-success" && mode != "test-native-oversized-frame" {
				waitNativeTestMarker(t, workspace, "native-test-ready", "ready", done)
				writeNativeTestRelease(t, workspace, "park")
			}
			outcome := <-done
			if !errors.Is(outcome.err, sandbox.ErrNativeQuiescenceUnknown) || outcome.result.Quiescent {
				t.Fatalf("unknown-ack outcome = %+v, %v", outcome.result, outcome.err)
			}
		})
	}
}

func TestSandboxNativeParentCloexecBoundaryPreservesCallerFD(t *testing.T) {
	workspace := t.TempDir()
	sentinel := filepath.Join(workspace, "caller-sentinel")
	fd, err := syscall.Open(sentinel, syscall.O_CREAT|syscall.O_RDWR, 0o600)
	if err != nil {
		t.Fatal(err)
	}
	defer syscall.Close(fd)
	flags, _, errno := syscall.Syscall(syscall.SYS_FCNTL, uintptr(fd), syscall.F_GETFD, 0)
	if errno != 0 {
		t.Fatal(errno)
	}
	if _, _, errno := syscall.Syscall(syscall.SYS_FCNTL, uintptr(fd), syscall.F_SETFD, flags&^syscall.FD_CLOEXEC); errno != 0 {
		t.Fatal(errno)
	}
	var before syscall.Stat_t
	if err := syscall.Fstat(fd, &before); err != nil {
		t.Fatal(err)
	}
	req := nativeProtocolRequest(t, workspace, "test-native-fd-sentinel")
	req.Argv = []string{sentinel}
	result, err := sandbox.RunNativeStep(context.Background(), req)
	if err != sandbox.ErrNativeStepRefused || !result.Refused || !result.Quiescent {
		t.Fatalf("sentinel helper result = %+v, %v", result, err)
	}
	afterFlags, _, errno := syscall.Syscall(syscall.SYS_FCNTL, uintptr(fd), syscall.F_GETFD, 0)
	if errno != 0 || afterFlags&syscall.FD_CLOEXEC == 0 {
		t.Fatalf("caller fd close-on-exec flag = %#x, errno=%v", afterFlags, errno)
	}
	var after syscall.Stat_t
	if err := syscall.Fstat(fd, &after); err != nil {
		t.Fatalf("parent caller fd was closed: %v", err)
	}
	if before.Dev != after.Dev || before.Ino != after.Ino {
		t.Fatalf("parent fd identity changed: before=(%d,%d) after=(%d,%d)", before.Dev, before.Ino, after.Dev, after.Ino)
	}
	if n, err := syscall.Write(fd, []byte("x")); err != nil || n != 1 {
		t.Fatalf("parent fd no longer usable: n=%d err=%v", n, err)
	}
}
