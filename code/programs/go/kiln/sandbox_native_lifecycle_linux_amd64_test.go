//go:build linux && amd64

package main

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"syscall"
	"testing"
	"time"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/sandbox"
)

func TestSandboxNativeStepRefusesBeforeInitAndReapsSupervisor(t *testing.T) {
	runner, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	workspace := t.TempDir()
	req := sandbox.NativeStepRequest{
		RunnerPath:   runner,
		ConfigPath:   filepath.Join(workspace, "missing-config.json"),
		ConfigSHA256: strings.Repeat("0", 64),
		Action:       "fixture",
		Workspace:    workspace,
		Argv:         []string{"true"},
	}
	result, err := sandbox.RunNativeStep(context.Background(), req)
	if err != sandbox.ErrNativeStepRefused {
		t.Fatalf("RunNativeStep error = %v, want %v (result %+v)", err, sandbox.ErrNativeStepRefused, result)
	}
	if !result.Refused || !result.Quiescent || result.Spawned || result.Cancelled {
		t.Fatalf("pre-spawn refusal result = %+v", result)
	}
}

func TestSandboxNativeStepCompletesThroughTerminalWait4(t *testing.T) {
	f := newSandboxFixture(t)
	data, err := os.ReadFile(f.cfg)
	if err != nil {
		t.Fatal(err)
	}
	sum := sha256.Sum256(data)
	ctx, cancel := context.WithTimeout(context.Background(), 45*time.Second)
	defer cancel()
	result, err := sandbox.RunNativeStep(ctx, sandbox.NativeStepRequest{
		RunnerPath: f.exe, ConfigPath: f.cfg, ConfigSHA256: hex.EncodeToString(sum[:]),
		Action: "pkg", Workspace: f.pkg, Argv: []string{"true"},
	})
	if err != nil {
		t.Fatalf("native true step: %v (result %+v)", err, result)
	}
	if !result.Spawned || !result.Quiescent || result.Refused || result.Cancelled || result.ExitCode != 0 {
		t.Fatalf("native terminal result = %+v", result)
	}
}

func TestSandboxNativeStepNonzeroToolExitHasTerminalWait4(t *testing.T) {
	f := newSandboxFixture(t)
	data, err := os.ReadFile(f.cfg)
	if err != nil {
		t.Fatal(err)
	}
	sum := sha256.Sum256(data)
	ctx, cancel := context.WithTimeout(context.Background(), 45*time.Second)
	defer cancel()
	result, err := sandbox.RunNativeStep(ctx, sandbox.NativeStepRequest{
		RunnerPath: f.exe, ConfigPath: f.cfg, ConfigSHA256: hex.EncodeToString(sum[:]),
		Action: "pkg", Workspace: f.pkg, Argv: []string{"sh", "-c", "exit 7"},
	})
	if err == nil || !strings.Contains(err.Error(), "status 7") {
		t.Fatalf("nonzero native step error = %v (result %+v), want status 7", err, result)
	}
	if !result.Spawned || !result.Quiescent || result.Cancelled || result.Refused || result.ExitCode != 7 {
		t.Fatalf("nonzero terminal result = %+v", result)
	}
}

func TestSandboxNativeStepCancellationWaitsForTerminalInit(t *testing.T) {
	f := newSandboxFixture(t)
	data, err := os.ReadFile(f.cfg)
	if err != nil {
		t.Fatal(err)
	}
	sum := sha256.Sum256(data)
	marker := filepath.Join(f.pkg, "native-step-entered")
	lockPath := filepath.Join(f.pkg, "native-step-descendant.lock")
	lockFile, err := os.OpenFile(lockPath, os.O_CREATE|os.O_RDWR, 0o600)
	if err != nil {
		t.Fatal(err)
	}
	defer lockFile.Close()
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	done := make(chan struct {
		result sandbox.NativeStepResult
		err    error
	}, 1)
	go func() {
		result, err := sandbox.RunNativeStep(ctx, sandbox.NativeStepRequest{
			RunnerPath: f.exe, ConfigPath: f.cfg, ConfigSHA256: hex.EncodeToString(sum[:]),
			Action: "pkg", Workspace: f.pkg,
			Argv: []string{"sh", "-c", `setsid flock -x "$1" sh -c 'printf entered > "$1"; exec sleep 60' sh "$2" & wait`, "native-cancel", lockPath, marker},
		})
		done <- struct {
			result sandbox.NativeStepResult
			err    error
		}{result, err}
	}()
	deadline := time.NewTimer(15 * time.Second)
	ticker := time.NewTicker(10 * time.Millisecond)
	defer deadline.Stop()
	defer ticker.Stop()
	for {
		if _, err := os.Stat(marker); err == nil {
			cancel()
			break
		}
		select {
		case <-deadline.C:
			cancel()
			select {
			case <-done:
			case <-time.After(15 * time.Second):
				t.Fatal("native supervisor did not settle after marker timeout cancellation")
			}
			t.Fatal("native tool did not reach its entry marker")
		case <-ticker.C:
		}
	}
	select {
	case outcome := <-done:
		if outcome.err != sandbox.ErrNativeStepCancelled {
			t.Fatalf("cancelled step error = %v, want cancellation (result %+v)", outcome.err, outcome.result)
		}
		if !outcome.result.Spawned || !outcome.result.Quiescent || !outcome.result.Cancelled {
			t.Fatalf("cancelled terminal result = %+v", outcome.result)
		}
	case <-time.After(15 * time.Second):
		t.Fatal("native supervisor did not acknowledge terminal Wait4 after cancellation")
	}
	if err := syscall.Flock(int(lockFile.Fd()), syscall.LOCK_EX|syscall.LOCK_NB); err != nil {
		t.Fatalf("setsid descendant still held its lock after terminal Wait4: %v", err)
	}
	_ = syscall.Flock(int(lockFile.Fd()), syscall.LOCK_UN)
}

func TestSandboxNativeStepCancelsRealPID1BeforeReady(t *testing.T) {
	f := newSandboxFixture(t)
	f.writeConfig(t, func(cfg *sandbox.Config) {
		cfg.EnvByAction[nativePreReadyTestAction] = f.env
	})
	data, err := os.ReadFile(f.cfg)
	if err != nil {
		t.Fatal(err)
	}
	sum := sha256.Sum256(data)
	toolMarker := filepath.Join(f.pkg, "native-pre-ready-tool-entered")
	pausedMarker := filepath.Join(f.pkg, "native-pre-ready-pid1-paused")
	barrierPath := filepath.Join(f.pkg, "native-pre-ready-barrier")
	barrier, err := os.OpenFile(barrierPath, os.O_CREATE|os.O_RDWR, 0o600)
	if err != nil {
		t.Fatal(err)
	}
	defer barrier.Close()
	if err := syscall.Flock(int(barrier.Fd()), syscall.LOCK_EX); err != nil {
		t.Fatal(err)
	}
	defer syscall.Flock(int(barrier.Fd()), syscall.LOCK_UN)
	ctx, cancel := context.WithTimeout(context.Background(), 20*time.Second)
	defer cancel()
	done := make(chan nativeStepOutcome, 1)
	go func() {
		result, err := sandbox.RunNativeStep(ctx, sandbox.NativeStepRequest{
			RunnerPath: f.exe, ConfigPath: f.cfg, ConfigSHA256: hex.EncodeToString(sum[:]),
			Action: nativePreReadyTestAction, Workspace: f.pkg,
			Argv: []string{"sh", "-c", `printf entered > "$1"; exec sleep 60`, "sh", toolMarker, pausedMarker, barrierPath},
		})
		done <- nativeStepOutcome{result, err}
	}()
	received := false
	defer func() {
		if received {
			return
		}
		cancel()
		_ = syscall.Flock(int(barrier.Fd()), syscall.LOCK_UN)
		select {
		case <-done:
		case <-time.After(10 * time.Second):
			t.Error("cleanup timed out waiting for the native parent to reap its supervisor")
		}
	}()
	waitNativeTestMarker(t, f.pkg, filepath.Base(pausedMarker), "pid1-paused-before-ready", done)
	cancel()
	var outcome nativeStepOutcome
	select {
	case outcome = <-done:
		received = true
	case <-time.After(15 * time.Second):
		t.Fatal("native supervisor did not terminally reap the pre-READY PID 1")
	}
	if !errors.Is(outcome.err, sandbox.ErrNativeStepCancelled) || !outcome.result.Spawned || !outcome.result.Quiescent || !outcome.result.Cancelled || outcome.result.ExitCode != 137 {
		t.Fatalf("pre-READY PID 1 cancellation = %+v, %v", outcome.result, outcome.err)
	}
	if _, err := os.Stat(toolMarker); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("tool entry marker exists or cannot be checked: %v", err)
	}
}

func TestSandboxNativeParentDeathLeavesSupervisorAsSoleWaiter(t *testing.T) {
	f := newSandboxFixture(t)
	f.writeConfig(t, func(cfg *sandbox.Config) {
		cfg.EnvByAction[nativeParentDeathTestAction] = f.env
	})
	data, err := os.ReadFile(f.cfg)
	if err != nil {
		t.Fatal(err)
	}
	sum := sha256.Sum256(data)
	lockPath := filepath.Join(f.pkg, "native-parent-death-lock")
	toolMarker := filepath.Join(f.pkg, "native-parent-death-tool-entered")
	completionPath := filepath.Join(f.pkg, "native-parent-death-driver-finished")
	lockFile, err := os.OpenFile(lockPath, os.O_CREATE|os.O_RDWR, 0o600)
	if err != nil {
		t.Fatal(err)
	}
	defer lockFile.Close()
	driver := exec.Command(f.exe, nativeParentDeathDriverTestCommand,
		f.cfg, hex.EncodeToString(sum[:]), f.pkg, lockPath, toolMarker, completionPath)
	driver.Dir = f.base
	driver.Stdout, driver.Stderr = io.Discard, io.Discard
	if err := driver.Start(); err != nil {
		t.Fatal(err)
	}
	driverWaited := false
	defer func() {
		if !driverWaited {
			_ = driver.Process.Kill()
			_ = driver.Wait()
		}
		_ = os.WriteFile(filepath.Join(f.pkg, "native-supervisor-release"), []byte("release"), 0o600)
	}()
	waitNativeFile(t, f.pkg, filepath.Base(toolMarker))
	if err := syscall.Flock(int(lockFile.Fd()), syscall.LOCK_EX|syscall.LOCK_NB); err == nil {
		_ = syscall.Flock(int(lockFile.Fd()), syscall.LOCK_UN)
		t.Fatal("tool marker was visible without the expected held flock")
	} else if !errors.Is(err, syscall.EWOULDBLOCK) && !errors.Is(err, syscall.EAGAIN) {
		t.Fatalf("check tool-held flock: %v", err)
	}
	if _, err := os.Stat(completionPath); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("driver completed before forced P death: %v", err)
	}
	if err := driver.Process.Kill(); err != nil {
		t.Fatalf("kill owned parent driver: %v", err)
	}
	waitErr := driver.Wait()
	driverWaited = true
	var exitErr *exec.ExitError
	if !errors.As(waitErr, &exitErr) {
		t.Fatalf("driver Wait error = %v, want SIGKILL exit", waitErr)
	}
	status, ok := exitErr.Sys().(syscall.WaitStatus)
	if !ok || !status.Signaled() || status.Signal() != syscall.SIGKILL {
		t.Fatalf("driver wait status = %#v, want SIGKILL", exitErr.Sys())
	}
	state := waitNativeFile(t, f.pkg, "native-supervisor-returned")
	if state != "ECHILD" {
		t.Fatalf("supervisor all-child Wait4 probe = %q, want first result ECHILD", state)
	}
	if _, err := os.Stat(filepath.Join(f.pkg, "native-supervisor-finished")); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("supervisor was not held after its terminal probe: %v", err)
	}
	if err := syscall.Flock(int(lockFile.Fd()), syscall.LOCK_EX|syscall.LOCK_NB); err != nil {
		t.Fatalf("tool/descendant still holds flock while S is alive after exact Wait4: %v", err)
	}
	_ = syscall.Flock(int(lockFile.Fd()), syscall.LOCK_UN)
	if err := os.WriteFile(filepath.Join(f.pkg, "native-supervisor-release"), []byte("release"), 0o600); err != nil {
		t.Fatal(err)
	}
	if got := waitNativeFile(t, f.pkg, "native-supervisor-finished"); got != "finished" {
		t.Fatalf("supervisor release marker = %q", got)
	}
	if _, err := os.Stat(completionPath); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("dead driver unexpectedly wrote completion marker: %v", err)
	}
}

func waitNativeFile(t *testing.T, dir, name string) string {
	t.Helper()
	ticker := time.NewTicker(5 * time.Millisecond)
	defer ticker.Stop()
	timeout := time.NewTimer(20 * time.Second)
	defer timeout.Stop()
	for {
		if data, err := os.ReadFile(filepath.Join(dir, name)); err == nil {
			return string(data)
		}
		select {
		case <-ticker.C:
		case <-timeout.C:
			t.Fatalf("timed out waiting for %s", name)
			return ""
		}
	}
}
