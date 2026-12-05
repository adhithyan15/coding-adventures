//go:build linux && amd64

package main

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"strings"
	"syscall"
	"testing"
	"time"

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
