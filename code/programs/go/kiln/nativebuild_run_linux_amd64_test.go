//go:build linux && amd64

package main

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"strings"
	"syscall"
	"testing"
	"time"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/nativecapture"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/sandbox"
)

type nativeCountWriter struct {
	writes        int
	data          []byte
	n             int
	err           error
	fullWithError bool
}

func (w *nativeCountWriter) Write(p []byte) (int, error) {
	w.writes++
	w.data = append(w.data, p...)
	if w.err != nil {
		if w.fullWithError {
			return len(p), w.err
		}
		return 0, w.err
	}
	if w.n >= 0 {
		return w.n, nil
	}
	return len(p), nil
}

func TestNativeBuildPublicationWritesOnceAndDoesNotRetry(t *testing.T) {
	for _, tc := range []struct {
		name          string
		n             int
		err           error
		fullWithError bool
	}{
		{name: "complete", n: -1},
		{name: "short", n: 1},
		{name: "failed", n: 0, err: syscall.EPIPE},
		{name: "full length with error", n: -1, err: syscall.EPIPE, fullWithError: true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			w := &nativeCountWriter{n: tc.n, err: tc.err, fullWithError: tc.fullWithError}
			err := publishNativeReceipt(w, []byte("receipt\n"))
			if tc.name == "complete" && err != nil {
				t.Fatalf("publish error: %v", err)
			}
			if tc.name != "complete" && err == nil {
				t.Fatal("incomplete publication succeeded")
			}
			if w.writes != 1 {
				t.Fatalf("write calls=%d, want exactly one", w.writes)
			}
		})
	}
}

func TestNativeBuildPublicationSerializesHandledCancellation(t *testing.T) {
	t.Run("cancel before commit", func(t *testing.T) {
		c := newNativeBuildControl()
		defer c.stopControl()
		c.acceptSignal(os.Interrupt)
		if c.commitPublication() {
			t.Fatal("publication committed after accepted signal")
		}
		if sig, _ := c.cancellation(); sig != os.Interrupt {
			t.Fatalf("handled signal=%v, want interrupt", sig)
		}
	})
	t.Run("deadline before commit", func(t *testing.T) {
		c := newNativeBuildControl()
		defer c.stopControl()
		c.acceptTimeout()
		if c.commitPublication() {
			t.Fatal("publication committed after accepted deadline")
		}
		if _, timeout := c.cancellation(); !timeout {
			t.Fatal("accepted deadline was not retained")
		}
	})
	t.Run("signal overrides child failure but retains residue", func(t *testing.T) {
		c := newNativeBuildControl()
		defer c.stopControl()
		c.acceptSignal(syscall.SIGTERM)
		failure := &nativeBuildFailure{Code: "RESIDUE", RunID: "0123456789abcdef", Cause: errors.New("unknown")}
		if status := c.finishFailure(failure); status != 143 {
			t.Fatalf("status=%d, want handled SIGTERM 143", status)
		}
		if failure.Code != "RESIDUE" || failure.RunID != "0123456789abcdef" {
			t.Fatalf("residue diagnostic was lost: %+v", failure)
		}
	})
	t.Run("signal preserves cleanup failure", func(t *testing.T) {
		c := newNativeBuildControl()
		defer c.stopControl()
		c.acceptSignal(os.Interrupt)
		failure := &nativeBuildFailure{Code: "CLEANUP", RunID: "0123456789abcdef", Cause: errors.New("cleanup")}
		if status := c.finishFailure(failure); status != 130 || failure.Code != "CLEANUP" || failure.RunID != "0123456789abcdef" {
			t.Fatalf("status=%d failure=%+v, cleanup diagnostic not retained", status, failure)
		}
	})
	t.Run("signal takes precedence over timeout", func(t *testing.T) {
		c := newNativeBuildControl()
		defer c.stopControl()
		c.acceptTimeout()
		c.acceptSignal(os.Interrupt)
		failure := &nativeBuildFailure{Code: "STEP", Cause: errors.New("tool failed")}
		if status := c.finishFailure(failure); status != 130 || failure.Code != "CANCELLED" {
			t.Fatalf("status=%d failure=%+v, want SIGINT status and cancellation code", status, failure)
		}
	})
	t.Run("signal after commit", func(t *testing.T) {
		c := newNativeBuildControl()
		defer c.stopControl()
		if !c.commitPublication() {
			t.Fatal("publication did not commit")
		}
		c.acceptSignal(syscall.SIGTERM)
		c.acceptTimeout()
		if sig, timedOut := c.cancellation(); sig != nil || timedOut {
			t.Fatalf("post-commit signal changed result: signal=%v timeout=%v", sig, timedOut)
		}
		failure := &nativeBuildFailure{Code: "INTERNAL", Cause: syscall.EPIPE}
		if status := c.finishFailure(failure); status != 1 || failure.Code != "INTERNAL" {
			t.Fatalf("post-commit transport failure was relabeled: status=%d failure=%+v", status, failure)
		}
	})
}

func TestNativeBuildDiagnosticsAreFixedAndBounded(t *testing.T) {
	var got bytes.Buffer
	writeNativeBuildDiagnostic(&got, &nativeBuildFailure{Code: "STEP", Phase: "test", Step: 2, RunID: "0123456789abcdef", Cause: errors.New("host path must not leak")})
	if want := "kiln: STEP [phase=test step=2] [run=0123456789abcdef]\n"; got.String() != want {
		t.Fatalf("diagnostic=%q, want %q", got.String(), want)
	}
	got.Reset()
	writeNativeBuildDiagnostic(&got, &nativeBuildFailure{Code: strings.Repeat("X", 300), Cause: errors.New("ignored")})
	if got.String() != "kiln: INTERNAL\n" {
		t.Fatalf("oversized diagnostic=%q", got.String())
	}
}

func TestNativeBuildUsageFailureIsAtomic(t *testing.T) {
	var stdout, stderr bytes.Buffer
	if status := runNativeBuild([]string{"--check", "--root", "/tmp"}, &stdout, &stderr); status != 2 {
		t.Fatalf("status=%d, want usage exit 2", status)
	}
	if stdout.Len() != 0 || stderr.String() != "kiln: USAGE\n" {
		t.Fatalf("usage failure stdout=%q stderr=%q", stdout.String(), stderr.String())
	}
}

func TestNativeBuildInputFailureHasNoReceipt(t *testing.T) {
	var stdout, stderr bytes.Buffer
	status := runNativeBuild([]string{"--check", "--root", "/kiln-path-that-does-not-exist", "--package", "."}, &stdout, &stderr)
	if status != 1 || stdout.Len() != 0 || stderr.String() != "kiln: INPUT\n" {
		t.Fatalf("input failure status=%d stdout=%q stderr=%q", status, stdout.String(), stderr.String())
	}
}

func TestNativeStepFailureCodesDistinguishPreSpawnRefusal(t *testing.T) {
	for _, tc := range []struct {
		name   string
		result sandbox.NativeStepResult
		err    error
		want   string
	}{
		{name: "explicit refusal", result: sandbox.NativeStepResult{Quiescent: true, Refused: true}, err: sandbox.ErrNativeStepRefused, want: "SANDBOX"},
		{name: "pre-spawn error", result: sandbox.NativeStepResult{Quiescent: true}, err: errors.New("cannot start supervisor"), want: "SANDBOX"},
		{name: "terminal tool failure", result: sandbox.NativeStepResult{Spawned: true, Quiescent: true, ExitCode: 7}, err: errors.New("status 7"), want: "STEP"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := nativeStepFailureCode(tc.result, tc.err); got != tc.want {
				t.Fatalf("failure code=%s want %s", got, tc.want)
			}
		})
	}
}

func TestNativePlanPhaseIterationStopsOnFirstError(t *testing.T) {
	steps := []NativePlanStep{
		{Kind: "builtin", Name: "write"},
		{Kind: "tool", Name: "compiler"},
		{Kind: "builtin", Name: "copy"},
	}
	t.Run("zero steps", func(t *testing.T) {
		calls := 0
		if err := runNativePlanPhaseSteps(nil, func(int, NativePlanStep) error { calls++; return nil }); err != nil || calls != 0 {
			t.Fatalf("err=%v calls=%d", err, calls)
		}
	})
	t.Run("one step", func(t *testing.T) {
		var got []string
		if err := runNativePlanPhaseSteps(steps[:1], func(i int, step NativePlanStep) error {
			got = append(got, fmt.Sprintf("%d:%s", i, step.Name))
			return nil
		}); err != nil || !reflect.DeepEqual(got, []string{"0:write"}) {
			t.Fatalf("err=%v visits=%v", err, got)
		}
	})
	t.Run("all steps in plan order", func(t *testing.T) {
		var got []string
		if err := runNativePlanPhaseSteps(steps, func(i int, step NativePlanStep) error {
			got = append(got, fmt.Sprintf("%d:%s", i, step.Name))
			return nil
		}); err != nil || !reflect.DeepEqual(got, []string{"0:write", "1:compiler", "2:copy"}) {
			t.Fatalf("err=%v visits=%v", err, got)
		}
	})
	for _, failIndex := range []int{0, 1} {
		t.Run(fmt.Sprintf("stop after failure at %d", failIndex), func(t *testing.T) {
			wantErr := errors.New("step failed")
			var got []string
			err := runNativePlanPhaseSteps(steps, func(i int, step NativePlanStep) error {
				got = append(got, fmt.Sprintf("%d:%s", i, step.Name))
				if i == failIndex {
					return wantErr
				}
				return nil
			})
			want := make([]string, failIndex+1)
			for i := range want {
				want[i] = fmt.Sprintf("%d:%s", i, steps[i].Name)
			}
			if !errors.Is(err, wantErr) || !reflect.DeepEqual(got, want) {
				t.Fatalf("err=%v visits=%v want=%v", err, got, want)
			}
		})
	}
}

func TestNativeBuildCheckExecutesBuiltinPhasesInProcess(t *testing.T) {
	self, err := os.ReadFile("/proc/self/exe")
	if err != nil || checkNativeStaticELF(self) != nil {
		t.Skip("in-process runner coverage requires a CGO_ENABLED=0 test binary")
	}
	root := t.TempDir()
	pkg := filepath.Join(root, "pkg")
	if err := os.Mkdir(pkg, 0o700); err != nil {
		t.Fatal(err)
	}
	const input = "in-process frozen input"
	if err := os.WriteFile(filepath.Join(pkg, "input.txt"), []byte(input), 0o600); err != nil {
		t.Fatal(err)
	}
	build := `kiln 1
app:
  inputs: input.txt
  outputs: artifact.bin
  build:
    copy input.txt artifact.bin
    mkdir scratch
    write scratch/marker "build"
    remove scratch/marker
    remove scratch
  test:
    copy artifact.bin tested.bin
    remove tested.bin
`
	if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(build), 0o600); err != nil {
		t.Fatal(err)
	}
	var stdout, stderr bytes.Buffer
	status := runNativeBuild([]string{"--check", "--root", root, "--package", "pkg"}, &stdout, &stderr)
	if status != 0 || stderr.Len() != 0 {
		t.Fatalf("status=%d stderr=%q stdout=%q", status, stderr.String(), stdout.String())
	}
	digest := sha256.Sum256([]byte(input))
	want := fmt.Sprintf(`{"schema":"kiln.native-run.v1","package":"pkg","target":"app","build_steps":5,"test_steps":2,"tools":[],"outputs":[{"path":"artifact.bin","size":%d,"sha256":"%s"}]}`+"\n", len(input), hex.EncodeToString(digest[:]))
	if stdout.String() != want {
		t.Fatalf("receipt bytes differ\n got: %q\nwant: %q", stdout.String(), want)
	}
	if got, err := os.ReadFile(filepath.Join(pkg, "input.txt")); err != nil || string(got) != input {
		t.Fatalf("source changed: bytes=%q err=%v", got, err)
	}
	if _, err := os.Stat(filepath.Join(pkg, "artifact.bin")); !os.IsNotExist(err) {
		t.Fatalf("output escaped private phase workspace: %v", err)
	}
}

func TestNativeBuildCheckBuiltinFailuresHaveNoReceiptInProcess(t *testing.T) {
	self, err := os.ReadFile("/proc/self/exe")
	if err != nil || checkNativeStaticELF(self) != nil {
		t.Skip("in-process runner coverage requires a CGO_ENABLED=0 test binary")
	}
	for _, tc := range []struct {
		name, build, code, phase string
		step                     int
	}{
		{
			name: "missing output",
			build: `kiln 1
app:
  inputs: input.txt
  outputs: artifact.bin
  build:
    mkdir artifact.bin
  test:
    write marker "test"
`,
			code:  "OUTPUT",
			phase: "build",
		},
		{
			name: "test builtin error",
			build: `kiln 1
app:
  inputs: input.txt
  outputs: artifact.bin
  build:
    copy input.txt artifact.bin
  test:
    remove absent.txt
`,
			code:  "STEP",
			phase: "test",
			step:  1,
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			pkg := filepath.Join(root, "pkg")
			if err := os.Mkdir(pkg, 0o700); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(filepath.Join(pkg, "input.txt"), []byte("input"), 0o600); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(tc.build), 0o600); err != nil {
				t.Fatal(err)
			}
			var stdout, stderr bytes.Buffer
			status := runNativeBuild([]string{"--check", "--root", root, "--package", "pkg"}, &stdout, &stderr)
			if status != 1 || stdout.Len() != 0 {
				t.Fatalf("status=%d stdout=%q stderr=%q", status, stdout.String(), stderr.String())
			}
			want := fmt.Sprintf("kiln: %s ", tc.code)
			if tc.step > 0 {
				want += fmt.Sprintf("[phase=%s step=%d]", tc.phase, tc.step)
			}
			if !strings.HasPrefix(stderr.String(), want) {
				t.Fatalf("diagnostic=%q, want prefix %q", stderr.String(), want)
			}
			if got, err := os.ReadFile(filepath.Join(pkg, "input.txt")); err != nil || string(got) != "input" {
				t.Fatalf("source changed: bytes=%q err=%v", got, err)
			}
		})
	}
}

func TestNativeBuildCheckPreCancelledInvocationCleansWithoutReceipt(t *testing.T) {
	self, err := os.ReadFile("/proc/self/exe")
	if err != nil || checkNativeStaticELF(self) != nil {
		t.Skip("in-process runner coverage requires a CGO_ENABLED=0 test binary")
	}
	root := t.TempDir()
	pkg := filepath.Join(root, "pkg")
	if err := os.Mkdir(pkg, 0o700); err != nil {
		t.Fatal(err)
	}
	build := `kiln 1
app:
  outputs: artifact.bin
  build:
    write artifact.bin "never run"
  test:
    write marker "test"
`
	if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(build), 0o600); err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	control := &nativeBuildControl{ctx: ctx, cancel: cancel, deadline: time.Now().Add(nativeInvocationLimit)}
	var stdout bytes.Buffer
	err = executeNativeBuild(control, root, "pkg", nil, &stdout)
	var failure *nativeBuildFailure
	if !errors.As(err, &failure) || failure.Code != "CANCELLED" || failure.Phase != "build" || failure.Step != 1 {
		t.Fatalf("failure=%+v err=%v, want pre-step cancellation", failure, err)
	}
	if stdout.Len() != 0 {
		t.Fatalf("cancelled invocation published receipt: %q", stdout.String())
	}
	if _, err := os.Stat(filepath.Join(pkg, "artifact.bin")); !os.IsNotExist(err) {
		t.Fatalf("cancelled builtin ran or output escaped: %v", err)
	}
}

type nativeCleanupObservingWriter struct {
	writes       int
	writeN       int
	writeErr     error
	written      []byte
	runsDir      string
	beforeNames  []string
	beforeAbsent bool
	cleanupSeen  bool
	inspectErr   error
}

func (w *nativeCleanupObservingWriter) Write(p []byte) (int, error) {
	w.writes++
	entries, err := os.ReadDir(w.runsDir)
	if err != nil {
		if !(w.beforeAbsent && os.IsNotExist(err)) {
			w.inspectErr = err
		}
	} else {
		names := make([]string, len(entries))
		for i, entry := range entries {
			names[i] = entry.Name()
		}
		w.cleanupSeen = reflect.DeepEqual(names, w.beforeNames)
	}
	if w.writeN < 0 {
		w.written = append(w.written, p...)
		return len(p), w.writeErr
	}
	n := w.writeN
	if n > len(p) {
		n = len(p)
	}
	if n > 0 {
		w.written = append(w.written, p[:n]...)
	}
	return n, w.writeErr
}

func TestNativeBuildCheckReceiptWriterFailureAfterCleanupIsNotRetried(t *testing.T) {
	self, err := os.ReadFile("/proc/self/exe")
	if err != nil || checkNativeStaticELF(self) != nil {
		t.Skip("in-process runner coverage requires a CGO_ENABLED=0 test binary")
	}
	home, err := nativeUserHome()
	if err != nil {
		t.Fatal(err)
	}
	runsDir := filepath.Join(home, ".local", "share", "kiln", "native-n2", "runs")
	before, readErr := os.ReadDir(runsDir)
	beforeAbsent := os.IsNotExist(readErr)
	if readErr != nil && !beforeAbsent {
		t.Fatal(readErr)
	}
	beforeNames := make([]string, len(before))
	for i, entry := range before {
		beforeNames[i] = entry.Name()
	}
	for _, tc := range []struct {
		name      string
		writeN    int
		writeErr  error
		wantBytes int
	}{
		{name: "short write", writeN: 1, wantBytes: 1},
		{name: "write error", writeN: 0, writeErr: syscall.EPIPE},
		{name: "full length with error", writeN: -1, writeErr: syscall.EPIPE, wantBytes: -1},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := makeNativeBuiltinFixture(t)
			ctx, cancel := context.WithCancel(context.Background())
			defer cancel()
			control := &nativeBuildControl{ctx: ctx, cancel: cancel, deadline: time.Now().Add(nativeInvocationLimit)}
			writer := &nativeCleanupObservingWriter{
				writeN: tc.writeN, writeErr: tc.writeErr, runsDir: runsDir,
				beforeNames: beforeNames, beforeAbsent: beforeAbsent,
			}
			err := executeNativeBuild(control, root, "pkg", nil, writer)
			var failure *nativeBuildFailure
			if !errors.As(err, &failure) || failure.Code != "INTERNAL" {
				t.Fatalf("failure=%+v err=%v, want internal publication error", failure, err)
			}
			if writer.writes != 1 {
				t.Fatalf("receipt write count=%d, want exactly one", writer.writes)
			}
			if writer.inspectErr != nil || !writer.cleanupSeen {
				t.Fatalf("writer observed cleanup state=%v inspectErr=%v", writer.cleanupSeen, writer.inspectErr)
			}
			if (tc.wantBytes >= 0 && len(writer.written) != tc.wantBytes) || (tc.wantBytes < 0 && len(writer.written) == 0) {
				t.Fatalf("visible bytes=%d, want %d", len(writer.written), tc.wantBytes)
			}
		})
	}
}

func TestNativeBuildCheckExpiredBeforePublicationHasNoReceipt(t *testing.T) {
	self, err := os.ReadFile("/proc/self/exe")
	if err != nil || checkNativeStaticELF(self) != nil {
		t.Skip("in-process runner coverage requires a CGO_ENABLED=0 test binary")
	}
	root := makeNativeBuiltinFixture(t)
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	control := &nativeBuildControl{ctx: ctx, cancel: cancel, deadline: time.Now().Add(-time.Second)}
	var stdout bytes.Buffer
	err = executeNativeBuild(control, root, "pkg", nil, &stdout)
	var failure *nativeBuildFailure
	if !errors.As(err, &failure) || failure.Code != "TIMEOUT" {
		t.Fatalf("failure=%+v err=%v, want expired publication deadline", failure, err)
	}
	if stdout.Len() != 0 {
		t.Fatalf("expired invocation published bytes: %q", stdout.String())
	}
}

func TestNativeBuildControlObservesOwnedProcessSignal(t *testing.T) {
	control := newNativeBuildControl()
	defer control.stopControl()
	if err := syscall.Kill(syscall.Getpid(), syscall.SIGTERM); err != nil {
		t.Fatal(err)
	}
	select {
	case <-control.ctx.Done():
	case <-time.After(2 * time.Second):
		t.Fatal("signal watcher did not cancel invocation context")
	}
	sig, timedOut := control.cancellation()
	if sig != syscall.SIGTERM || timedOut {
		t.Fatalf("signal=%v timedOut=%v, want handled SIGTERM", sig, timedOut)
	}
}

func TestNativeBuildToolFailurePreservesExactTerminalStatus(t *testing.T) {
	self, err := os.ReadFile("/proc/self/exe")
	if err != nil || checkNativeStaticELF(self) != nil {
		t.Skip("in-process tool lifecycle coverage requires a CGO_ENABLED=0 test binary")
	}
	goPath, err := exec.LookPath("go")
	if err != nil {
		t.Fatal(err)
	}
	base := t.TempDir()
	toolSource := filepath.Join(base, "tool-source")
	if err := os.Mkdir(toolSource, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(toolSource, "main.go"), []byte(nativeBuildFixtureSource), 0o600); err != nil {
		t.Fatal(err)
	}
	toolPath := filepath.Join(base, "fixture-tool")
	buildTool := exec.Command(goPath, "build", "-o", toolPath, ".")
	buildTool.Dir = toolSource
	buildTool.Env = setEnvValues(os.Environ(), map[string]string{"CGO_ENABLED": "0", "GO111MODULE": "off", "GOTOOLCHAIN": "local"})
	if out, err := buildTool.CombinedOutput(); err != nil {
		t.Fatalf("build static lifecycle helper: %v\n%s", err, out)
	}
	toolBytes, err := os.ReadFile(toolPath)
	if err != nil {
		t.Fatal(err)
	}
	if err := checkNativeStaticELF(toolBytes); err != nil {
		t.Fatalf("fixture helper is outside the admitted static profile: %v", err)
	}
	root := filepath.Join(base, "repo")
	pkg := filepath.Join(root, "pkg")
	if err := os.MkdirAll(pkg, 0o700); err != nil {
		t.Fatal(err)
	}
	build := `kiln 1
app:
  tools: fixture
  build:
    fixture fail-build
  test:
    write marker "mandatory test"
`
	if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(build), 0o600); err != nil {
		t.Fatal(err)
	}
	digest := nativeDigest(toolBytes)
	pin := fmt.Sprintf("fixture=%s@%s", digest, toolPath)
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	control := &nativeBuildControl{ctx: ctx, cancel: cancel, deadline: time.Now().Add(nativeInvocationLimit)}
	var stdout bytes.Buffer
	err = executeNativeBuild(control, root, "pkg", []string{pin}, &stdout)
	var failure *nativeBuildFailure
	if !errors.As(err, &failure) || failure.Code != "STEP" || failure.Phase != "build" || failure.Step != 1 {
		t.Fatalf("failure=%+v err=%v, want exact terminal tool failure", failure, err)
	}
	if failure.Cause == nil || failure.Cause.Error() != "native sandbox step exited with status 42" {
		t.Fatalf("terminal cause=%v, want helper status 42", failure.Cause)
	}
	if !nativeLowerHex(failure.RunID) || len(failure.RunID) != 16 {
		t.Fatalf("failure run ID %q is not a fresh recovery identifier", failure.RunID)
	}
	if stdout.Len() != 0 {
		t.Fatalf("failed tool invocation published receipt: %q", stdout.String())
	}
	home, err := nativeUserHome()
	if err != nil {
		t.Fatal(err)
	}
	runPath := filepath.Join(home, ".local", "share", "kiln", "native-n2", "runs", failure.RunID)
	if _, err := os.Lstat(runPath); !os.IsNotExist(err) {
		t.Fatalf("quiescent tool failure left owned run %q behind: %v", failure.RunID, err)
	}
}

func makeNativeBuiltinFixture(t *testing.T) string {
	t.Helper()
	root := t.TempDir()
	pkg := filepath.Join(root, "pkg")
	if err := os.Mkdir(pkg, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(pkg, "input.txt"), []byte("frozen"), 0o600); err != nil {
		t.Fatal(err)
	}
	build := `kiln 1
app:
  inputs: input.txt
  outputs: artifact.bin
  build:
    copy input.txt artifact.bin
  test:
    copy artifact.bin tested.bin
    remove tested.bin
`
	if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(build), 0o600); err != nil {
		t.Fatal(err)
	}
	return root
}

func TestNativeRequestAuditWholeReceiptRefusalDoesNotPublish(t *testing.T) {
	self, err := os.ReadFile("/proc/self/exe")
	if err != nil {
		t.Fatal(err)
	}
	if err := checkNativeStaticELF(self); err != nil {
		t.Fatalf("requires authorized static test host: %v", err)
	}
	root := makeNativeRequestBuiltinFixture(t, 768)
	home := nativeRequestTestHome(t)
	prepared, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if prepared.Layout != nil {
			retireNativeRequestAssertion(prepared)
			_ = cleanupPreparedNativeRun(prepared)
		}
	})
	owner := prepared.requestAssertion
	var stdout bytes.Buffer
	sink := &nativeRecordingOutputSink{fn: func([]nativeOutputProduct) error { return nil }}
	runPath := prepared.Layout.RootPath
	control := nativeExportControl(t)
	err = executePreparedNativeBuild(control, prepared, &stdout, sink)
	var failure *nativeBuildFailure
	if !errors.As(err, &failure) || failure.Code != "INTERNAL" || failure.Phase != "" || failure.Step != 0 || failure.RunID != "" || failure.Cause.Error() != "receipt size" {
		t.Fatalf("failure=%+v err=%v", failure, err)
	}
	control.mu.Lock()
	committed := control.committed
	control.mu.Unlock()
	if committed || sink.calls != 0 || stdout.Len() != 0 || owner.state != nativeRequestConsumed || prepared.requestAssertion != nil || prepared.Layout != nil || prepared.Capture.nextPhase != 2 || prepared.Capture.nextInvocation != len(prepared.Capture.invocations) || !prepared.Capture.productsCaptured {
		t.Fatalf("committed=%v sink=%d stdout=%d owner=%v slot=%p layout=%p capture=%+v", committed, sink.calls, stdout.Len(), owner.state, prepared.requestAssertion, prepared.Layout, prepared.Capture)
	}
	if _, err := os.Lstat(runPath); !os.IsNotExist(err) {
		t.Fatalf("run tree remains after Make refusal: %v", err)
	}
}

func TestNativeRequestAuditWrongProjectionDoesNotPublish(t *testing.T) {
	self, err := os.ReadFile("/proc/self/exe")
	if err != nil {
		t.Fatal(err)
	}
	if err := checkNativeStaticELF(self); err != nil {
		t.Fatalf("requires authorized static test host: %v", err)
	}
	root := makeNativeRequestBuiltinFixture(t, 0)
	home := nativeRequestTestHome(t)
	prepared, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if prepared.Layout != nil {
			retireNativeRequestAssertion(prepared)
			_ = cleanupPreparedNativeRun(prepared)
		}
	})
	owner := prepared.requestAssertion
	facts := nativecapture.PreparedFacts{FrozenBuild: nativecapture.IdentityOf(prepared.Frozen.Source.bytes["demo/BUILD"]), Runner: nativecapture.Executable{Identity: nativecapture.Identity{Size: prepared.Executables.RunnerSize, SHA256: prepared.Executables.RunnerSHA256}, Mode: 0o500}, SourceFiles: []nativecapture.SourceFile{}, Tools: []nativecapture.Tool{}, Phases: []nativecapture.PhaseCapture{}}
	for _, name := range prepared.Plan.Phases[1].Inputs {
		data, ok := prepared.Frozen.Source.bytes[filepath.Join("demo", name)]
		if !ok {
			t.Fatalf("caller frozen source %q missing", name)
		}
		facts.SourceFiles = append(facts.SourceFiles, nativecapture.SourceFile{Path: name, Identity: nativecapture.IdentityOf(data)})
	}
	for i, phase := range prepared.Plan.Phases {
		ws := prepared.Build
		if i == 1 {
			ws = prepared.Test
		}
		row := nativecapture.PhaseCapture{Name: phase.Name, SourceInputs: []nativecapture.SourceInput{}, Steps: []nativecapture.StepCapture{}}
		for _, name := range phase.Inputs {
			row.SourceInputs = append(row.SourceInputs, nativecapture.SourceInput{Path: name, Mode: int(ws.creationModes[name])})
		}
		for j, step := range phase.Steps {
			row.Steps = append(row.Steps, nativecapture.StepCapture{Index: j, Kind: step.Kind, Name: step.Name, Argv: append([]string{step.Name}, step.Argv...), Cwd: ws.Path})
		}
		facts.Phases = append(facts.Phases, row)
	}
	alt := projectNativeCapturePlan(prepared.Plan)
	alt.Package = "other"
	core, err := nativecapture.Prepare(alt, facts)
	if err != nil {
		t.Fatal(err)
	}
	prepared.Capture.core = core
	runPath := prepared.Layout.RootPath
	var stdout bytes.Buffer
	sink := &nativeRecordingOutputSink{fn: func([]nativeOutputProduct) error { return nil }}
	control := nativeExportControl(t)
	err = executePreparedNativeBuild(control, prepared, &stdout, sink)
	var failure *nativeBuildFailure
	if !errors.As(err, &failure) || failure.Code != "INTERNAL" || failure.Phase != "" || failure.Step != 0 || failure.RunID != "" || failure.Cause.Error() != "request identity" {
		t.Fatalf("failure=%+v err=%v", failure, err)
	}
	control.mu.Lock()
	committed := control.committed
	control.mu.Unlock()
	if committed || sink.calls != 0 || stdout.Len() != 0 || owner.state != nativeRequestConsumed || prepared.requestAssertion != nil || prepared.Layout != nil || prepared.Capture.nextPhase != 2 || prepared.Capture.nextInvocation != len(prepared.Capture.invocations) || !prepared.Capture.productsCaptured {
		t.Fatalf("committed=%v sink=%d stdout=%d owner=%v slot=%p layout=%p", committed, sink.calls, stdout.Len(), owner.state, prepared.requestAssertion, prepared.Layout)
	}
	if _, err := os.Lstat(runPath); !os.IsNotExist(err) {
		t.Fatalf("run tree remains after mismatch: %v", err)
	}
}

func TestExecutePreparedNativeBuildOldGuardPrecedesRequestAuditSelector(t *testing.T) {
	root := makeNativeRequestBuiltinFixture(t, 0)
	home := nativeRequestTestHome(t)
	run, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
	if err != nil {
		t.Fatal(err)
	}
	owner := run.requestAssertion
	runPath := run.Layout.RootPath
	run.Capture = nil
	var stdout bytes.Buffer
	sink := &nativeRecordingOutputSink{fn: func([]nativeOutputProduct) error { return nil }}
	control := nativeExportControl(t)
	err = executePreparedNativeBuild(control, run, &stdout, sink)
	var failure *nativeBuildFailure
	if !errors.As(err, &failure) || failure.Code != "ADMISSION" || failure.Phase != "" || failure.Step != 0 || failure.RunID != "" || failure.Cause.Error() != "native snapshot preparation is missing" || stdout.Len() != 0 || sink.calls != 0 || owner.state != nativeRequestRetired || run.requestAssertion != nil {
		t.Fatalf("failure=%+v err=%v stdout=%q owner=%v slot=%p", failure, err, stdout.String(), owner.state, run.requestAssertion)
	}
	control.mu.Lock()
	committed := control.committed
	control.mu.Unlock()
	if committed {
		t.Fatal("old guard committed publication")
	}
	if _, err := os.Lstat(runPath); !os.IsNotExist(err) {
		t.Fatalf("old guard did not clean run root: %v", err)
	}
}

func TestExecutePreparedNativeBuildRequestAuditSelectorRowsAndCleanupOverride(t *testing.T) {
	// A and B preserve deliberate legacy odd combinations; C/D refuse only
	// after the old capture predicate; E exercises an ordinary selected run.
	cases := []struct {
		name     string
		version  int
		selected bool
		mutation string
		outcome  string
	}{
		{"A-v1", 1, false, "", "success"}, {"A-unsupported-nil-capture", 3, false, "version3", "success"}, {"A-v2-nil-core", 2, false, "coreNil", "oldInternal"},
		{"B-false-owner", 1, false, "owner", "alignment"}, {"C-selected-v1", 1, true, "", "alignment"}, {"D-nil-owner", 2, true, "nilOwner", "alignment"}, {"D-nil-core", 2, true, "coreNil", "alignment"},
		{"D-borrowed", 2, true, "borrowed", "alignment"}, {"D-products-sealed", 2, true, "products", "alignment"}, {"D-consumed", 2, true, "consumed", "alignment"}, {"D-retired", 2, true, "retired", "alignment"}, {"E-selected", 2, true, "", "success"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			root := makeNativeRequestBuiltinFixture(t, 0)
			home := nativeRequestTestHome(t)
			pv := tc.version
			if pv != 1 && pv != 2 {
				pv = 1
			}
			run, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: pv, requestAudit: pv == 2 && tc.selected})
			if err != nil {
				t.Fatal(err)
			}
			if tc.mutation == "version3" {
				run.ReceiptVersion = 3
				run.Capture = nil
			}
			if tc.mutation == "coreNil" {
				run.Capture.core = nil
			}
			if tc.mutation == "nilOwner" {
				run.requestAssertion = nil
			}
			if tc.mutation == "owner" {
				run.requestAssertion = &nativeRequestAssertion{state: nativeRequestInputsSealed}
			}
			states := map[string]nativeRequestAssertionState{"borrowed": nativeRequestBorrowed, "products": nativeRequestProductsSealed, "consumed": nativeRequestConsumed, "retired": nativeRequestRetired}
			if st, ok := states[tc.mutation]; ok {
				run.requestAssertion = &nativeRequestAssertion{state: st}
			}
			if pv == 1 {
				run.RequestAudit = tc.selected
			}
			if tc.name == "A-v2-nil-core" {
				run.Capture.core = nil
			}
			owner := run.requestAssertion
			rootPath := run.Layout.RootPath
			var out bytes.Buffer
			sink := &nativeRecordingOutputSink{fn: func([]nativeOutputProduct) error { return nil }}
			control := nativeExportControl(t)
			err = executePreparedNativeBuild(control, run, &out, sink)
			if tc.outcome == "success" {
				if err != nil || out.Len() == 0 || sink.calls != 1 {
					t.Fatalf("legacy/selected success err=%v bytes=%d sink=%d", err, out.Len(), sink.calls)
				}
				control.mu.Lock()
				committed := control.committed
				control.mu.Unlock()
				if !committed || run.requestAssertion != nil {
					t.Fatal("successful path did not commit/clear owner slot")
				}
				if tc.selected && (owner.state != nativeRequestConsumed) {
					t.Fatal("selected owner not consumed")
				}
				if _, err := os.Lstat(rootPath); !os.IsNotExist(err) {
					t.Fatalf("run root remains: %v", err)
				}
				return
			}
			wantCode, wantCause := "ADMISSION", "native request audit owner unavailable"
			if tc.outcome == "oldInternal" {
				wantCode, wantCause = "INTERNAL", "native capture rejected: prepared: uninitialized"
			}
			var f *nativeBuildFailure
			if !errors.As(err, &f) || f.Code != wantCode || f.Phase != "" || f.Step != 0 || f.RunID != "" || f.Cause.Error() != wantCause || out.Len() != 0 || sink.calls != 0 || run.Layout != nil {
				t.Fatalf("failure=%+v err=%v stdout=%d sink=%d", f, err, out.Len(), sink.calls)
			}
			if (owner != nil && owner.state != nativeRequestRetired) || run.requestAssertion != nil || run.Layout != nil {
				t.Fatalf("owner state=%v slot=%p layout=%p", func() nativeRequestAssertionState {
					if owner == nil {
						return nativeRequestRetired
					}
					return owner.state
				}(), run.requestAssertion, run.Layout)
			}
			control.mu.Lock()
			committed := control.committed
			control.mu.Unlock()
			if committed {
				t.Fatal("refusal committed publication")
			}
			if _, err := os.Lstat(rootPath); !os.IsNotExist(err) {
				t.Fatalf("run root remains: %v", err)
			}
		})
	}
	// A real cleanup override occurs before phase execution: B alignment refusal
	// enters cleanup after the test-owned root is renamed and identity verification fails.
	root := makeNativeRequestBuiltinFixture(t, 0)
	home := nativeRequestTestHome(t)
	run, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
	if err != nil {
		t.Fatal(err)
	}
	owner := run.requestAssertion
	saved := run.Layout.RunID
	original := run.Layout.RootPath
	displaced := original + "-held"
	run.RequestAudit = false
	if err := os.Rename(original, displaced); err != nil {
		t.Fatal(err)
	}
	var out bytes.Buffer
	sink := &nativeRecordingOutputSink{fn: func([]nativeOutputProduct) error { return nil }}
	control := nativeExportControl(t)
	err = executePreparedNativeBuild(control, run, &out, sink)
	var f *nativeBuildFailure
	if !errors.As(err, &f) || f.Code != "CLEANUP" || f.Phase != "" || f.Step != 0 || f.RunID != saved || !strings.Contains(f.Cause.Error(), saved+" cleanup failed") || !strings.Contains(f.Cause.Error(), "run pathname identity") || out.Len() != 0 || sink.calls != 0 || owner.state != nativeRequestRetired || run.requestAssertion != nil || run.Layout != nil {
		t.Fatalf("cleanup override=%+v err=%v owner=%v slot=%p", f, err, owner.state, run.requestAssertion)
	}
	control.mu.Lock()
	committed := control.committed
	control.mu.Unlock()
	if committed {
		t.Fatal("cleanup failure committed")
	}
	if _, err := os.Lstat(displaced); err != nil {
		t.Fatalf("test-owned displaced residue missing: %v", err)
	}
	if err := os.Rename(displaced, original); err != nil {
		t.Fatal(err)
	}
	run.Layout = nil
	_ = run.Close()
	_ = os.RemoveAll(original)
}

func TestNativeRequestAuditCompletionBranchesAndPublicationOrder(t *testing.T) {
	for _, tc := range []struct {
		name     string
		version  int
		selected bool
		schema   string
	}{
		{"v1", 1, false, "kiln.native-run.v1"}, {"v2", 2, false, "kiln.native-run.v2"}, {"selected", 2, true, "kiln.native-request-audit.v1"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := makeNativeRequestBuiltinFixture(t, 0)
			home := nativeRequestTestHome(t)
			run, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: tc.version, requestAudit: tc.selected})
			if err != nil {
				t.Fatal(err)
			}
			owner := run.requestAssertion
			rootPath := run.Layout.RootPath
			writer := &nativeCountWriter{n: -1}
			control := nativeExportControl(t)
			var order []string
			sink := &nativeRecordingOutputSink{fn: func(_ []nativeOutputProduct) error {
				control.mu.Lock()
				committed := control.committed
				control.mu.Unlock()
				if !committed || run.Layout != nil {
					t.Fatal("sink observed precommit or uncleaned run")
				}
				if tc.selected && (owner.state != nativeRequestConsumed || run.requestAssertion != nil) {
					t.Fatal("sink observed unconsumed owner")
				}
				order = append(order, "sink")
				return nil
			}}
			orderedWriter := writerFunc(func(p []byte) (int, error) {
				control.mu.Lock()
				committedAtWriter := control.committed
				control.mu.Unlock()
				if sink.calls != 1 || !committedAtWriter || run.Layout != nil {
					t.Fatal("stdout ran before sink/commit/cleanup")
				}
				if tc.selected && (owner.state != nativeRequestConsumed || run.requestAssertion != nil) {
					t.Fatal("stdout observed unconsumed selected owner")
				}
				if _, err := os.Lstat(rootPath); !os.IsNotExist(err) {
					t.Fatalf("stdout ran before root cleanup: %v", err)
				}
				order = append(order, "stdout")
				return writer.Write(p)
			})
			if err := executePreparedNativeBuild(control, run, orderedWriter, sink); err != nil {
				t.Fatal(err)
			}
			if writer.writes != 1 || len(writer.data) == 0 || writer.data[len(writer.data)-1] != '\n' || bytes.Count(writer.data, []byte("\n")) != 1 || sink.calls != 1 || !reflect.DeepEqual(order, []string{"sink", "stdout"}) {
				t.Fatalf("writes=%d sink=%d order=%v receipt=%q", writer.writes, sink.calls, order, writer.data)
			}
			var receipt struct {
				Schema string `json:"schema"`
			}
			if err := json.Unmarshal(writer.data, &receipt); err != nil || receipt.Schema != tc.schema {
				t.Fatalf("schema=%q err=%v", receipt.Schema, err)
			}
			control.mu.Lock()
			committed := control.committed
			control.mu.Unlock()
			if !committed {
				t.Fatal("successful receipt was not committed")
			}
			if tc.selected && (owner.state != nativeRequestConsumed || run.requestAssertion != nil) {
				t.Fatal("selected owner was not consumed/cleared")
			}
			if _, err := os.Lstat(rootPath); !os.IsNotExist(err) {
				t.Fatalf("root not cleaned: %v", err)
			}
		})
	}
	// After successful cleanup/Make/commit, sink refusal is OUTPUT and stdout
	// is not attempted; writer failures are one-shot INTERNAL outcomes.
	t.Run("sink and stdout failures are one shot", func(t *testing.T) {
		for _, kind := range []string{"sink", "writer", "short"} {
			t.Run(kind, func(t *testing.T) {
				root := makeNativeRequestBuiltinFixture(t, 0)
				home := nativeRequestTestHome(t)
				run, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
				if err != nil {
					t.Fatal(err)
				}
				owner, rootPath := run.requestAssertion, run.Layout.RootPath
				control := nativeExportControl(t)
				var writes int
				writer := writerFunc(func(p []byte) (int, error) {
					writes++
					if kind == "writer" {
						return 0, syscall.EIO
					}
					if kind == "short" {
						return len(p) - 1, nil
					}
					return len(p), nil
				})
				sinkErr := errors.New("sink refused products")
				sink := &nativeRecordingOutputSink{fn: func([]nativeOutputProduct) error {
					if run.Layout != nil {
						t.Fatal("sink before cleanup")
					}
					if kind == "sink" {
						return sinkErr
					}
					return nil
				}}
				err = executePreparedNativeBuild(control, run, writer, sink)
				var failure *nativeBuildFailure
				if !errors.As(err, &failure) {
					t.Fatalf("failure=%v", err)
				}
				if kind == "sink" {
					if failure.Code != "OUTPUT" || failure.Phase != "" || failure.Step != 0 || failure.RunID != "" || !errors.Is(failure, sinkErr) || writes != 0 {
						t.Fatalf("failure=%+v writes=%d", failure, writes)
					}
				} else {
					wantCause := error(syscall.EIO)
					if kind == "short" {
						wantCause = io.ErrShortWrite
					}
					if failure.Code != "INTERNAL" || failure.Phase != "" || failure.Step != 0 || failure.RunID != "" || writes != 1 || !errors.Is(failure.Cause, wantCause) {
						t.Fatalf("failure=%+v wantCause=%v writes=%d", failure, wantCause, writes)
					}
				}
				control.mu.Lock()
				committed := control.committed
				control.mu.Unlock()
				if !committed || sink.calls != 1 || owner.state != nativeRequestConsumed || run.requestAssertion != nil {
					t.Fatalf("commit=%v sink=%d owner=%v slot=%p", committed, sink.calls, owner.state, run.requestAssertion)
				}
				if _, err := os.Lstat(rootPath); !os.IsNotExist(err) {
					t.Fatalf("root remains: %v", err)
				}
			})
		}
	})
	t.Run("deadline at publication after Make", func(t *testing.T) {
		root := makeNativeRequestBuiltinFixture(t, 0)
		home := nativeRequestTestHome(t)
		run, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
		if err != nil {
			t.Fatal(err)
		}
		owner := run.requestAssertion
		rootPath := run.Layout.RootPath
		ctx, cancel := context.WithCancel(context.Background())
		defer cancel()
		control := &nativeBuildControl{ctx: ctx, cancel: cancel, deadline: time.Now().Add(-time.Second)}
		var out bytes.Buffer
		sink := &nativeRecordingOutputSink{fn: func([]nativeOutputProduct) error { return nil }}
		err = executePreparedNativeBuild(control, run, &out, sink)
		var f *nativeBuildFailure
		if !errors.As(err, &f) || f.Code != "TIMEOUT" || f.Phase != "" || f.Step != 0 || f.RunID != "" || !errors.Is(f, context.DeadlineExceeded) || out.Len() != 0 || sink.calls != 0 || owner.state != nativeRequestConsumed || run.requestAssertion != nil || run.Capture.nextPhase != 2 || run.Capture.nextInvocation != len(run.Capture.invocations) || !run.Capture.productsCaptured {
			t.Fatalf("timeout=%+v err=%v owner=%v", f, err, owner.state)
		}
		control.mu.Lock()
		committed := control.committed
		control.mu.Unlock()
		if committed {
			t.Fatal("deadline committed")
		}
		if _, err := os.Lstat(rootPath); !os.IsNotExist(err) {
			t.Fatalf("root remains: %v", err)
		}
	})
}

type writerFunc func([]byte) (int, error)

func (f writerFunc) Write(p []byte) (int, error) { return f(p) }

func TestNativeRequestAuditFailureRetirementMatrix(t *testing.T) {
	for _, tc := range []struct {
		name, build, code, phase, cause string
		step                            int
	}{{"build-step", "kiln 1\napp:\n  build:\n    remove missing\n  test:\n    mkdir test-marker\n", "STEP", "build", "no such file or directory", 1}, {"test-step", "kiln 1\napp:\n  build:\n    mkdir build-marker\n  test:\n    remove missing\n", "STEP", "test", "no such file or directory", 1}, {"transfer-output", "kiln 1\napp:\n  outputs: missing.bin\n  build:\n    mkdir build-marker\n  test:\n    mkdir test-marker\n", "OUTPUT", "build", "output", 0}} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			pkg := filepath.Join(root, "demo")
			if err := os.Mkdir(pkg, 0o700); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(tc.build), 0o600); err != nil {
				t.Fatal(err)
			}
			home := nativeRequestTestHome(t)
			run, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
			if err != nil {
				t.Fatal(err)
			}
			owner := run.requestAssertion
			savedID, rootPath := run.Layout.RunID, run.Layout.RootPath
			var out bytes.Buffer
			sink := &nativeRecordingOutputSink{fn: func([]nativeOutputProduct) error { return nil }}
			control := nativeExportControl(t)
			err = executePreparedNativeBuild(control, run, &out, sink)
			var f *nativeBuildFailure
			if !errors.As(err, &f) || f.Code != tc.code || f.Phase != tc.phase || f.Step != tc.step || f.RunID != savedID || !nativeLowerHex(f.RunID) || !strings.Contains(strings.ToLower(f.Cause.Error()), tc.cause) || !errors.Is(f.Cause, syscall.ENOENT) || (tc.code == "OUTPUT" && f.Cause.Error() != `output "missing.bin": `+syscall.ENOENT.Error()) || out.Len() != 0 || sink.calls != 0 || owner.state != nativeRequestRetired || run.requestAssertion != nil || run.Layout != nil {
				t.Fatalf("failure=%+v err=%v owner=%v slot=%p", f, err, owner.state, run.requestAssertion)
			}
			control.mu.Lock()
			committed := control.committed
			control.mu.Unlock()
			if committed {
				t.Fatal("failure committed")
			}
			if _, err := os.Lstat(rootPath); !os.IsNotExist(err) {
				t.Fatalf("failure left run root: %v", err)
			}
		})
	}
	t.Run("product seal refusal after transfer", func(t *testing.T) {
		root := makeNativeRequestBuiltinFixture(t, 0)
		home := nativeRequestTestHome(t)
		run, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
		if err != nil {
			t.Fatal(err)
		}
		owner := run.requestAssertion
		owner.outputPaths = []string{"unexpected.bin"}
		savedID, rootPath := run.Layout.RunID, run.Layout.RootPath
		var out bytes.Buffer
		sink := &nativeRecordingOutputSink{fn: func([]nativeOutputProduct) error { return nil }}
		control := nativeExportControl(t)
		err = executePreparedNativeBuild(control, run, &out, sink)
		var f *nativeBuildFailure
		if !errors.As(err, &f) || f.Code != "OUTPUT" || f.Phase != "build" || f.Step != 0 || f.RunID != savedID || f.Cause.Error() != "native request assertion products refused" || out.Len() != 0 || sink.calls != 0 || owner.state != nativeRequestRetired || run.requestAssertion != nil || run.Layout != nil || run.Capture.nextPhase != 1 {
			t.Fatalf("product refusal=%+v err=%v", f, err)
		}
		control.mu.Lock()
		committed := control.committed
		control.mu.Unlock()
		if committed {
			t.Fatal("product refusal committed")
		}
		if _, err := os.Lstat(rootPath); !os.IsNotExist(err) {
			t.Fatalf("product refusal left root: %v", err)
		}
	})
	// Successful builtin phases followed by a real owned descriptor-close
	// failure exercise cleanup override without a child or injected callback.
	t.Run("cleanup-after-finish", func(t *testing.T) {
		root := makeNativeRequestBuiltinFixture(t, 0)
		home := nativeRequestTestHome(t)
		run, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
		if err != nil {
			t.Fatal(err)
		}
		owner := run.requestAssertion
		saved := run.Layout.RunID
		rootPath := run.Layout.RootPath
		if err := run.Layout.dirs["runner"].Close(); err != nil {
			t.Fatal(err)
		}
		var out bytes.Buffer
		sink := &nativeRecordingOutputSink{fn: func([]nativeOutputProduct) error { return nil }}
		control := nativeExportControl(t)
		err = executePreparedNativeBuild(control, run, &out, sink)
		var f *nativeBuildFailure
		if !errors.As(err, &f) || f.Code != "CLEANUP" || f.Phase != "" || f.Step != 0 || f.RunID != saved || !strings.Contains(f.Cause.Error(), "identity check before cleanup") || !strings.Contains(f.Cause.Error(), "held runner directory") || out.Len() != 0 || sink.calls != 0 || owner.state != nativeRequestRetired || run.requestAssertion != nil || run.Layout != nil || run.Capture.nextPhase != 2 || run.Capture.nextInvocation != len(run.Capture.invocations) || !run.Capture.productsCaptured {
			t.Fatalf("cleanup-after-finish=%+v err=%v", f, err)
		}
		control.mu.Lock()
		committed := control.committed
		control.mu.Unlock()
		if committed {
			t.Fatal("cleanup failure committed")
		}
		if _, err := os.Lstat(rootPath); err != nil {
			t.Fatalf("owned residue not preserved: %v", err)
		}
	})
	t.Run("close-only", func(t *testing.T) {
		root := makeNativeRequestBuiltinFixture(t, 0)
		home := nativeRequestTestHome(t)
		run, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
		if err != nil {
			t.Fatal(err)
		}
		owner := run.requestAssertion
		rootPath := run.Layout.RootPath
		if err := run.Close(); err != nil {
			t.Fatal(err)
		}
		if owner.state != nativeRequestRetired || run.requestAssertion != nil {
			t.Fatal("Close did not retire/clear owner")
		}
		if _, err := os.Lstat(rootPath); err != nil {
			t.Fatalf("close-only erased owned root: %v", err)
		}
		t.Cleanup(func() { _ = os.RemoveAll(rootPath) })
	})
	t.Run("finish-sequence", func(t *testing.T) {
		root := makeNativeRequestBuiltinFixture(t, 0)
		home := nativeRequestTestHome(t)
		run, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
		if err != nil {
			t.Fatal(err)
		}
		owner := run.requestAssertion
		savedID := run.Layout.RunID
		rootPath := run.Layout.RootPath
		run.Plan.Phases = run.Plan.Phases[:1]
		var out bytes.Buffer
		sink := &nativeRecordingOutputSink{fn: func([]nativeOutputProduct) error { return nil }}
		control := nativeExportControl(t)
		err = executePreparedNativeBuild(control, run, &out, sink)
		var f *nativeBuildFailure
		if !errors.As(err, &f) || f.Code != "ADMISSION" || f.Phase != "" || f.Step != 0 || f.RunID != savedID || f.Cause.Error() != "native capture execution did not complete its prepared sequence" || out.Len() != 0 || sink.calls != 0 || owner.state != nativeRequestRetired || run.requestAssertion != nil || run.Layout != nil {
			t.Fatalf("finish failure=%+v err=%v", f, err)
		}
		control.mu.Lock()
		committed := control.committed
		control.mu.Unlock()
		if committed {
			t.Fatal("finish failure committed")
		}
		if _, err := os.Lstat(rootPath); !os.IsNotExist(err) {
			t.Fatalf("finish failure left root: %v", err)
		}
	})
	root := makeNativeRequestBuiltinFixture(t, 0)
	home := nativeRequestTestHome(t)
	run, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
	if err != nil {
		t.Fatal(err)
	}
	owner := run.requestAssertion
	savedID, rootPath := run.Layout.RunID, run.Layout.RootPath
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	control := &nativeBuildControl{ctx: ctx, cancel: cancel, deadline: time.Now().Add(nativeInvocationLimit)}
	var out bytes.Buffer
	sink := &nativeRecordingOutputSink{fn: func([]nativeOutputProduct) error { return nil }}
	err = executePreparedNativeBuild(control, run, &out, sink)
	var f *nativeBuildFailure
	if !errors.As(err, &f) || f.Code != "CANCELLED" || f.Phase != "build" || f.Step != 1 || f.RunID != savedID || !errors.Is(f.Cause, context.Canceled) || out.Len() != 0 || sink.calls != 0 || owner.state != nativeRequestRetired || run.requestAssertion != nil || run.Layout != nil {
		t.Fatalf("cancel=%+v err=%v", f, err)
	}
	control.mu.Lock()
	committed := control.committed
	control.mu.Unlock()
	if committed {
		t.Fatal("cancel committed")
	}
	if _, err := os.Lstat(rootPath); !os.IsNotExist(err) {
		t.Fatalf("cancel left root: %v", err)
	}
	t.Run("controlled timeout", func(t *testing.T) {
		root := makeNativeRequestBuiltinFixture(t, 0)
		home := nativeRequestTestHome(t)
		run, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
		if err != nil {
			t.Fatal(err)
		}
		owner := run.requestAssertion
		savedID, rootPath := run.Layout.RunID, run.Layout.RootPath
		ctx, cancel := context.WithCancel(context.Background())
		defer cancel()
		control := &nativeBuildControl{ctx: ctx, cancel: cancel, deadline: time.Now().Add(nativeInvocationLimit)}
		control.acceptTimeout()
		var out bytes.Buffer
		sink := &nativeRecordingOutputSink{fn: func([]nativeOutputProduct) error { return nil }}
		err = executePreparedNativeBuild(control, run, &out, sink)
		var f *nativeBuildFailure
		if !errors.As(err, &f) || f.Code != "TIMEOUT" || f.Phase != "build" || f.Step != 1 || f.RunID != savedID || !errors.Is(f.Cause, context.DeadlineExceeded) || out.Len() != 0 || sink.calls != 0 || owner.state != nativeRequestRetired || run.requestAssertion != nil || run.Layout != nil {
			t.Fatalf("timeout=%+v err=%v", f, err)
		}
		control.mu.Lock()
		committed := control.committed
		control.mu.Unlock()
		if committed {
			t.Fatal("timeout committed")
		}
		if _, err := os.Lstat(rootPath); !os.IsNotExist(err) {
			t.Fatalf("timeout left root: %v", err)
		}
	})
}
