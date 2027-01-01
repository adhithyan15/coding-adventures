package main

import (
	"bytes"
	"context"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"sync"
	"time"
)

var (
	ErrUnsupportedHost = errors.New("host operation is unsupported")
	ErrInputTooLarge   = errors.New("host input exceeds configured byte limit")
	ErrRunIDInvalid    = errors.New("artifact run ID must be 1-64 ASCII letters, digits, or hyphens")
)

type RootedFixtureFS interface {
	CanonicalRoot() string
	OpenRegular(name string) (io.ReadCloser, error)
	Names() ([]string, error)
	Close() error
}

type RootedFixtureFSOpener interface {
	OpenRoot(path string, allowedNames []string) (RootedFixtureFS, error)
}

type CommandSpec struct {
	Path        string
	Args        []string
	Dir         string
	Env         []string
	Timeout     time.Duration
	OutputLimit int64
	Artifact    *RunArtifactBinding
}

type CommandResult struct {
	Started           bool
	StartErr          error
	ExitCode          int
	Signal            string
	TimedOut          bool
	Canceled          bool
	WaitErr           error
	CleanupErr        error
	Stdout            []byte
	Stderr            []byte
	StdoutTruncated   bool
	StderrTruncated   bool
	ArtifactStatus    []byte
	ArtifactStatusErr error
}

type RunArtifactBinding struct {
	run        ArtifactRun
	runID      string
	sourceSHA  string
	buildCtx   string
	toolchain  string
	binaryPath string
	binarySHA  string
	binarySize int64
}

type ExecutableIdentity struct {
	Path   string
	SHA256 string
	Size   int64
}

type ChildArtifactStatus struct {
	Schema                   int    `json:"schema"`
	Complete                 bool   `json:"complete"`
	RunID                    string `json:"run_id"`
	SourceSHA                string `json:"source_sha256"`
	BuildContext             string `json:"build_context"`
	Toolchain                string `json:"toolchain"`
	MRunAttempted            bool   `json:"m_run_attempted"`
	ReportedMRunStatus       *int   `json:"reported_m_run_status"`
	BindError                string `json:"bind_error,omitempty"`
	SnapshotPrimaryError     string `json:"snapshot_primary_error,omitempty"`
	SnapshotCloseError       string `json:"snapshot_close_error,omitempty"`
	ChildDirectoryCloseError string `json:"child_directory_close_error,omitempty"`
	SnapshotSHA256           string `json:"snapshot_sha256,omitempty"`
	SnapshotSize             int64  `json:"snapshot_size,omitempty"`
}

func ValidateChildArtifactStatus(result CommandResult, binding *RunArtifactBinding) (ChildArtifactStatus, error) {
	if binding == nil {
		return ChildArtifactStatus{}, errors.New("artifact binding is required")
	}
	if result.ArtifactStatusErr != nil {
		return ChildArtifactStatus{}, fmt.Errorf("read child artifact status: %w", result.ArtifactStatusErr)
	}
	if len(result.ArtifactStatus) == 0 || len(result.ArtifactStatus) > 16<<10 {
		return ChildArtifactStatus{}, errors.New("child artifact status missing or oversized")
	}
	decoder := json.NewDecoder(bytes.NewReader(result.ArtifactStatus))
	var status ChildArtifactStatus
	if err := decoder.Decode(&status); err != nil {
		return ChildArtifactStatus{}, fmt.Errorf("decode child artifact status: %w", err)
	}
	var extra any
	if err := decoder.Decode(&extra); err != io.EOF {
		return ChildArtifactStatus{}, errors.New("child artifact status has trailing or duplicate data")
	}
	canonical, err := json.Marshal(status)
	if err != nil {
		return ChildArtifactStatus{}, err
	}
	canonical = append(canonical, '\n')
	if !bytes.Equal(canonical, result.ArtifactStatus) {
		return ChildArtifactStatus{}, errors.New("child artifact status is noncanonical or contains duplicate/unknown fields")
	}
	if status.Schema != 1 || !status.Complete || status.RunID != binding.runID || status.SourceSHA != binding.sourceSHA || status.BuildContext != binding.buildCtx || status.Toolchain != binding.toolchain {
		return ChildArtifactStatus{}, errors.New("child artifact status identity mismatch")
	}
	if status.BindError != "" {
		return status, fmt.Errorf("child artifact binding failed: %s", status.BindError)
	}
	if !status.MRunAttempted || status.ReportedMRunStatus == nil {
		return status, errors.New("child test execution was not attempted")
	}
	if *status.ReportedMRunStatus != 0 {
		return status, errors.New("test binary reported a nonzero test status")
	}
	if !result.Started || result.StartErr != nil || result.TimedOut || result.Canceled || result.Signal != "" || result.WaitErr != nil || result.ExitCode != 0 || result.CleanupErr != nil || result.StdoutTruncated || result.StderrTruncated {
		return status, errors.New("host command did not complete with an exact successful result")
	}
	if status.SnapshotPrimaryError != "" || status.SnapshotCloseError != "" || status.ChildDirectoryCloseError != "" || len(status.SnapshotSHA256) != 64 || status.SnapshotSize <= 0 {
		return status, errors.New("child snapshot is incomplete or failed")
	}
	if _, err := hex.DecodeString(status.SnapshotSHA256); err != nil {
		return status, errors.New("child snapshot digest is malformed")
	}
	registrar, ok := binding.run.(childSnapshotRegistrar)
	if !ok {
		return status, ErrUnsupportedHost
	}
	if err := registrar.registerChildSnapshot(status.SnapshotSHA256, status.SnapshotSize); err != nil {
		return status, err
	}
	return status, nil
}

type artifactTransferSource interface {
	prepareChildSnapshot() error
	duplicateDirectoryFD() (fd uintptr, device uint64, inode uint64, err error)
}

type childSnapshotRegistrar interface {
	registerChildSnapshot(sha string, size int64) error
}

type artifactRunIdentity interface{ artifactRunID() string }

func NewRunArtifactBinding(run ArtifactRun, runID, sourceSHA, buildContext, toolchain string, binary ExecutableIdentity) (*RunArtifactBinding, error) {
	if run == nil || !validRunID(runID) || len(sourceSHA) != 64 || buildContext == "" || toolchain == "" || !filepath.IsAbs(binary.Path) || len(binary.SHA256) != 64 || binary.Size <= 0 || binary.Size > 1<<30 {
		return nil, errors.New("artifact binding requires run, valid source/context/toolchain and exact executable identity")
	}
	if _, err := hex.DecodeString(sourceSHA); err != nil {
		return nil, errors.New("artifact binding source digest is malformed")
	}
	if _, err := hex.DecodeString(binary.SHA256); err != nil {
		return nil, errors.New("executable digest is malformed")
	}
	if _, ok := run.(artifactTransferSource); !ok {
		return nil, ErrUnsupportedHost
	}
	identity, ok := run.(artifactRunIdentity)
	if !ok || identity.artifactRunID() != runID {
		return nil, errors.New("artifact run ID does not match the created run")
	}
	return &RunArtifactBinding{run: run, runID: runID, sourceSHA: sourceSHA, buildCtx: buildContext, toolchain: toolchain, binaryPath: binary.Path, binarySHA: binary.SHA256, binarySize: binary.Size}, nil
}

type CommandRunner interface {
	Run(context.Context, CommandSpec) CommandResult
}

type ExportDataOpener interface {
	OpenExport(path string) (io.ReadCloser, error)
}

type SnapshotSink interface {
	Write([]byte) (int, error)
	Sync() error
	Close() error
}

type SnapshotStore interface {
	CreateExclusive(name string) (SnapshotSink, error)
}

type SnapshotReader interface {
	ReadOwned(name string, maxBytes int64) ([]byte, error)
}

type ArtifactRun interface {
	Store() SnapshotStore
	Reader() SnapshotReader
	Close() error
}

type ArtifactRunFactory interface {
	OpenParentRoot(path string) (ArtifactParentRoot, error)
}

type ArtifactParentRoot interface {
	CreateRun(runID string) (ArtifactRun, error)
	Close() error
}

type CloseTrackingExportOpener struct {
	source  ExportDataOpener
	max     int64
	allowed map[string]bool
	mu      sync.Mutex
	reads   []*trackedExportReader
}

func NewCloseTrackingExportOpener(source ExportDataOpener, max int64, allowed map[string]bool) (*CloseTrackingExportOpener, error) {
	if source == nil || max <= 0 {
		return nil, errors.New("export opener requires source and positive limit")
	}
	var cloned map[string]bool
	if allowed != nil {
		cloned = make(map[string]bool, len(allowed))
		for path, permit := range allowed {
			cloned[path] = permit
		}
	}
	return &CloseTrackingExportOpener{source: source, max: max, allowed: cloned}, nil
}

type trackedExportReader struct {
	inner        io.ReadCloser
	max          int64
	read         int64
	readErr      error
	closeErr     error
	closed       bool
	limitChecked bool
	mu           sync.Mutex
}

func (o *CloseTrackingExportOpener) OpenExport(path string) (io.ReadCloser, error) {
	if o == nil || o.source == nil || o.max <= 0 {
		return nil, errors.New("export opener is not configured")
	}
	if o.allowed != nil && !o.allowed[path] {
		return nil, fmt.Errorf("export path %q is not in the compiler-provided allowlist", path)
	}
	inner, err := o.source.OpenExport(path)
	if err != nil {
		return nil, err
	}
	tracked := &trackedExportReader{inner: inner, max: o.max}
	o.mu.Lock()
	o.reads = append(o.reads, tracked)
	o.mu.Unlock()
	return tracked, nil
}

func (r *trackedExportReader) Read(p []byte) (int, error) {
	r.mu.Lock()
	defer r.mu.Unlock()
	if r.closed {
		return 0, os.ErrClosed
	}
	if r.read >= r.max {
		if r.limitChecked {
			return 0, io.EOF
		}
		r.limitChecked = true
		var probe [1]byte
		n, err := r.inner.Read(probe[:])
		if n > 0 {
			r.readErr = ErrInputTooLarge
			return 0, ErrInputTooLarge
		}
		if err == io.EOF {
			return 0, io.EOF
		}
		if err != nil {
			r.readErr = err
			return 0, err
		}
		r.readErr = io.ErrNoProgress
		return 0, io.ErrNoProgress
	}
	left := r.max - r.read
	if int64(len(p)) > left {
		p = p[:left]
	}
	n, err := r.inner.Read(p)
	r.read += int64(n)
	if err != nil && err != io.EOF {
		r.readErr = err
	}
	return n, err
}

func (r *trackedExportReader) Close() error {
	r.mu.Lock()
	defer r.mu.Unlock()
	if r.closed {
		return errors.New("export reader closed more than once")
	}
	r.closed = true
	r.closeErr = r.inner.Close()
	return r.closeErr
}

func (o *CloseTrackingExportOpener) CloseAll() error {
	o.mu.Lock()
	reads := append([]*trackedExportReader(nil), o.reads...)
	o.mu.Unlock()
	var joined error
	for _, r := range reads {
		r.mu.Lock()
		closed := r.closed
		r.mu.Unlock()
		if !closed {
			closeErr := r.Close()
			if closeErr != nil {
				joined = errors.Join(joined, fmt.Errorf("close export data: %w", closeErr))
			}
		}
		r.mu.Lock()
		readErr, closeErr := r.readErr, r.closeErr
		r.mu.Unlock()
		if readErr != nil {
			joined = errors.Join(joined, fmt.Errorf("read export data: %w", readErr))
		}
		if closed && closeErr != nil {
			joined = errors.Join(joined, fmt.Errorf("close export data: %w", closeErr))
		}
	}
	return joined
}

type limitedOutput struct {
	buf       bytes.Buffer
	limit     int64
	truncated bool
}

func (w *limitedOutput) Write(p []byte) (int, error) {
	if w.limit < 0 {
		return 0, errors.New("negative output limit")
	}
	remaining := w.limit - int64(w.buf.Len())
	if remaining <= 0 {
		if len(p) != 0 {
			w.truncated = true
		}
		return len(p), nil
	}
	if int64(len(p)) > remaining {
		_, _ = w.buf.Write(p[:remaining])
		w.truncated = true
		return len(p), nil
	}
	return w.buf.Write(p)
}

func ReadBoundedAndClose(reader io.ReadCloser, maxBytes int64) (data []byte, resultErr error) {
	if reader == nil {
		return nil, errors.New("invalid bounded reader")
	}
	if maxBytes <= 0 || maxBytes == int64(^uint64(0)>>1) {
		return nil, errors.Join(errors.New("invalid bounded reader limit"), reader.Close())
	}
	defer func() {
		panicValue := recover()
		closeErr := reader.Close()
		resultErr = errors.Join(resultErr, closeErr)
		if panicValue != nil {
			panic(panicValue)
		}
	}()
	data, resultErr = io.ReadAll(io.LimitReader(reader, maxBytes+1))
	if int64(len(data)) > maxBytes {
		resultErr = errors.Join(resultErr, ErrInputTooLarge)
		data = data[:maxBytes]
	}
	if resultErr != nil {
		return nil, resultErr
	}
	return data, nil
}

type SnapshotWriteResult struct {
	PrimaryErr error
	CloseErr   error
	Bytes      int
}

func WriteSnapshot(store SnapshotStore, name string, payload []byte) (result SnapshotWriteResult) {
	if store == nil {
		return SnapshotWriteResult{PrimaryErr: errors.New("snapshot store is nil")}
	}
	payload = append([]byte(nil), payload...)
	sink, err := store.CreateExclusive(name)
	if err != nil {
		return SnapshotWriteResult{PrimaryErr: err}
	}
	defer func() {
		panicValue := recover()
		result.CloseErr = sink.Close()
		if panicValue != nil {
			panic(panicValue)
		}
	}()
	n, writeErr := sink.Write(payload)
	result.Bytes = n
	if writeErr == nil && n != len(payload) {
		writeErr = io.ErrShortWrite
	}
	if writeErr != nil {
		result.PrimaryErr = writeErr
	} else if err := sink.Sync(); err != nil {
		result.PrimaryErr = err
	}
	return result
}

type SnapshotReadResult struct {
	Bytes []byte
	Err   error
}

func ReadSnapshot(reader SnapshotReader, name string, maxBytes int64) SnapshotReadResult {
	if reader == nil {
		return SnapshotReadResult{Err: errors.New("snapshot reader is nil")}
	}
	data, err := reader.ReadOwned(name, maxBytes)
	return SnapshotReadResult{Bytes: data, Err: err}
}

func ExplicitChildEnvironment(goos, goarch, tmpDir, goCache, moduleCache, home, path string) []string {
	values := map[string]string{
		"GOOS": goos, "GOARCH": goarch, "GOWORK": "off", "GOTOOLCHAIN": "local",
		"GOCACHE": goCache, "GOMODCACHE": moduleCache,
		"GOMAXPROCS": "2", "GOFLAGS": "-p=1 -mod=readonly", "GOPROXY": "off", "TMPDIR": tmpDir,
		"HOME": home, "PATH": path, "LANG": "C", "LC_ALL": "C", "TZ": "UTC", "GIT_CONFIG_NOSYSTEM": "1",
	}
	keys := make([]string, 0, len(values))
	for key := range values {
		keys = append(keys, key)
	}
	sort.Strings(keys)
	env := make([]string, 0, len(keys))
	for _, key := range keys {
		env = append(env, key+"="+values[key])
	}
	return env
}

func validRunID(id string) bool {
	if len(id) == 0 || len(id) > 64 {
		return false
	}
	for _, ch := range id {
		if !(ch >= 'a' && ch <= 'z' || ch >= 'A' && ch <= 'Z' || ch >= '0' && ch <= '9' || ch == '-') {
			return false
		}
	}
	return true
}

func validateLeaf(name string) error {
	if name == "" || name == "." || name == ".." || filepath.Base(name) != name || strings.ContainsAny(name, `/\\`) {
		return fmt.Errorf("invalid single-leaf name %q", name)
	}
	return nil
}
