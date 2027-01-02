package main

import (
	"bytes"
	"context"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
)

type configCountingRootOpener struct{ calls int }

func (o *configCountingRootOpener) OpenRoot(string, []string) (RootedFixtureFS, error) {
	o.calls++
	return nil, errors.New("unexpected source open")
}

type configCountingRunner struct{ calls int }

func (r *configCountingRunner) Run(context.Context, CommandSpec) CommandResult {
	r.calls++
	return CommandResult{StartErr: errors.New("unexpected process start")}
}

type configCountingExportOpener struct{ calls int }

func (o *configCountingExportOpener) OpenExport(string) (io.ReadCloser, error) {
	o.calls++
	return nil, errors.New("unexpected export open")
}

func TestRunCLIRejectsEnvironmentOutsideOwnedScratchBeforeHostCalls(t *testing.T) {
	parent := t.TempDir()
	scratch := filepath.Join(parent, "owned")
	runner := &configCountingRunner{}
	roots := &configCountingRootOpener{}
	exports := &configCountingExportOpener{}
	args := []string{
		"-root", filepath.Join(parent, "source"),
		"-expected-head", strings.Repeat("a", 40),
		"-go-bin", filepath.Join(parent, "tools", "go"),
		"-git-bin", filepath.Join(parent, "tools", "git"),
		"-scratch-root", scratch,
		"-go-cache", filepath.Join(parent, "owned-other", "cache"),
		"-module-cache", filepath.Join(scratch, "modules"),
		"-home", filepath.Join(scratch, "home"),
		"-path", filepath.Join(parent, "tools"),
	}
	var stdout, stderr bytes.Buffer
	code := RunCLI(args, bytes.NewReader(nil), &stdout, &stderr, roots, runner, exports)
	if code != 2 || stdout.Len() != 0 || !strings.Contains(stderr.String(), "below the owned scratch root") {
		t.Fatalf("outside scratch path was not refused as usage: code=%d out=%q err=%q", code, stdout.String(), stderr.String())
	}
	if roots.calls != 0 || runner.calls != 0 || exports.calls != 0 {
		t.Fatalf("invalid config reached host capabilities: roots=%d runner=%d exports=%d", roots.calls, runner.calls, exports.calls)
	}
}

func TestCLIBuildContextsAndPATHAreExplicit(t *testing.T) {
	for _, context := range [][2]string{{"linux", "amd64"}, {"linux", "386"}, {"windows", "amd64"}} {
		if !supportedMetadataContext(context[0], context[1]) {
			t.Fatalf("supported context rejected: %v", context)
		}
	}
	if supportedMetadataContext("darwin", "amd64") || supportedMetadataContext("windows", "386") {
		t.Fatal("unsupported metadata context accepted")
	}
	root := filepath.Join(string(filepath.Separator), "owned", "scratch")
	if err := validateCLIEnvironmentPaths(root, filepath.Join(root, "cache"), filepath.Join(root, "modules"), filepath.Join(root, "home"), string(filepath.Separator)+"bin"+string(filepath.ListSeparator)+"relative"); err == nil {
		t.Fatal("relative PATH entry accepted")
	}
	if err := validateCLIEnvironmentPaths(root, filepath.Join(root, "cache"), filepath.Join(root, "modules"), filepath.Join(root, "home"), string(filepath.ListSeparator)+"/bin"); err == nil {
		t.Fatal("empty PATH entry accepted")
	}
}

type injectedSink struct {
	writeN     int
	writeErr   error
	syncErr    error
	closeErr   error
	closes     int
	panicWrite any
	trace      *[]string
}

func (s *injectedSink) Write(p []byte) (int, error) {
	if s.trace != nil {
		*s.trace = append(*s.trace, "write")
	}
	if s.panicWrite != nil {
		panic(s.panicWrite)
	}
	if s.writeN >= 0 {
		return s.writeN, s.writeErr
	}
	return len(p), s.writeErr
}
func (s *injectedSink) Sync() error {
	if s.trace != nil {
		*s.trace = append(*s.trace, "sync")
	}
	return s.syncErr
}
func (s *injectedSink) Close() error {
	s.closes++
	if s.trace != nil {
		*s.trace = append(*s.trace, "close")
	}
	return s.closeErr
}

type injectedStore struct {
	sink      *injectedSink
	createErr error
	trace     *[]string
}

func (s injectedStore) CreateExclusive(string) (SnapshotSink, error) {
	if s.trace != nil {
		*s.trace = append(*s.trace, "create")
	}
	return s.sink, s.createErr
}

type statusValidationRun struct {
	runID      string
	registered int
	sha        string
	size       int64
}

func (r *statusValidationRun) Store() SnapshotStore        { return nil }
func (r *statusValidationRun) Reader() SnapshotReader      { return nil }
func (r *statusValidationRun) Close() error                { return nil }
func (r *statusValidationRun) artifactRunID() string       { return r.runID }
func (r *statusValidationRun) prepareChildSnapshot() error { return nil }
func (r *statusValidationRun) duplicateDirectoryFD() (uintptr, uint64, uint64, error) {
	return 0, 0, 0, nil
}
func (r *statusValidationRun) registerChildSnapshot(sha string, size int64) error {
	r.registered++
	r.sha, r.size = sha, size
	return nil
}

func TestPortableRatioGateAndUnmeasuredManifest(t *testing.T) {
	if err := ValidateRatio(95, 100); err != nil {
		t.Fatalf("95 percent should pass: %v", err)
	}
	if err := ValidateRatio(94, 100); err == nil {
		t.Fatal("94 percent passed the independent threshold")
	}
	if err := ValidateRatio(0, 0); err == nil {
		t.Fatal("zero denominator was accepted")
	}
	manifest := Manifest{InventoryComplete: false, InstrumentationComplete: false, LineMeasured: false, BranchMeasured: false, CoverageStatus: "unmeasured"}
	if manifest.InventoryComplete || manifest.InstrumentationComplete || manifest.LineMeasured || manifest.BranchMeasured || manifest.CoverageStatus != "unmeasured" {
		t.Fatalf("prototype manifest claimed qualification: %#v", manifest)
	}
}

func FuzzWriteSnapshotFaultCombination(f *testing.F) {
	for _, seed := range []byte{0, 1, 2, 3, 4, 5, 6, 7} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, flags byte) {
		writeErr := error(nil)
		syncErr := error(nil)
		closeErr := error(nil)
		if flags&1 != 0 {
			writeErr = errors.New("write fault")
		}
		if flags&2 != 0 {
			syncErr = errors.New("sync fault")
		}
		if flags&4 != 0 {
			closeErr = errors.New("close fault")
		}
		n := -1
		if flags&1 != 0 {
			n = 0
		}
		trace := []string{}
		sink := &injectedSink{writeN: n, writeErr: writeErr, syncErr: syncErr, closeErr: closeErr, trace: &trace}
		result := WriteSnapshot(injectedStore{sink: sink, trace: &trace}, "snapshot.json", []byte("payload"))
		wantTrace := []string{"create", "write"}
		if writeErr == nil && n < 0 {
			wantTrace = append(wantTrace, "sync")
		}
		wantTrace = append(wantTrace, "close")
		if !reflect.DeepEqual(trace, wantTrace) {
			t.Fatalf("fault flags=%d trace=%v want=%v", flags, trace, wantTrace)
		}
		if sink.closes != 1 {
			t.Fatalf("close count=%d flags=%d", sink.closes, flags)
		}
		if writeErr != nil && !errors.Is(result.PrimaryErr, writeErr) {
			t.Fatalf("write primary lost: %#v", result)
		}
		if syncErr != nil && writeErr == nil && !errors.Is(result.PrimaryErr, syncErr) {
			t.Fatalf("sync primary lost: %#v", result)
		}
		if closeErr != nil && !errors.Is(result.CloseErr, closeErr) {
			t.Fatalf("close cleanup lost: %#v", result)
		}
	})
}

func FuzzChildArtifactStatusDecoder(f *testing.F) {
	zeroStatus := 0
	status := ChildArtifactStatus{
		Schema: 1, Complete: true, RunID: "fuzz-status", SourceSHA: strings.Repeat("a", 64),
		BuildContext: "linux/amd64", Toolchain: "go1.26.1", MRunAttempted: true,
		ReportedMRunStatus: &zeroStatus, SnapshotSHA256: strings.Repeat("b", 64), SnapshotSize: 1,
	}
	canonical, err := json.Marshal(status)
	if err != nil {
		f.Fatal(err)
	}
	canonical = append(canonical, '\n')
	f.Add(canonical)
	f.Add([]byte(`{"schema":1,"schema":1}`))
	f.Add([]byte(`{"schema":1,"unknown":true}`))
	f.Add(make([]byte, (16<<10)+1))
	identity := ExecutableIdentity{Path: filepath.Join(f.TempDir(), "test-binary"), SHA256: strings.Repeat("c", 64), Size: 1}
	if !filepath.IsAbs(identity.Path) {
		f.Fatalf("test fixture executable identity is not host-absolute: %q", identity.Path)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		run := &statusValidationRun{runID: "fuzz-status"}
		binding, err := NewRunArtifactBinding(run, run.runID, strings.Repeat("a", 64), "linux/amd64", "go1.26.1", identity)
		if err != nil {
			t.Fatalf("construct valid baseline binding: %v", err)
		}
		got, validateErr := ValidateChildArtifactStatus(CommandResult{
			Started: true, ExitCode: 0, ArtifactStatus: append([]byte(nil), data...),
		}, binding)
		if bytes.Equal(data, canonical) && validateErr != nil {
			t.Fatalf("canonical baseline status rejected: %v", validateErr)
		}
		if len(data) > 16<<10 && validateErr == nil {
			t.Fatalf("oversized status accepted: %d bytes", len(data))
		}
		if validateErr == nil {
			digest, digestErr := hex.DecodeString(got.SnapshotSHA256)
			if !got.Complete || got.Schema != 1 || got.BindError != "" || got.SnapshotPrimaryError != "" || got.SnapshotCloseError != "" || got.ChildDirectoryCloseError != "" || digestErr != nil || len(digest) != 32 || got.SnapshotSize <= 0 || !got.MRunAttempted || got.ReportedMRunStatus == nil || *got.ReportedMRunStatus != 0 || got.RunID != run.runID || got.SourceSHA != binding.sourceSHA || got.BuildContext != binding.buildCtx || got.Toolchain != binding.toolchain || run.registered != 1 || run.sha != got.SnapshotSHA256 || run.size != got.SnapshotSize {
				t.Fatalf("invalid status accepted or registration facts lost: status=%#v run=%#v", got, run)
			}
		} else if run.registered != 0 {
			t.Fatalf("rejected status registered artifact: status=%#v run=%#v err=%v", got, run, validateErr)
		}
	})
}
