//go:build linux && amd64

package main

import (
	"bytes"
	"errors"
	"os"
	"strings"
	"syscall"
	"testing"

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
