//go:build linux

package main

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"syscall"
	"testing"
	"time"
)

func TestWriteSnapshotPreservesPrimaryAndCloseFaults(t *testing.T) {
	writeErr := errors.New("write fault")
	syncErr := errors.New("sync fault")
	closeErr := errors.New("close fault")
	for _, tc := range []struct {
		name string
		sink *injectedSink
		want error
	}{
		{"write-and-close", &injectedSink{writeN: 0, writeErr: writeErr, closeErr: closeErr}, writeErr},
		{"sync-and-close", &injectedSink{writeN: -1, syncErr: syncErr, closeErr: closeErr}, syncErr},
		{"short-write", &injectedSink{writeN: 1, closeErr: closeErr}, io.ErrShortWrite},
	} {
		t.Run(tc.name, func(t *testing.T) {
			trace := []string{}
			tc.sink.trace = &trace
			got := WriteSnapshot(injectedStore{sink: tc.sink, trace: &trace}, "snapshot.json", []byte("payload"))
			if !errors.Is(got.PrimaryErr, tc.want) || !errors.Is(got.CloseErr, closeErr) || tc.sink.closes != 1 {
				t.Fatalf("got %#v close calls %d", got, tc.sink.closes)
			}
			wantTrace := []string{"create", "write", "close"}
			if tc.name == "sync-and-close" {
				wantTrace = []string{"create", "write", "sync", "close"}
			}
			if !reflect.DeepEqual(trace, wantTrace) {
				t.Fatalf("trace=%v want=%v", trace, wantTrace)
			}
		})
	}
}

func TestWriteSnapshotPropagatesCreateError(t *testing.T) {
	marker := errors.New("snapshot create fault")
	trace := []string{}
	got := WriteSnapshot(injectedStore{createErr: marker, trace: &trace}, "snapshot.json", []byte("payload"))
	if !errors.Is(got.PrimaryErr, marker) {
		t.Fatalf("snapshot create error lost: %#v", got)
	}
	if !reflect.DeepEqual(trace, []string{"create"}) {
		t.Fatalf("create failure continued lifecycle: %v", trace)
	}
}

func TestWriteSnapshotClosesOnceWhenWriterPanics(t *testing.T) {
	marker := errors.New("writer panic")
	trace := []string{}
	sink := &injectedSink{writeN: -1, panicWrite: marker, trace: &trace}
	defer func() {
		if got := recover(); got != marker {
			t.Fatalf("panic identity changed: %v", got)
		}
		if sink.closes != 1 {
			t.Fatalf("sink close count=%d", sink.closes)
		}
		if !reflect.DeepEqual(trace, []string{"create", "write", "close"}) {
			t.Fatalf("panic lifecycle trace=%v", trace)
		}
	}()
	_ = WriteSnapshot(injectedStore{sink: sink, trace: &trace}, "snapshot.json", []byte("x"))
}

type injectedReadCloser struct {
	reader    io.Reader
	closeErr  error
	closes    int
	panicRead any
}

func (r *injectedReadCloser) Read(p []byte) (int, error) {
	if r.panicRead != nil {
		panic(r.panicRead)
	}
	return r.reader.Read(p)
}
func (r *injectedReadCloser) Close() error { r.closes++; return r.closeErr }

func TestReadBoundedAndCloseLimitAndCleanup(t *testing.T) {
	closeErr := errors.New("reader close fault")
	for _, tc := range []struct {
		name, input string
		max         int64
		wantErr     error
		closeErr    error
	}{
		{"exact-limit", "1234", 4, nil, nil},
		{"over-limit", "12345", 4, ErrInputTooLarge, closeErr},
	} {
		t.Run(tc.name, func(t *testing.T) {
			r := &injectedReadCloser{reader: strings.NewReader(tc.input), closeErr: tc.closeErr}
			data, err := ReadBoundedAndClose(r, tc.max)
			if tc.wantErr == nil {
				if err != nil || string(data) != tc.input {
					t.Fatalf("data=%q err=%v", data, err)
				}
			} else if !errors.Is(err, tc.wantErr) || !errors.Is(err, tc.closeErr) {
				t.Fatalf("err=%v", err)
			}
			if r.closes != 1 {
				t.Fatalf("close count=%d", r.closes)
			}
		})
	}
}

func TestExportCloseTrackingObservesExactLimitAndCloseError(t *testing.T) {
	closeErr := errors.New("export close fault")
	inner := &injectedReadCloser{reader: strings.NewReader("four"), closeErr: closeErr}
	tracker, err := NewCloseTrackingExportOpener(oneExport{inner}, 4, nil)
	if err != nil {
		t.Fatal(err)
	}
	reader, err := tracker.OpenExport("pinned.export")
	if err != nil {
		t.Fatal(err)
	}
	data, err := io.ReadAll(reader)
	if err != nil || string(data) != "four" {
		t.Fatalf("data=%q err=%v", data, err)
	}
	if err := tracker.CloseAll(); !errors.Is(err, closeErr) {
		t.Fatalf("CloseAll err=%v", err)
	}
	if inner.closes != 1 {
		t.Fatalf("export closes=%d", inner.closes)
	}
}

func TestExportAllowlistReadFaultAndCloseFaultAreBothRetained(t *testing.T) {
	readErr := errors.New("export read fault")
	closeErr := errors.New("export close fault")
	inner := &injectedReadCloser{reader: faultingReader{err: readErr}, closeErr: closeErr}
	tracker, err := NewCloseTrackingExportOpener(oneExport{inner}, 64, map[string]bool{"exact.export": true})
	if err != nil {
		t.Fatal(err)
	}
	if _, err := tracker.OpenExport("other.export"); err == nil {
		t.Fatal("unlisted export path accepted")
	}
	reader, err := tracker.OpenExport("exact.export")
	if err != nil {
		t.Fatal(err)
	}
	if _, err := io.ReadAll(reader); !errors.Is(err, readErr) {
		t.Fatalf("read err=%v", err)
	}
	if err := tracker.CloseAll(); !errors.Is(err, readErr) || !errors.Is(err, closeErr) {
		t.Fatalf("closeall err=%v", err)
	}
	if inner.closes != 1 {
		t.Fatalf("close count=%d", inner.closes)
	}
}

type faultingReader struct{ err error }

func (r faultingReader) Read([]byte) (int, error) { return 0, r.err }

func TestReadBoundedAndClosePreservesPanicAndCloses(t *testing.T) {
	marker := errors.New("read panic")
	r := &injectedReadCloser{reader: strings.NewReader("x"), panicRead: marker}
	defer func() {
		if got := recover(); got != marker {
			t.Fatalf("panic identity=%v", got)
		}
		if r.closes != 1 {
			t.Fatalf("close count=%d", r.closes)
		}
	}()
	_, _ = ReadBoundedAndClose(r, 10)
}

type injectedSnapshotReader struct{ err error }

func (r injectedSnapshotReader) ReadOwned(string, int64) ([]byte, error) {
	return nil, r.err
}

func TestReadSnapshotPropagatesReaderError(t *testing.T) {
	marker := errors.New("snapshot read fault")
	got := ReadSnapshot(injectedSnapshotReader{err: marker}, "snapshot.json", 1024)
	if !errors.Is(got.Err, marker) {
		t.Fatalf("snapshot read error lost: %#v", got)
	}
}

type executableFileFault struct {
	file      *os.File
	statErr   error
	readErr   error
	closeErr  error
	closeCall int
}

func (f *executableFileFault) Read(p []byte) (int, error) {
	if f.readErr != nil {
		return 0, f.readErr
	}
	return f.file.Read(p)
}
func (f *executableFileFault) Stat() (os.FileInfo, error) {
	if f.statErr != nil {
		return nil, f.statErr
	}
	return f.file.Stat()
}
func (f *executableFileFault) Fd() uintptr { return f.file.Fd() }
func (f *executableFileFault) Close() error {
	f.closeCall++
	return errors.Join(f.file.Close(), f.closeErr)
}

type executableOpenFunc func(string) (executableFile, error)

func (f executableOpenFunc) Open(path string) (executableFile, error)           { return f(path) }
func (f executableOpenFunc) OpenPinnedProc(path string) (executableFile, error) { return f(path) }

func TestNativeRunnerSeparatesExecutableAndProbeCleanupErrors(t *testing.T) {
	parent := scratchTempDir(t, "exec-cleanup-")
	parentRoot, err := (nativeArtifactRunFactory{}).OpenParentRoot(parent)
	if err != nil {
		t.Fatal(err)
	}
	defer parentRoot.Close()
	run, err := parentRoot.CreateRun("exec-cleanup-run")
	if err != nil {
		t.Fatal(err)
	}
	defer run.Close()
	identity, err := InspectExecutable(testExecutable(t, "true"))
	if err != nil {
		t.Fatal(err)
	}
	binding, err := NewRunArtifactBinding(run, "exec-cleanup-run", strings.Repeat("a", 64), "linux/amd64", "go1.26.1", identity)
	if err != nil {
		t.Fatal(err)
	}
	probeClose := errors.New("injected procfs probe close fault")
	var opened []*executableFileFault
	opener := executableOpenFunc(func(path string) (executableFile, error) {
		file, err := os.Open(path)
		if err != nil {
			return nil, err
		}
		fault := &executableFileFault{file: file}
		if strings.Contains(path, "/proc/") {
			fault.closeErr = probeClose
		}
		opened = append(opened, fault)
		return fault, nil
	})
	result := (NativeCommandRunner{files: opener}).Run(context.Background(), CommandSpec{Path: identity.Path, Dir: parent, Env: testChildEnvironment(t, "linux", "amd64", parent), Timeout: time.Second, OutputLimit: 1024, Artifact: binding})
	if result.Started || result.StartErr == nil || errors.Is(result.StartErr, probeClose) || !errors.Is(result.CleanupErr, probeClose) {
		t.Fatalf("probe close error classification: %#v", result)
	}
	if len(opened) != 2 || opened[0].closeCall != 1 || opened[1].closeCall != 1 {
		t.Fatalf("executable/probe close counts: %#v", opened)
	}
}

func TestTestExecutableCanonicalizesExplicitPathSymlink(t *testing.T) {
	root := scratchTempDir(t, "test-executable-path-")
	target := filepath.Join(root, "owned-true")
	data, err := os.ReadFile(testGoBinary(t))
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(target, data, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.Chmod(target, 0o700); err != nil {
		t.Fatal(err)
	}
	aliasDir := filepath.Join(root, "bin")
	if err := os.Mkdir(aliasDir, 0o700); err != nil {
		t.Fatal(err)
	}
	alias := filepath.Join(aliasDir, "true")
	if err := os.Symlink(target, alias); err != nil {
		t.Fatal(err)
	}
	missingDir := filepath.Join(root, "empty-bin")
	if err := os.Mkdir(missingDir, 0o700); err != nil {
		t.Fatal(err)
	}
	resolved, err := resolveTestExecutable(missingDir+string(os.PathListSeparator)+aliasDir, "true")
	if err != nil || resolved != target {
		t.Fatalf("explicit path did not continue to and canonicalize the valid alias: resolved=%q want=%q err=%v", resolved, target, err)
	}
	if _, err := resolveTestExecutable(aliasDir+string(os.PathListSeparator), "true"); err == nil {
		t.Fatal("empty path-list element accepted")
	}
	if _, err := resolveTestExecutable("relative"+string(os.PathListSeparator)+aliasDir, "true"); err == nil {
		t.Fatal("relative path-list element accepted")
	}
	if _, err := InspectExecutable(alias); !errors.Is(err, syscall.ELOOP) {
		t.Fatalf("production executable inspection followed or otherwise accepted symlink alias: %v", err)
	}
	identity, err := InspectExecutable(resolved)
	if err != nil {
		t.Fatalf("production executable inspection rejected canonical regular target: %v", err)
	}
	wantDigest := sha256.Sum256(data)
	if identity.Path != target || identity.Size != int64(len(data)) || identity.SHA256 != hex.EncodeToString(wantDigest[:]) {
		t.Fatalf("canonical executable identity mismatch: got=%#v size=%d digest=%x", identity, len(data), wantDigest)
	}
}

func TestNativeRunnerSeparatesExecutableOpenCleanupError(t *testing.T) {
	parent := scratchTempDir(t, "exec-open-cleanup-")
	parentRoot, err := (nativeArtifactRunFactory{}).OpenParentRoot(parent)
	if err != nil {
		t.Fatal(err)
	}
	defer parentRoot.Close()
	run, err := parentRoot.CreateRun("exec-open-cleanup-run")
	if err != nil {
		t.Fatal(err)
	}
	defer run.Close()
	identity, err := InspectExecutable(testExecutable(t, "true"))
	if err != nil {
		t.Fatal(err)
	}
	binding, err := NewRunArtifactBinding(run, "exec-open-cleanup-run", strings.Repeat("b", 64), "linux/amd64", "go1.26.1", identity)
	if err != nil {
		t.Fatal(err)
	}
	readErr := errors.New("injected executable read fault")
	closeErr := errors.New("injected executable close fault")
	var opened *executableFileFault
	opener := executableOpenFunc(func(path string) (executableFile, error) {
		file, err := os.Open(path)
		if err != nil {
			return nil, err
		}
		opened = &executableFileFault{file: file, readErr: readErr, closeErr: closeErr}
		return opened, nil
	})
	result := (NativeCommandRunner{files: opener}).Run(context.Background(), CommandSpec{Path: identity.Path, Dir: parent, Env: testChildEnvironment(t, "linux", "amd64", parent), Timeout: time.Second, OutputLimit: 1024, Artifact: binding})
	if result.Started || !errors.Is(result.StartErr, readErr) || errors.Is(result.StartErr, closeErr) || !errors.Is(result.CleanupErr, closeErr) {
		t.Fatalf("executable open cleanup classification: %#v", result)
	}
	if opened == nil || opened.closeCall != 1 {
		t.Fatalf("executable close count: %#v", opened)
	}
}

type oneExport struct{ reader io.ReadCloser }

func (o oneExport) OpenExport(string) (io.ReadCloser, error) { return o.reader, nil }

func TestNativeRunnerSeparatesNormalExitAndSignalAndCancellation(t *testing.T) {
	runner := NativeCommandRunner{}
	env := testChildEnvironment(t, "linux", "amd64", scratchTestRoot(t))
	base := CommandSpec{Path: "/bin/sh", Args: []string{"-c", "exit 7"}, Dir: fixtureDataRootForTest(), Env: env, Timeout: 3 * time.Second, OutputLimit: 1024}
	ordinary := runner.Run(context.Background(), base)
	if !ordinary.Started || ordinary.ExitCode != 7 || ordinary.Signal != "" || ordinary.WaitErr != nil {
		t.Fatalf("ordinary exit: %#v", ordinary)
	}
	base.Args = []string{"-c", "kill -TERM $$"}
	signaled := runner.Run(context.Background(), base)
	if !signaled.Started || signaled.Signal == "" || signaled.ExitCode == 0 {
		t.Fatalf("signal result: %#v", signaled)
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	base.Args = []string{"-c", "sleep 1"}
	canceled := runner.Run(ctx, base)
	if !canceled.Canceled || canceled.StartErr == nil {
		t.Fatalf("pre-canceled start/result: %#v", canceled)
	}
	base.Path = "/bin/sleep"
	base.Args = []string{"1"}
	base.Timeout = 30 * time.Millisecond
	timed := runner.Run(context.Background(), base)
	if !timed.TimedOut {
		t.Fatalf("timeout flag missing: %#v", timed)
	}
	base.Path = "/bin/sh"
	base.Args = []string{"-c", "printf abcdef"}
	base.Timeout = time.Second
	base.OutputLimit = 3
	limited := runner.Run(context.Background(), base)
	if !limited.StdoutTruncated || string(limited.Stdout) != "abc" {
		t.Fatalf("output cap result: %#v", limited)
	}
}

func TestNativeRunnerRejectsUnboundedCommandOutputCapBeforeStart(t *testing.T) {
	spec := CommandSpec{Path: "/bin/true", Dir: fixtureDataRootForTest(), Env: testChildEnvironment(t, "linux", "amd64", scratchTestRoot(t)), Timeout: time.Second, OutputLimit: maxCommandOutputLimit + 1}
	result := (NativeCommandRunner{}).Run(context.Background(), spec)
	if result.Started || result.StartErr == nil {
		t.Fatalf("unbounded output command started: %#v", result)
	}
}

func TestNativeRootNamesRepeatableSorted(t *testing.T) {
	root := scratchTempDir(t, "names-")
	for _, name := range []string{"z.go", "a.go", "m.go"} {
		if err := os.WriteFile(filepath.Join(root, name), []byte("x"), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	fs, err := (NativeRootedFixtureFSOpener{}).OpenRoot(root, []string{"z.go", "a.go", "m.go"})
	if err != nil {
		t.Fatal(err)
	}
	defer fs.Close()
	first, err := fs.Names()
	if err != nil {
		t.Fatal(err)
	}
	second, err := fs.Names()
	if err != nil {
		t.Fatal(err)
	}
	want := []string{"a.go", "m.go", "z.go"}
	if !reflect.DeepEqual(first, want) || !reflect.DeepEqual(second, want) {
		t.Fatalf("names %v then %v", first, second)
	}
}

func TestOpenDirectoryVerifiedRejectsChangedAncestorTargetAndClosesFD(t *testing.T) {
	first := scratchTempDir(t, "directory-identity-expected-")
	second := scratchTempDir(t, "directory-identity-opened-")
	expected, err := os.Stat(first)
	if err != nil {
		t.Fatal(err)
	}
	openedFD := -1
	closeMarker := errors.New("mismatched directory close fault")
	openChangedTarget := func(string) (int, error) {
		fd, err := openDirectoryNoFollow(second)
		openedFD = fd
		return fd, err
	}
	closeAndFault := func(file *os.File) error { return errors.Join(file.Close(), closeMarker) }
	file, openErr := openDirectoryVerified(first, expected, openChangedTarget, closeAndFault)
	if file != nil {
		_ = file.Close()
	}
	if openErr == nil || !errors.Is(openErr, closeMarker) {
		t.Fatalf("changed directory identity or cleanup error lost: %v", openErr)
	}
	if openedFD < 0 {
		t.Fatal("test opener did not return a descriptor")
	}
	var stat syscall.Stat_t
	if err := syscall.Fstat(openedFD, &stat); !errors.Is(err, syscall.EBADF) {
		t.Fatalf("mismatched directory descriptor was not closed: %v", err)
	}
}

type artifactPolicyFileInfo struct {
	mode os.FileMode
	uid  uint32
}

func (i artifactPolicyFileInfo) Name() string       { return "policy-fixture" }
func (i artifactPolicyFileInfo) Size() int64        { return 0 }
func (i artifactPolicyFileInfo) Mode() os.FileMode  { return i.mode }
func (i artifactPolicyFileInfo) ModTime() time.Time { return time.Time{} }
func (i artifactPolicyFileInfo) IsDir() bool        { return i.mode.IsDir() }
func (i artifactPolicyFileInfo) Sys() any           { return &syscall.Stat_t{Uid: i.uid} }

func TestArtifactDirectoryPolicyRejectsUnsafeOwnerAndModes(t *testing.T) {
	effectiveUID := uint32(os.Geteuid())
	wrongUID := effectiveUID + 1
	if wrongUID == effectiveUID {
		wrongUID = 0
	}
	for _, tc := range []struct {
		name   string
		policy artifactDirectoryPolicy
		mode   os.FileMode
		uid    uint32
	}{
		{name: "parent-owner-not-searchable", policy: artifactParentDirectoryPolicy, mode: os.ModeDir | 0o600, uid: effectiveUID},
		{name: "parent-group-write", policy: artifactParentDirectoryPolicy, mode: os.ModeDir | 0o770, uid: effectiveUID},
		{name: "parent-other-write", policy: artifactParentDirectoryPolicy, mode: os.ModeDir | 0o702, uid: effectiveUID},
		{name: "parent-setuid", policy: artifactParentDirectoryPolicy, mode: os.ModeDir | 0o700 | os.ModeSetuid, uid: effectiveUID},
		{name: "parent-setgid", policy: artifactParentDirectoryPolicy, mode: os.ModeDir | 0o700 | os.ModeSetgid, uid: effectiveUID},
		{name: "parent-sticky", policy: artifactParentDirectoryPolicy, mode: os.ModeDir | 0o700 | os.ModeSticky, uid: effectiveUID},
		{name: "child-public-read", policy: artifactChildDirectoryPolicy, mode: os.ModeDir | 0o755, uid: effectiveUID},
		{name: "child-group-write", policy: artifactChildDirectoryPolicy, mode: os.ModeDir | 0o770, uid: effectiveUID},
		{name: "child-setuid", policy: artifactChildDirectoryPolicy, mode: os.ModeDir | 0o700 | os.ModeSetuid, uid: effectiveUID},
		{name: "child-setgid", policy: artifactChildDirectoryPolicy, mode: os.ModeDir | 0o700 | os.ModeSetgid, uid: effectiveUID},
		{name: "child-sticky", policy: artifactChildDirectoryPolicy, mode: os.ModeDir | 0o700 | os.ModeSticky, uid: effectiveUID},
		{name: "child-wrong-owner", policy: artifactChildDirectoryPolicy, mode: os.ModeDir | 0o700, uid: wrongUID},
		{name: "wrong-owner", policy: artifactParentDirectoryPolicy, mode: os.ModeDir | 0o700, uid: wrongUID},
		{name: "not-directory", policy: artifactParentDirectoryPolicy, mode: 0o700, uid: effectiveUID},
	} {
		t.Run(tc.name, func(t *testing.T) {
			info := artifactPolicyFileInfo{mode: tc.mode, uid: tc.uid}
			if err := validateArtifactDirectoryInfo(info, effectiveUID, tc.policy); !errors.Is(err, errArtifactDirectoryPolicy) {
				t.Fatalf("unsafe directory facts accepted: mode=%#o uid=%d policy=%d err=%v", tc.mode, tc.uid, tc.policy, err)
			}
		})
	}

	// The policy permits harmless group/other reads and searches on the parent.
	parent := scratchTempDir(t, "artifact-parent-readable-")
	if err := os.Chmod(parent, 0o755); err != nil {
		t.Fatal(err)
	}
	info, err := os.Stat(parent)
	if err != nil {
		t.Fatal(err)
	}
	if err := validateArtifactDirectoryInfo(info, effectiveUID, artifactParentDirectoryPolicy); err != nil {
		t.Fatalf("parent with no group/other write was rejected: %v", err)
	}
	parentRoot, err := (nativeArtifactRunFactory{}).OpenParentRoot(parent)
	if err != nil {
		t.Fatalf("private parent with group/other read-search bits rejected: %v", err)
	}
	run, err := parentRoot.CreateRun("readable-parent-run")
	if err != nil {
		_ = parentRoot.Close()
		t.Fatal(err)
	}
	if err := run.Close(); err != nil {
		t.Fatal(err)
	}
	if err := parentRoot.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestArtifactParentRejectsUnsafeModeAndRevalidatesPinnedHandle(t *testing.T) {
	unsafeAtOpen := scratchTempDir(t, "artifact-parent-unsafe-open-")
	if err := os.Chmod(unsafeAtOpen, 0o770); err != nil {
		t.Fatal(err)
	}
	if parent, err := (nativeArtifactRunFactory{}).OpenParentRoot(unsafeAtOpen); err == nil {
		_ = parent.Close()
		t.Fatal("group-writable parent was accepted")
	}
	if _, err := os.Lstat(filepath.Join(unsafeAtOpen, "must-not-exist")); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("unsafe parent created a child name: %v", err)
	}

	parentPath := scratchTempDir(t, "artifact-parent-revalidated-")
	parent, err := (nativeArtifactRunFactory{}).OpenParentRoot(parentPath)
	if err != nil {
		t.Fatal(err)
	}
	defer parent.Close()
	if err := os.Chmod(parentPath, 0o770); err != nil {
		t.Fatal(err)
	}
	run, err := parent.CreateRun("must-not-be-created")
	if run != nil {
		_ = run.Close()
		t.Fatal("unsafe parent returned a run handle")
	}
	if !errors.Is(err, errArtifactDirectoryPolicy) {
		t.Fatalf("changed parent policy error lost: %v", err)
	}
	if _, err := os.Lstat(filepath.Join(parentPath, "must-not-be-created")); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("changed parent created a child name: %v", err)
	}
}

func TestArtifactOpenedDirectoryPolicyPreservesCloseError(t *testing.T) {
	path := scratchTempDir(t, "artifact-child-policy-close-")
	if err := os.Chmod(path, 0o755); err != nil {
		t.Fatal(err)
	}
	fd, err := openDirectoryNoFollow(path)
	if err != nil {
		t.Fatal(err)
	}
	file := os.NewFile(uintptr(fd), path)
	closeMarker := errors.New("injected opened-directory close fault")
	closeCalls := 0
	err = validateOpenedArtifactDirectory(file, artifactChildDirectoryPolicy, func(opened *os.File) error {
		closeCalls++
		return errors.Join(opened.Close(), closeMarker)
	})
	if !errors.Is(err, errArtifactDirectoryPolicy) || !errors.Is(err, closeMarker) || closeCalls != 1 {
		t.Fatalf("primary/close facts or exact-close count lost: err=%v closes=%d", err, closeCalls)
	}
	if _, statErr := file.Stat(); !errors.Is(statErr, os.ErrClosed) {
		t.Fatalf("rejected child descriptor remained open: %v", statErr)
	}
}

func TestArtifactOpenedDirectoryPolicyPreservesClosedHandleStatError(t *testing.T) {
	path := scratchTempDir(t, "artifact-child-closed-handle-")
	fd, err := openDirectoryNoFollow(path)
	if err != nil {
		t.Fatal(err)
	}
	file := os.NewFile(uintptr(fd), path)
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
	closeMarker := errors.New("injected close-after-stat-fault")
	closeCalls := 0
	err = validateOpenedArtifactDirectory(file, artifactChildDirectoryPolicy, func(opened *os.File) error {
		closeCalls++
		return errors.Join(opened.Close(), closeMarker)
	})
	if !errors.Is(err, os.ErrClosed) || !errors.Is(err, closeMarker) || closeCalls != 1 {
		t.Fatalf("stat/close facts or close-attempt count lost: err=%v closes=%d", err, closeCalls)
	}
}

func TestRootedFixtureInputsRejectSymlinkAndUnexpectedName(t *testing.T) {
	parent := scratchTempDir(t, "fixture-root-")
	fixtureRoot := filepath.Join(parent, "fixtures", "case")
	if err := os.MkdirAll(fixtureRoot, 0o700); err != nil {
		t.Fatal(err)
	}
	for name, body := range map[string]string{fixtureMarker: "phase2a-fixture-v1\n", "go.mod": "module coverage.fixture.invalid/case\n\ngo 1.26\n", "fixture.go": "package fixture\n"} {
		if err := os.WriteFile(filepath.Join(fixtureRoot, name), []byte(body), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.WriteFile(filepath.Join(parent, "target"), []byte("bad"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(filepath.Join(parent, "target"), filepath.Join(fixtureRoot, "fixture_test.go")); err != nil {
		t.Fatal(err)
	}
	fs, err := (NativeRootedFixtureFSOpener{}).OpenRoot(fixtureRoot, fixtureInputNames())
	if err != nil {
		t.Fatal(err)
	}
	if _, err := ReadFixtureInputs(fs); err == nil {
		t.Fatal("symlink fixture source accepted")
	}
	_ = fs.Close()
	if err := os.Remove(filepath.Join(fixtureRoot, "fixture_test.go")); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(fixtureRoot, "extra.go"), []byte("package fixture\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	fs, err = (NativeRootedFixtureFSOpener{}).OpenRoot(fixtureRoot, fixtureInputNames())
	if err != nil {
		t.Fatal(err)
	}
	defer fs.Close()
	inputs, err := ReadFixtureInputs(fs)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := BuildFixtureOverlay(parent, fixtureRoot, fs, fixtureModulePath+"/case", DigestFixtureInputs(inputs)); err == nil {
		t.Fatal("unexpected fixture input name accepted")
	}
}

func TestNativeArtifactRunOwnsOneVerifiedSnapshot(t *testing.T) {
	parent := scratchTempDir(t, "artifact-parent-")
	parentRoot, err := (nativeArtifactRunFactory{}).OpenParentRoot(parent)
	if err != nil {
		t.Fatal(err)
	}
	defer parentRoot.Close()
	run, err := parentRoot.CreateRun("run-one")
	if err != nil {
		t.Fatal(err)
	}
	defer run.Close()
	runFile := run.(*nativeArtifactRun).file
	runInfo, err := runFile.Stat()
	if err != nil {
		t.Fatal(err)
	}
	runStat, ok := runInfo.Sys().(*syscall.Stat_t)
	if !ok || !runInfo.IsDir() || runStat.Uid != uint32(os.Geteuid()) || runInfo.Mode().Perm() != 0o700 || runInfo.Mode()&(os.ModeSetuid|os.ModeSetgid|os.ModeSticky) != 0 {
		t.Fatalf("returned artifact run is not a private euid-owned directory: mode=%v sys=%T", runInfo.Mode(), runInfo.Sys())
	}
	if got := ReadSnapshot(run.Reader(), "snapshot.json", 1024); got.Err == nil {
		t.Fatal("uncreated snapshot was readable")
	}
	result := WriteSnapshot(run.Store(), "snapshot.json", []byte("payload\n"))
	if result.PrimaryErr != nil || result.CloseErr != nil {
		t.Fatalf("write result: %#v", result)
	}
	if _, err := run.Store().CreateExclusive("snapshot.json"); err == nil {
		t.Fatal("second snapshot creation accepted")
	}
	read := ReadSnapshot(run.Reader(), "snapshot.json", 1024)
	if read.Err != nil || string(read.Bytes) != "payload\n" {
		t.Fatalf("read=%q err=%v", read.Bytes, read.Err)
	}
}

func TestNativeArtifactRunRefusesCollisionAndSymlinkLeaf(t *testing.T) {
	parent := scratchTempDir(t, "artifact-collision-")
	if err := os.Mkdir(filepath.Join(parent, "victim"), 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(filepath.Join(parent, "victim"), filepath.Join(parent, "linked-run")); err != nil {
		t.Fatal(err)
	}
	parentRoot, err := (nativeArtifactRunFactory{}).OpenParentRoot(parent)
	if err != nil {
		t.Fatal(err)
	}
	defer parentRoot.Close()
	if _, err := parentRoot.CreateRun("linked-run"); err == nil {
		t.Fatal("symlink run directory was adopted")
	}
	run, err := parentRoot.CreateRun("safe-run")
	if err != nil {
		t.Fatal(err)
	}
	defer run.Close()
	if _, err := parentRoot.CreateRun("safe-run"); err == nil {
		t.Fatal("existing run directory was adopted")
	}
}

func TestNativeArtifactReaderDetectsChangedBytes(t *testing.T) {
	parent := scratchTempDir(t, "artifact-change-")
	parentRoot, err := (nativeArtifactRunFactory{}).OpenParentRoot(parent)
	if err != nil {
		t.Fatal(err)
	}
	defer parentRoot.Close()
	run, err := parentRoot.CreateRun("change-run")
	if err != nil {
		t.Fatal(err)
	}
	defer run.Close()
	result := WriteSnapshot(run.Store(), "snapshot.json", []byte("original"))
	if result.PrimaryErr != nil || result.CloseErr != nil {
		t.Fatalf("write=%#v", result)
	}
	native := run.(*nativeArtifactRun)
	if err := os.WriteFile(filepath.Join(native.root, "snapshot.json"), []byte("changed!"), 0o600); err != nil {
		t.Fatal(err)
	}
	if got := ReadSnapshot(run.Reader(), "snapshot.json", 1024); got.Err == nil {
		t.Fatal("changed child artifact accepted")
	}
}

func TestChildStatusRequiresCompleteBoundIdentityAndTestAttempt(t *testing.T) {
	parent := scratchTempDir(t, "status-")
	parentRoot, err := (nativeArtifactRunFactory{}).OpenParentRoot(parent)
	if err != nil {
		t.Fatal(err)
	}
	defer parentRoot.Close()
	run, err := parentRoot.CreateRun("status-run")
	if err != nil {
		t.Fatal(err)
	}
	defer run.Close()
	identity, err := InspectExecutable(testExecutable(t, "true"))
	if err != nil {
		t.Fatal(err)
	}
	binding, err := NewRunArtifactBinding(run, "status-run", strings.Repeat("a", 64), "linux/amd64", "go1.26.1", identity)
	if err != nil {
		t.Fatal(err)
	}
	if err := run.(artifactTransferSource).prepareChildSnapshot(); err != nil {
		t.Fatal(err)
	}
	status := ChildArtifactStatus{Schema: 1, Complete: true, RunID: binding.runID, SourceSHA: binding.sourceSHA, BuildContext: binding.buildCtx, Toolchain: binding.toolchain, MRunAttempted: true}
	zero := 0
	status.ReportedMRunStatus = &zero
	status.SnapshotSHA256 = strings.Repeat("b", 64)
	status.SnapshotSize = 42
	encoded, err := json.Marshal(status)
	if err != nil {
		t.Fatal(err)
	}
	result := CommandResult{Started: true, ExitCode: 0, ArtifactStatus: append(encoded, '\n')}
	if _, err := ValidateChildArtifactStatus(result, binding); err != nil {
		t.Fatal(err)
	}
	status.ChildDirectoryCloseError = "child directory close fault"
	encoded, err = json.Marshal(status)
	if err != nil {
		t.Fatal(err)
	}
	result.ArtifactStatus = append(encoded, '\n')
	if _, err := ValidateChildArtifactStatus(result, binding); err == nil {
		t.Fatal("child directory close fault accepted as a valid snapshot")
	}
	status.ChildDirectoryCloseError = ""
	encoded, err = json.Marshal(status)
	if err != nil {
		t.Fatal(err)
	}
	object := bytes.TrimSuffix(append([]byte(nil), encoded...), []byte("\n"))
	duplicateMember := append(append([]byte(nil), object[:len(object)-1]...), []byte(`,"complete":true}`)...)
	result.ArtifactStatus = append(duplicateMember, '\n')
	if _, err := ValidateChildArtifactStatus(result, binding); err == nil {
		t.Fatal("duplicate JSON member accepted")
	}
	result.ArtifactStatus = append(append([]byte(nil), result.ArtifactStatus...), []byte(`{"schema":1}`)...)
	if _, err := ValidateChildArtifactStatus(result, binding); err == nil {
		t.Fatal("duplicate status accepted")
	}
	status.MRunAttempted = false
	status.ReportedMRunStatus = nil
	encoded, _ = json.Marshal(status)
	result.ArtifactStatus = encoded
	if _, err := ValidateChildArtifactStatus(result, binding); err == nil {
		t.Fatal("pre-test binding failure accepted as test success")
	}
}

func TestChildReportedStatusDoesNotOverrideActualProcessExit(t *testing.T) {
	parent := scratchTempDir(t, "status-exit-")
	parentRoot, err := (nativeArtifactRunFactory{}).OpenParentRoot(parent)
	if err != nil {
		t.Fatal(err)
	}
	defer parentRoot.Close()
	run, err := parentRoot.CreateRun("status-exit-run")
	if err != nil {
		t.Fatal(err)
	}
	defer run.Close()
	identity, err := InspectExecutable(testExecutable(t, "true"))
	if err != nil {
		t.Fatal(err)
	}
	binding, err := NewRunArtifactBinding(run, "status-exit-run", strings.Repeat("d", 64), "linux/amd64", "go1.26.1", identity)
	if err != nil {
		t.Fatal(err)
	}
	if err := run.(artifactTransferSource).prepareChildSnapshot(); err != nil {
		t.Fatal(err)
	}
	zero := 0
	status := ChildArtifactStatus{Schema: 1, Complete: true, RunID: binding.runID, SourceSHA: binding.sourceSHA, BuildContext: binding.buildCtx, Toolchain: binding.toolchain, MRunAttempted: true, ReportedMRunStatus: &zero, SnapshotSHA256: strings.Repeat("e", 64), SnapshotSize: 12}
	encoded, err := json.Marshal(status)
	if err != nil {
		t.Fatal(err)
	}
	encoded = append(encoded, '\n')
	got, err := ValidateChildArtifactStatus(CommandResult{Started: true, ExitCode: 125, ArtifactStatus: encoded}, binding)
	if err == nil || got.ReportedMRunStatus == nil || *got.ReportedMRunStatus != 0 {
		t.Fatalf("status/process exit conflated: status=%#v err=%v", got, err)
	}
	if read := ReadSnapshot(run.Reader(), "snapshot.json", 1024); read.Err == nil {
		t.Fatal("failed process registered a readable artifact")
	}
}

func canonicalStatusForRun(runID, sourceSHA string, mRun int) []byte {
	status := ChildArtifactStatus{Schema: 1, Complete: true, RunID: runID, SourceSHA: sourceSHA, BuildContext: "linux/amd64", Toolchain: "go1.26.1", MRunAttempted: true, ReportedMRunStatus: &mRun, SnapshotSHA256: strings.Repeat("b", 64), SnapshotSize: 12}
	data, _ := json.Marshal(status)
	return append(data, '\n')
}

func TestChildArtifactQualificationFactPairs(t *testing.T) {
	makeRunBinding := func() (*statusValidationRun, *RunArtifactBinding) {
		run := &statusValidationRun{runID: "facts-run"}
		identity := ExecutableIdentity{Path: "/absolute/test-binary", SHA256: strings.Repeat("c", 64), Size: 1}
		binding, err := NewRunArtifactBinding(run, run.runID, strings.Repeat("a", 64), "linux/amd64", "go1.26.1", identity)
		if err != nil {
			t.Fatal(err)
		}
		return run, binding
	}

	run, binding := makeRunBinding()
	status := canonicalStatusForRun(run.runID, binding.sourceSHA, 0)
	got, err := ValidateChildArtifactStatus(CommandResult{Started: true, ExitCode: 0, ArtifactStatus: status}, binding)
	if err != nil || got.ReportedMRunStatus == nil || *got.ReportedMRunStatus != 0 || run.registered != 1 {
		t.Fatalf("valid positive baseline was not accepted: status=%#v err=%v registered=%d", got, err, run.registered)
	}

	run, binding = makeRunBinding()
	status = canonicalStatusForRun(run.runID, binding.sourceSHA, 0)
	got, err = ValidateChildArtifactStatus(CommandResult{Started: true, ExitCode: 7, ArtifactStatus: status}, binding)
	if err == nil || got.ReportedMRunStatus == nil || *got.ReportedMRunStatus != 0 || run.registered != 0 {
		t.Fatalf("status failure plus nonzero host exit lost facts or accepted: status=%#v err=%v registered=%d", got, err, run.registered)
	}

	for _, tc := range []struct {
		name   string
		result CommandResult
	}{
		{"timeout-missing-status", CommandResult{Started: true, ExitCode: -1, TimedOut: true}},
		{"cancel-missing-status", CommandResult{Started: true, ExitCode: -1, Canceled: true}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			run, binding := makeRunBinding()
			if got, err := ValidateChildArtifactStatus(tc.result, binding); err == nil || run.registered != 0 || got.MRunAttempted {
				t.Fatalf("timeout/cancel with missing status accepted: status=%#v err=%v registered=%d", got, err, run.registered)
			}
		})
	}

	readErr := errors.New("snapshot reader fault")
	cleanupErr := errors.New("parent cleanup fault")
	result := CommandResult{Started: true, ExitCode: 0, CleanupErr: cleanupErr}
	read := ReadSnapshot(injectedSnapshotReader{err: readErr}, "snapshot.json", 1024)
	if !errors.Is(read.Err, readErr) || !errors.Is(result.CleanupErr, cleanupErr) || errors.Is(read.Err, cleanupErr) {
		t.Fatalf("reader and parent cleanup facts were conflated: read=%v cleanup=%v", read.Err, result.CleanupErr)
	}
}

type mutatingRunner struct {
	result CommandResult
	got    CommandSpec
}

func (r *mutatingRunner) Run(_ context.Context, spec CommandSpec) CommandResult {
	r.got = spec
	if len(spec.Args) > 0 {
		spec.Args[0] = "mutated"
	}
	if len(spec.Env) > 0 {
		spec.Env[0] = "mutated"
	}
	return r.result
}

func TestRunCheckedClonesCommandArgsAndEnvironment(t *testing.T) {
	args, env := []string{"version"}, []string{"A=B"}
	runner := &mutatingRunner{result: CommandResult{Started: true, ExitCode: 0, Stdout: []byte("ok")}}
	if _, err := runChecked(context.Background(), runner, CommandSpec{Path: "/abs/go", Args: args, Env: env}); err != nil {
		t.Fatal(err)
	}
	if args[0] != "version" || env[0] != "A=B" {
		t.Fatalf("runner mutated caller command: args=%v env=%v", args, env)
	}
}

func TestRunCheckedRetainsCleanupAlongsidePrimaryCommandFailure(t *testing.T) {
	cleanupErr := errors.New("runner cleanup fault")
	runner := &mutatingRunner{result: CommandResult{Started: true, ExitCode: 7, CleanupErr: cleanupErr}}
	if _, err := runChecked(context.Background(), runner, CommandSpec{Path: "/absolute/runner", Args: []string{"x"}, Env: []string{"A=B"}}); !errors.Is(err, cleanupErr) {
		t.Fatalf("cleanup error lost: %v", err)
	}
}

func TestRunCheckedRetainsCleanupAfterSuccessfulCommand(t *testing.T) {
	cleanupErr := errors.New("successful command cleanup fault")
	runner := &mutatingRunner{result: CommandResult{Started: true, ExitCode: 0, Stdout: []byte("ok"), CleanupErr: cleanupErr}}
	if _, err := runChecked(context.Background(), runner, CommandSpec{Path: "/absolute/runner", Args: []string{"x"}, Env: []string{"A=B"}}); !errors.Is(err, cleanupErr) {
		t.Fatalf("cleanup error lost after successful command: %v", err)
	}
}

func TestStatusPipeBoundedEOFAndTimeout(t *testing.T) {
	reader, writer, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	go func(w *os.File) { _, _ = w.Write([]byte("status")); _ = w.Close() }(writer)
	data, readErr, closeErr := readStatusPipe(context.Background(), reader, time.Second)
	if readErr != nil || closeErr != nil || string(data) != "status" {
		t.Fatalf("data=%q read=%v close=%v", data, readErr, closeErr)
	}

	reader, writer, err = os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	go func(w *os.File) { _, _ = w.Write(make([]byte, (16<<10)+1)); _ = w.Close() }(writer)
	_, readErr, closeErr = readStatusPipe(context.Background(), reader, time.Second)
	if !errors.Is(readErr, ErrInputTooLarge) || closeErr != nil {
		t.Fatalf("oversize read=%v close=%v", readErr, closeErr)
	}

	reader, writer, err = os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	_, readErr, closeErr = readStatusPipe(context.Background(), reader, 30*time.Millisecond)
	if !errors.Is(readErr, context.DeadlineExceeded) || closeErr != nil {
		t.Fatalf("timeout read=%v close=%v", readErr, closeErr)
	}
	_ = writer.Close()
	reader, writer, err = os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	canceledCtx, cancel := context.WithCancel(context.Background())
	cancel()
	_, readErr, closeErr = readStatusPipe(canceledCtx, reader, time.Second)
	if !errors.Is(readErr, context.Canceled) || closeErr != nil {
		t.Fatalf("cancel read=%v close=%v", readErr, closeErr)
	}
	_ = writer.Close()
}

func TestStatusReaderAndParentCloseErrorsBothReachConsumer(t *testing.T) {
	parent := scratchTempDir(t, "status-read-close-")
	parentRoot, err := (nativeArtifactRunFactory{}).OpenParentRoot(parent)
	if err != nil {
		t.Fatal(err)
	}
	defer parentRoot.Close()
	run, err := parentRoot.CreateRun("status-read-close-run")
	if err != nil {
		t.Fatal(err)
	}
	defer run.Close()
	identity, err := InspectExecutable(testExecutable(t, "true"))
	if err != nil {
		t.Fatal(err)
	}
	binding, err := NewRunArtifactBinding(run, "status-read-close-run", strings.Repeat("a", 64), "linux/amd64", "go1.26.1", identity)
	if err != nil {
		t.Fatal(err)
	}
	reader, writer, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	if err := reader.Close(); err != nil {
		_ = writer.Close()
		t.Fatal(err)
	}
	_, readErr, parentCloseErr := readStatusPipe(context.Background(), reader, time.Second)
	_ = writer.Close()
	if readErr == nil || parentCloseErr == nil {
		t.Fatalf("expected concrete read and parent-close failures, got read=%v close=%v", readErr, parentCloseErr)
	}
	result := CommandResult{Started: true, ExitCode: 0, ArtifactStatusErr: readErr, CleanupErr: parentCloseErr}
	if _, err := ValidateChildArtifactStatus(result, binding); err == nil {
		t.Fatal("status reader/parent cleanup failure reached a qualifying consumer result")
	}
	if !errors.Is(result.ArtifactStatusErr, readErr) || !errors.Is(result.CleanupErr, parentCloseErr) {
		t.Fatalf("consumer facts were conflated: %#v", result)
	}
}

func TestStatusPipeResultMappingPreservesReadCloseAndPriorCleanup(t *testing.T) {
	parent := scratchTempDir(t, "status-map-")
	parentRoot, err := (nativeArtifactRunFactory{}).OpenParentRoot(parent)
	if err != nil {
		t.Fatal(err)
	}
	defer parentRoot.Close()
	run, err := parentRoot.CreateRun("status-map-run")
	if err != nil {
		t.Fatal(err)
	}
	defer run.Close()
	identity, err := InspectExecutable(testExecutable(t, "true"))
	if err != nil {
		t.Fatal(err)
	}
	binding, err := NewRunArtifactBinding(run, "status-map-run", strings.Repeat("a", 64), "linux/amd64", "go1.26.1", identity)
	if err != nil {
		t.Fatal(err)
	}

	reader, writer, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	if _, err := writer.Write([]byte("status-bytes")); err != nil {
		_ = reader.Close()
		_ = writer.Close()
		t.Fatal(err)
	}
	if err := writer.Close(); err != nil {
		_ = reader.Close()
		t.Fatal(err)
	}
	data, readErr, closeErr := readStatusPipe(context.Background(), reader, time.Second)
	if readErr != nil || closeErr != nil || string(data) != "status-bytes" {
		t.Fatalf("successful status read=%q readErr=%v closeErr=%v", data, readErr, closeErr)
	}
	result := applyStatusPipeResult(CommandResult{}, statusPipeResult{data: data, err: readErr, closeErr: closeErr})
	data[0] = 'X'
	if string(result.ArtifactStatus) != "status-bytes" {
		t.Fatalf("mapped artifact status aliases reader buffer: %q", result.ArtifactStatus)
	}

	closedReader, closedWriter, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	if err := closedReader.Close(); err != nil {
		_ = closedWriter.Close()
		t.Fatal(err)
	}
	partial, readerErr, readerCloseErr := readStatusPipe(context.Background(), closedReader, time.Second)
	_ = closedWriter.Close()
	if readerErr == nil || readerCloseErr == nil {
		t.Fatalf("closed reader did not yield separate read and close facts: read=%v close=%v", readerErr, readerCloseErr)
	}
	priorCleanupErr := errors.New("earlier command cleanup fault")
	failedResult := applyStatusPipeResult(CommandResult{CleanupErr: priorCleanupErr}, statusPipeResult{data: partial, err: readerErr, closeErr: readerCloseErr})
	if !errors.Is(failedResult.ArtifactStatusErr, readerErr) {
		t.Fatalf("status reader error lost: %#v", failedResult)
	}
	if !errors.Is(failedResult.CleanupErr, priorCleanupErr) || !errors.Is(failedResult.CleanupErr, readerCloseErr) {
		t.Fatalf("parent cleanup facts lost or conflated: %#v", failedResult)
	}
	if _, err := ValidateChildArtifactStatus(failedResult, binding); err == nil {
		t.Fatal("status read/parent cleanup failures reached an accepted result")
	}
}

func TestArtifactCommandWithoutStatusFailsClosed(t *testing.T) {
	parent := scratchTempDir(t, "missing-status-")
	parentRoot, err := (nativeArtifactRunFactory{}).OpenParentRoot(parent)
	if err != nil {
		t.Fatal(err)
	}
	defer parentRoot.Close()
	run, err := parentRoot.CreateRun("missing-status-run")
	if err != nil {
		t.Fatal(err)
	}
	defer run.Close()
	identity, err := InspectExecutable(testExecutable(t, "dash"))
	if err != nil {
		t.Fatal(err)
	}
	binding, err := NewRunArtifactBinding(run, "missing-status-run", strings.Repeat("c", 64), "linux/amd64", "go1.26.1", identity)
	if err != nil {
		t.Fatal(err)
	}
	env := testChildEnvironment(t, "linux", "amd64", scratchTestRoot(t))
	result := (NativeCommandRunner{}).Run(context.Background(), CommandSpec{Path: testExecutable(t, "dash"), Args: []string{"-c", "exit 0"}, Dir: fixtureDataRootForTest(), Env: env, Timeout: time.Second, OutputLimit: 1024, Artifact: binding})
	if !result.Started || result.ExitCode != 0 {
		t.Fatalf("shell result %#v", result)
	}
	if _, err := ValidateChildArtifactStatus(result, binding); err == nil {
		t.Fatal("empty status pipe was treated as valid")
	}
}

func TestArtifactCommandCanceledBeforeStartClosesOwnedHandles(t *testing.T) {
	parent := scratchTempDir(t, "artifact-cancel-")
	parentRoot, err := (nativeArtifactRunFactory{}).OpenParentRoot(parent)
	if err != nil {
		t.Fatal(err)
	}
	defer parentRoot.Close()
	run, err := parentRoot.CreateRun("cancel-run")
	if err != nil {
		t.Fatal(err)
	}
	defer run.Close()
	identity, err := InspectExecutable(testExecutable(t, "true"))
	if err != nil {
		t.Fatal(err)
	}
	binding, err := NewRunArtifactBinding(run, "cancel-run", strings.Repeat("f", 64), "linux/amd64", "go1.26.1", identity)
	if err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	result := (NativeCommandRunner{}).Run(ctx, CommandSpec{Path: identity.Path, Dir: fixtureDataRootForTest(), Env: testChildEnvironment(t, "linux", "amd64", scratchTestRoot(t)), Timeout: time.Second, OutputLimit: 1024, Artifact: binding})
	if result.Started || !result.Canceled || result.CleanupErr != nil {
		t.Fatalf("prestart cancellation leaked or lost status: %#v", result)
	}
	if read := ReadSnapshot(run.Reader(), "snapshot.json", 1024); read.Err == nil {
		t.Fatal("prestart failure produced an accepted artifact")
	}
}
