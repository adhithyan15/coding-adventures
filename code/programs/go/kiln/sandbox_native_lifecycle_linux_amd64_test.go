//go:build linux && amd64

package main

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"os"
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
