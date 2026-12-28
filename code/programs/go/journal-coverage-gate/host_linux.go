//go:build linux

package main

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"sort"
	"strconv"
	"sync"
	"syscall"
	"time"
	"unsafe"
)

type NativeRootedFixtureFSOpener struct{}

type nativeRootedFixtureFS struct {
	root    string
	file    *os.File
	allowed map[string]bool
}

type directoryFDOpener func(string) (int, error)
type directoryFDCloser func(*os.File) error

type artifactDirectoryPolicy uint8

const (
	artifactParentDirectoryPolicy artifactDirectoryPolicy = iota + 1
	artifactChildDirectoryPolicy
)

var errArtifactDirectoryPolicy = errors.New("artifact directory owner or mode violates policy")

func openDirectoryNoFollow(path string) (int, error) {
	return syscall.Open(path, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
}

func closeDirectoryHandle(file *os.File) error { return file.Close() }

func openDirectoryVerified(path string, expected os.FileInfo, open directoryFDOpener, close directoryFDCloser) (*os.File, error) {
	if expected == nil || !expected.IsDir() || open == nil || close == nil {
		return nil, errors.New("expected directory identity, opener, and closer are required")
	}
	fd, err := open(path)
	if err != nil {
		return nil, err
	}
	file := os.NewFile(uintptr(fd), path)
	if file == nil {
		closeErr := syscall.Close(fd)
		return nil, errors.Join(errors.New("opened directory descriptor is invalid"), closeErr)
	}
	opened, statErr := file.Stat()
	if statErr != nil {
		return nil, errors.Join(fmt.Errorf("stat opened directory: %w", statErr), close(file))
	}
	if !opened.IsDir() || !os.SameFile(expected, opened) {
		return nil, errors.Join(errors.New("opened directory identity differs from pre-open target"), close(file))
	}
	return file, nil
}

// validateArtifactDirectoryInfo checks the metadata observed by fstat on an
// already-open directory. The parent may be readable/searchable by other
// users, but they must not be able to create or replace entries there. A run
// directory is stricter because it is inherited by a child process.
func validateArtifactDirectoryInfo(info os.FileInfo, effectiveUID uint32, policy artifactDirectoryPolicy) error {
	if info == nil || !info.IsDir() {
		return fmt.Errorf("%w: handle is not a directory", errArtifactDirectoryPolicy)
	}
	stat, ok := info.Sys().(*syscall.Stat_t)
	if !ok {
		return fmt.Errorf("%w: owner identity is unavailable", errArtifactDirectoryPolicy)
	}
	if stat.Uid != effectiveUID {
		return fmt.Errorf("%w: directory owner %d does not match effective UID %d", errArtifactDirectoryPolicy, stat.Uid, effectiveUID)
	}
	mode := info.Mode()
	if mode&(os.ModeSetuid|os.ModeSetgid|os.ModeSticky) != 0 {
		return fmt.Errorf("%w: special permission bits are set", errArtifactDirectoryPolicy)
	}
	permissions := mode.Perm()
	switch policy {
	case artifactParentDirectoryPolicy:
		if permissions&0o700 != 0o700 || permissions&0o022 != 0 {
			return fmt.Errorf("%w: parent needs owner 0700 access and no group/other write", errArtifactDirectoryPolicy)
		}
	case artifactChildDirectoryPolicy:
		if permissions != 0o700 {
			return fmt.Errorf("%w: child mode must be exactly 0700", errArtifactDirectoryPolicy)
		}
	default:
		return fmt.Errorf("%w: unknown directory policy", errArtifactDirectoryPolicy)
	}
	return nil
}

// validateOpenedArtifactDirectory closes a newly opened descriptor once if
// its fstat or policy check fails. The callback keeps the close result visible
// beside the primary rejection and is shared with deterministic fault tests.
func validateOpenedArtifactDirectory(file *os.File, policy artifactDirectoryPolicy, close directoryFDCloser) error {
	if file == nil || close == nil {
		return errors.New("opened artifact directory and closer are required")
	}
	info, err := file.Stat()
	if err != nil {
		return errors.Join(fmt.Errorf("stat opened artifact directory: %w", err), close(file))
	}
	if err := validateArtifactDirectoryInfo(info, uint32(os.Geteuid()), policy); err != nil {
		return errors.Join(err, close(file))
	}
	return nil
}

func (NativeRootedFixtureFSOpener) OpenRoot(path string, allowedNames []string) (RootedFixtureFS, error) {
	canonical, err := filepath.EvalSymlinks(path)
	if err != nil {
		return nil, err
	}
	info, err := os.Stat(canonical)
	if err != nil || !info.IsDir() {
		return nil, fmt.Errorf("root is not a directory: %s", canonical)
	}
	file, err := openDirectoryVerified(canonical, info, openDirectoryNoFollow, closeDirectoryHandle)
	if err != nil {
		return nil, err
	}
	allowed := make(map[string]bool, len(allowedNames))
	for _, name := range allowedNames {
		if err := validateLeaf(name); err != nil {
			return nil, errors.Join(err, file.Close())
		}
		if allowed[name] {
			return nil, errors.Join(fmt.Errorf("duplicate rooted name %q", name), file.Close())
		}
		allowed[name] = true
	}
	return &nativeRootedFixtureFS{root: canonical, file: file, allowed: allowed}, nil
}

func (r *nativeRootedFixtureFS) CanonicalRoot() string { return r.root }

func (r *nativeRootedFixtureFS) OpenRegular(name string) (io.ReadCloser, error) {
	if err := validateLeaf(name); err != nil {
		return nil, err
	}
	if !r.allowed[name] {
		return nil, fmt.Errorf("rooted input name %q is not allowlisted", name)
	}
	fd, err := syscall.Openat(int(r.file.Fd()), name, syscall.O_RDONLY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return nil, err
	}
	f := os.NewFile(uintptr(fd), filepath.Join(r.root, name))
	info, err := f.Stat()
	if err != nil {
		return nil, errors.Join(err, f.Close())
	}
	if !info.Mode().IsRegular() {
		return nil, errors.Join(errors.New("fixture path is not a regular file"), f.Close())
	}
	return f, nil
}

func (r *nativeRootedFixtureFS) Names() ([]string, error) {
	fd, err := syscall.Openat(int(r.file.Fd()), ".", syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return nil, err
	}
	dir := os.NewFile(uintptr(fd), r.root)
	names, readErr := dir.Readdirnames(-1)
	closeErr := dir.Close()
	if readErr != nil {
		return nil, errors.Join(readErr, closeErr)
	}
	if closeErr != nil {
		return nil, closeErr
	}
	sort.Strings(names)
	return names, nil
}

func (r *nativeRootedFixtureFS) Close() error { return r.file.Close() }

type executableFile interface {
	io.Reader
	Stat() (os.FileInfo, error)
	Close() error
	Fd() uintptr
}

type executableFileOpener interface {
	Open(string) (executableFile, error)
	OpenPinnedProc(string) (executableFile, error)
}

type nativeExecutableFileOpener struct{}

func (nativeExecutableFileOpener) Open(path string) (executableFile, error) {
	fd, err := syscall.Open(path, syscall.O_RDONLY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return nil, err
	}
	file := os.NewFile(uintptr(fd), path)
	if file == nil {
		return nil, errors.Join(errors.New("opened executable descriptor is invalid"), syscall.Close(fd))
	}
	return file, nil
}

func (nativeExecutableFileOpener) OpenPinnedProc(path string) (executableFile, error) {
	file, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	return file, nil
}

type NativeCommandRunner struct{ files executableFileOpener }

const maxCommandOutputLimit int64 = 4 << 20

func parentPinnedExecutablePath(file executableFile, files executableFileOpener) (path string, startErr, cleanupErr error) {
	if file == nil {
		return "", errors.New("pinned executable descriptor is missing"), nil
	}
	parentInfo, err := file.Stat()
	if err != nil || !parentInfo.Mode().IsRegular() || parentInfo.Mode()&0o111 == 0 {
		return "", errors.Join(errors.New("pinned executable descriptor is not executable regular data"), err), nil
	}
	path = fmt.Sprintf("/proc/%d/fd/%d", os.Getpid(), file.Fd())
	if files == nil {
		return "", errors.New("pinned executable procfs opener is required"), nil
	}
	probe, err := files.OpenPinnedProc(path)
	if err != nil {
		return "", fmt.Errorf("pinned executable procfs path is unavailable: %w", err), nil
	}
	probeInfo, statErr := probe.Stat()
	cleanupErr = probe.Close()
	if statErr != nil || !probeInfo.Mode().IsRegular() || !os.SameFile(parentInfo, probeInfo) || probeInfo.Size() != parentInfo.Size() {
		return "", errors.Join(errors.New("pinned executable procfs path failed identity probe"), statErr), cleanupErr
	}
	return path, nil, cleanupErr
}

func (r NativeCommandRunner) Run(parent context.Context, spec CommandSpec) CommandResult {
	result := CommandResult{ExitCode: -1}
	var err error
	if !filepath.IsAbs(spec.Path) || !filepath.IsAbs(spec.Dir) || spec.Timeout <= 0 || spec.OutputLimit <= 0 || spec.OutputLimit > maxCommandOutputLimit {
		result.StartErr = errors.New("command requires absolute executable, directory, timeout, and output limit")
		return result
	}
	if parent == nil {
		parent = context.Background()
	}
	args := append([]string(nil), spec.Args...)
	env := append([]string(nil), spec.Env...)
	var dirCopy, statusReader, statusWriter *os.File
	var executableFile executableFile
	var pinnedExecutablePath string
	if spec.Artifact != nil {
		if spec.Artifact.binaryPath != spec.Path {
			result.StartErr = errors.New("command path does not match bound compiled test binary")
			return result
		}
		files := r.files
		if files == nil {
			files = nativeExecutableFileOpener{}
		}
		var identity ExecutableIdentity
		var openCleanupErr error
		executableFile, identity, err, openCleanupErr = openVerifiedExecutable(spec.Path, files)
		result.CleanupErr = openCleanupErr
		if err != nil {
			result.StartErr = err
			return result
		}
		if identity.SHA256 != spec.Artifact.binarySHA || identity.Size != spec.Artifact.binarySize {
			result.StartErr = errors.New("compiled test binary changed after binding")
			result.CleanupErr = errors.Join(result.CleanupErr, executableFile.Close())
			return result
		}
		var probeCloseErr error
		pinnedExecutablePath, err, probeCloseErr = parentPinnedExecutablePath(executableFile, files)
		result.CleanupErr = errors.Join(result.CleanupErr, probeCloseErr)
		if err != nil || probeCloseErr != nil {
			if err == nil {
				err = errors.New("pinned executable procfs probe cleanup failed")
			}
			result.StartErr = err
			result.CleanupErr = errors.Join(result.CleanupErr, executableFile.Close())
			return result
		}
		source, ok := spec.Artifact.run.(artifactTransferSource)
		if !ok {
			result.StartErr = ErrUnsupportedHost
			result.CleanupErr = errors.Join(result.CleanupErr, executableFile.Close())
			return result
		}
		if err := source.prepareChildSnapshot(); err != nil {
			result.StartErr = err
			result.CleanupErr = errors.Join(result.CleanupErr, executableFile.Close())
			return result
		}
		fd, device, inode, err := source.duplicateDirectoryFD()
		if err != nil {
			result.StartErr = err
			result.CleanupErr = errors.Join(result.CleanupErr, executableFile.Close())
			return result
		}
		dirCopy = os.NewFile(fd, "run-artifact-directory-transfer")
		statusReader, statusWriter, err = os.Pipe()
		if err != nil {
			result.StartErr = err
			result.CleanupErr = errors.Join(result.CleanupErr, dirCopy.Close())
			result.CleanupErr = errors.Join(result.CleanupErr, executableFile.Close())
			return result
		}
		bindingEnv := map[string]string{
			"COVERAGE_RUN_ID":        spec.Artifact.runID,
			"COVERAGE_SOURCE_SHA256": spec.Artifact.sourceSHA,
			"COVERAGE_BUILD_CONTEXT": spec.Artifact.buildCtx,
			"COVERAGE_TOOLCHAIN":     spec.Artifact.toolchain,
			"COVERAGE_RUN_DEVICE":    strconv.FormatUint(device, 10),
			"COVERAGE_RUN_INODE":     strconv.FormatUint(inode, 10),
		}
		env = withEnv(env, bindingEnv)
	}
	ctx, cancel := context.WithTimeout(parent, spec.Timeout)
	defer cancel()
	commandPath := spec.Path
	commandArgs := args
	if executableFile != nil {
		commandPath = pinnedExecutablePath
	}
	cmd := exec.CommandContext(ctx, commandPath, commandArgs...)
	if executableFile != nil {
		cmd.Args[0] = spec.Path
	}
	cmd.Dir = spec.Dir
	cmd.Env = env
	cmd.WaitDelay = 2 * time.Second
	if dirCopy != nil {
		cmd.ExtraFiles = []*os.File{dirCopy, statusWriter}
	}
	stdout := &limitedOutput{limit: spec.OutputLimit}
	stderr := &limitedOutput{limit: spec.OutputLimit}
	cmd.Stdout, cmd.Stderr = stdout, stderr
	if err := cmd.Start(); err != nil {
		result.StartErr = err
		result.Canceled = errors.Is(ctx.Err(), context.Canceled) || errors.Is(parent.Err(), context.Canceled)
		result.TimedOut = errors.Is(ctx.Err(), context.DeadlineExceeded)
		if dirCopy != nil {
			result.CleanupErr = errors.Join(result.CleanupErr, dirCopy.Close())
		}
		if statusWriter != nil {
			result.CleanupErr = errors.Join(result.CleanupErr, statusWriter.Close())
		}
		if statusReader != nil {
			result.CleanupErr = errors.Join(result.CleanupErr, statusReader.Close())
		}
		if executableFile != nil {
			result.CleanupErr = errors.Join(result.CleanupErr, executableFile.Close())
		}
		return result
	}
	result.Started = true
	var statusDone chan statusPipeResult
	if dirCopy != nil {
		result.CleanupErr = errors.Join(result.CleanupErr, dirCopy.Close())
		result.CleanupErr = errors.Join(result.CleanupErr, statusWriter.Close())
		result.CleanupErr = errors.Join(result.CleanupErr, executableFile.Close())
		statusDone = make(chan statusPipeResult, 1)
		go func() {
			data, readErr, closeErr := readStatusPipe(ctx, statusReader, spec.Timeout)
			statusDone <- statusPipeResult{data: data, err: readErr, closeErr: closeErr}
		}()
	}
	err = cmd.Wait()
	result.Stdout, result.Stderr = append([]byte(nil), stdout.buf.Bytes()...), append([]byte(nil), stderr.buf.Bytes()...)
	result.StdoutTruncated, result.StderrTruncated = stdout.truncated, stderr.truncated
	if ctx.Err() == context.DeadlineExceeded {
		result.TimedOut = true
	}
	if ctx.Err() == context.Canceled || parent.Err() == context.Canceled {
		result.Canceled = true
	}
	if statusDone != nil {
		result = applyStatusPipeResult(result, <-statusDone)
	}
	if err == nil {
		result.ExitCode = 0
		return result
	}
	var exitErr *exec.ExitError
	if errors.As(err, &exitErr) {
		result.ExitCode = exitErr.ExitCode()
		if status, ok := exitErr.Sys().(syscall.WaitStatus); ok && status.Signaled() {
			result.Signal = status.Signal().String()
		}
		return result
	}
	result.WaitErr = err
	return result
}

func InspectExecutable(path string) (ExecutableIdentity, error) {
	f, identity, startErr, cleanupErr := openVerifiedExecutable(path, nativeExecutableFileOpener{})
	if startErr != nil {
		return ExecutableIdentity{}, errors.Join(startErr, cleanupErr)
	}
	if err := f.Close(); err != nil {
		return ExecutableIdentity{}, err
	}
	return identity, nil
}

func openVerifiedExecutable(path string, opener executableFileOpener) (file executableFile, identity ExecutableIdentity, startErr, cleanupErr error) {
	if !filepath.IsAbs(path) {
		return nil, ExecutableIdentity{}, errors.New("compiled test binary path must be absolute"), nil
	}
	if opener == nil {
		return nil, ExecutableIdentity{}, errors.New("compiled test binary opener is required"), nil
	}
	f, err := opener.Open(path)
	if err != nil {
		return nil, ExecutableIdentity{}, err, nil
	}
	keep := false
	defer func() {
		panicValue := recover()
		if !keep {
			cleanupErr = f.Close()
			file = nil
		}
		if panicValue != nil {
			panic(panicValue)
		}
	}()
	before, err := f.Stat()
	if err != nil {
		return nil, ExecutableIdentity{}, err, nil
	}
	if !before.Mode().IsRegular() || before.Mode().Perm()&0o111 == 0 || before.Size() <= 0 || before.Size() > 1<<30 {
		return nil, ExecutableIdentity{}, errors.New("compiled test binary is not an executable bounded regular file"), nil
	}
	hash := sha256.New()
	n, err := io.CopyN(hash, f, before.Size())
	if err != nil || n != before.Size() {
		return nil, ExecutableIdentity{}, errors.Join(err, io.ErrUnexpectedEOF), nil
	}
	after, err := f.Stat()
	if err != nil {
		return nil, ExecutableIdentity{}, err, nil
	}
	beforeStat, bok := before.Sys().(*syscall.Stat_t)
	afterStat, aok := after.Sys().(*syscall.Stat_t)
	if !bok || !aok || beforeStat.Dev != afterStat.Dev || beforeStat.Ino != afterStat.Ino || before.Size() != after.Size() || before.ModTime() != after.ModTime() {
		return nil, ExecutableIdentity{}, errors.New("compiled test binary changed while being inspected"), nil
	}
	identity = ExecutableIdentity{Path: path, SHA256: hex.EncodeToString(hash.Sum(nil)), Size: before.Size()}
	keep = true
	return f, identity, nil, nil
}

type statusPipeResult struct {
	data     []byte
	err      error
	closeErr error
}

func applyStatusPipeResult(result CommandResult, status statusPipeResult) CommandResult {
	result.ArtifactStatus = append([]byte(nil), status.data...)
	result.ArtifactStatusErr = status.err
	result.CleanupErr = errors.Join(result.CleanupErr, status.closeErr)
	return result
}

type pollFD struct {
	fd      int32
	events  int16
	revents int16
}

func readStatusPipe(ctx context.Context, file *os.File, timeout time.Duration) (data []byte, readErr error, closeErr error) {
	if file == nil {
		return nil, errors.New("status pipe reader is nil"), nil
	}
	if ctx == nil {
		ctx = context.Background()
	}
	defer func() { closeErr = file.Close() }()
	fd := int(file.Fd())
	if err := syscall.SetNonblock(fd, true); err != nil {
		return nil, err, nil
	}
	deadline := time.Now().Add(timeout)
	var buf [4096]byte
	for {
		if err := ctx.Err(); err != nil {
			return data, err, nil
		}
		remainingCap := (16 << 10) - len(data)
		readCap := len(buf)
		if remainingCap+1 < readCap {
			readCap = remainingCap + 1
		}
		if readCap < 1 {
			readCap = 1
		}
		n, err := syscall.Read(fd, buf[:readCap])
		if n > 0 {
			allowed := (16 << 10) - len(data)
			if n > allowed {
				if allowed > 0 {
					data = append(data, buf[:allowed]...)
				}
				return data, ErrInputTooLarge, nil
			}
			data = append(data, buf[:n]...)
		}
		if err == nil && n == 0 {
			return data, nil, nil
		}
		if err == nil {
			continue
		}
		if err != syscall.EAGAIN && err != syscall.EWOULDBLOCK && err != syscall.EINTR {
			return nil, err, nil
		}
		remaining := time.Until(deadline)
		if ctxDeadline, ok := ctx.Deadline(); ok && time.Until(ctxDeadline) < remaining {
			remaining = time.Until(ctxDeadline)
		}
		if remaining <= 0 {
			return nil, context.DeadlineExceeded, nil
		}
		millis := int(remaining / time.Millisecond)
		if millis < 1 {
			millis = 1
		}
		if millis > 100 {
			millis = 100
		}
		pfd := pollFD{fd: int32(fd), events: 0x0001 | 0x0008 | 0x0010 | 0x0020}
		_, _, errno := syscall.Syscall(syscall.SYS_POLL, uintptr(unsafe.Pointer(&pfd)), 1, uintptr(millis))
		if errno != 0 && errno != syscall.EINTR {
			return nil, errno, nil
		}
	}
}

type NativeExportDataOpener struct{}

func (NativeExportDataOpener) OpenExport(path string) (io.ReadCloser, error) {
	if !filepath.IsAbs(path) {
		return nil, errors.New("export path must be absolute")
	}
	fd, err := syscall.Open(path, syscall.O_RDONLY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return nil, err
	}
	f := os.NewFile(uintptr(fd), path)
	info, err := f.Stat()
	if err != nil {
		return nil, errors.Join(err, f.Close())
	}
	if !info.Mode().IsRegular() {
		return nil, errors.Join(errors.New("export is not a regular file"), f.Close())
	}
	return f, nil
}

type nativeArtifactRunFactory struct{}
type nativeArtifactParentRoot struct {
	root   string
	file   *os.File
	mu     sync.Mutex
	closed bool
}
type nativeArtifactRun struct {
	root            string
	runID           string
	file            *os.File
	mu              sync.Mutex
	closed          bool
	created         bool
	childExpected   bool
	ownedName       string
	wrote           bool
	verified        bool
	expectedSize    int64
	expectedHash    [32]byte
	expectedModTime int64
	expectedInode   uint64
}
type nativeSnapshotSink struct {
	run      *nativeArtifactRun
	file     *os.File
	closed   bool
	writeErr error
	synced   bool
}

func (nativeArtifactRunFactory) OpenParentRoot(parentRoot string) (ArtifactParentRoot, error) {
	if !filepath.IsAbs(parentRoot) {
		return nil, errors.New("artifact parent must be absolute")
	}
	canonical, err := filepath.EvalSymlinks(parentRoot)
	if err != nil {
		return nil, err
	}
	rootInfo, err := os.Stat(canonical)
	if err != nil || !rootInfo.IsDir() {
		return nil, errors.New("artifact parent is not a directory")
	}
	rootFile, err := openDirectoryVerified(canonical, rootInfo, openDirectoryNoFollow, closeDirectoryHandle)
	if err != nil {
		return nil, err
	}
	if err := validateOpenedArtifactDirectory(rootFile, artifactParentDirectoryPolicy, closeDirectoryHandle); err != nil {
		return nil, err
	}
	return &nativeArtifactParentRoot{root: canonical, file: rootFile}, nil
}

func (p *nativeArtifactParentRoot) CreateRun(runID string) (ArtifactRun, error) {
	if !validRunID(runID) {
		return nil, ErrRunIDInvalid
	}
	p.mu.Lock()
	defer p.mu.Unlock()
	if p.closed {
		return nil, os.ErrClosed
	}
	parentInfo, err := p.file.Stat()
	if err != nil {
		return nil, fmt.Errorf("revalidate pinned artifact parent: %w", err)
	}
	if err := validateArtifactDirectoryInfo(parentInfo, uint32(os.Geteuid()), artifactParentDirectoryPolicy); err != nil {
		return nil, fmt.Errorf("revalidate pinned artifact parent: %w", err)
	}
	rootFD := int(p.file.Fd())
	if err := syscall.Mkdirat(rootFD, runID, 0o700); err != nil {
		return nil, err
	}
	runFD, err := syscall.Openat(rootFD, runID, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return nil, err
	}
	root := filepath.Join(p.root, runID)
	runFile := os.NewFile(uintptr(runFD), root)
	if runFile == nil {
		return nil, errors.Join(errors.New("opened artifact run descriptor is invalid"), syscall.Close(runFD))
	}
	if err := validateOpenedArtifactDirectory(runFile, artifactChildDirectoryPolicy, closeDirectoryHandle); err != nil {
		return nil, fmt.Errorf("validate opened artifact run: %w", err)
	}
	return &nativeArtifactRun{root: root, runID: runID, file: runFile}, nil
}
func (p *nativeArtifactParentRoot) Close() error {
	p.mu.Lock()
	defer p.mu.Unlock()
	if p.closed {
		return errors.New("artifact parent root closed more than once")
	}
	p.closed = true
	return p.file.Close()
}

func (r *nativeArtifactRun) Store() SnapshotStore   { return r }
func (r *nativeArtifactRun) Reader() SnapshotReader { return r }
func (r *nativeArtifactRun) artifactRunID() string  { return r.runID }
func (r *nativeArtifactRun) Close() error {
	r.mu.Lock()
	defer r.mu.Unlock()
	if r.closed {
		return errors.New("artifact run closed more than once")
	}
	r.closed = true
	return r.file.Close()
}
func (r *nativeArtifactRun) duplicateDirectoryFD() (uintptr, uint64, uint64, error) {
	r.mu.Lock()
	defer r.mu.Unlock()
	if r.closed {
		return 0, 0, 0, os.ErrClosed
	}
	info, err := r.file.Stat()
	if err != nil {
		return 0, 0, 0, err
	}
	stat, ok := info.Sys().(*syscall.Stat_t)
	if !ok || !info.IsDir() {
		return 0, 0, 0, errors.New("artifact run descriptor identity unavailable")
	}
	fd, err := syscall.Openat(int(r.file.Fd()), ".", syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return 0, 0, 0, err
	}
	syscall.CloseOnExec(fd)
	return uintptr(fd), uint64(stat.Dev), stat.Ino, nil
}
func (r *nativeArtifactRun) prepareChildSnapshot() error {
	r.mu.Lock()
	defer r.mu.Unlock()
	if r.closed {
		return os.ErrClosed
	}
	if r.created {
		return errors.New("artifact run already owns a snapshot")
	}
	r.created, r.childExpected, r.ownedName = true, true, "snapshot.json"
	return nil
}
func (r *nativeArtifactRun) registerChildSnapshot(sha string, size int64) error {
	r.mu.Lock()
	defer r.mu.Unlock()
	if r.closed || !r.childExpected || r.ownedName != "snapshot.json" || len(sha) != 64 || size <= 0 {
		return errors.New("child snapshot registration does not match prepared run")
	}
	digest, err := hex.DecodeString(sha)
	if err != nil || len(digest) != sha256.Size {
		return errors.New("child snapshot digest is malformed")
	}
	copy(r.expectedHash[:], digest)
	r.expectedSize = size
	r.verified = true
	return nil
}
func (r *nativeArtifactRun) CreateExclusive(name string) (SnapshotSink, error) {
	if name != "snapshot.json" {
		return nil, errors.New("artifact run only owns snapshot.json")
	}
	r.mu.Lock()
	defer r.mu.Unlock()
	if r.closed {
		return nil, os.ErrClosed
	}
	if r.created {
		return nil, errors.New("artifact run already created its one snapshot")
	}
	fd, err := syscall.Openat(int(r.file.Fd()), name, syscall.O_RDWR|syscall.O_CREAT|syscall.O_EXCL|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0o600)
	if err != nil {
		return nil, err
	}
	r.created, r.ownedName = true, name
	return &nativeSnapshotSink{run: r, file: os.NewFile(uintptr(fd), filepath.Join(r.root, name))}, nil
}
func (s *nativeSnapshotSink) Write(data []byte) (int, error) {
	if s.closed {
		return 0, os.ErrClosed
	}
	n, err := s.file.Write(data)
	if err != nil {
		s.writeErr = errors.Join(s.writeErr, err)
	}
	return n, err
}
func (s *nativeSnapshotSink) Sync() error {
	if s.closed {
		return os.ErrClosed
	}
	err := s.file.Sync()
	if err == nil {
		s.synced = true
	}
	return err
}
func (s *nativeSnapshotSink) Close() error {
	if s.closed {
		return errors.New("snapshot sink closed more than once")
	}
	s.closed = true
	var primary error
	if s.writeErr != nil {
		primary = s.writeErr
	}
	if !s.synced {
		primary = errors.Join(primary, errors.New("snapshot sink was not successfully synced"))
	}
	info, err := s.file.Stat()
	if err != nil && primary == nil {
		primary = err
	} else if err == nil && !info.Mode().IsRegular() && primary == nil {
		primary = errors.New("snapshot is not a regular file")
	} else if err == nil && (info.Size() < 0 || info.Size() > 64<<20) && primary == nil {
		primary = ErrInputTooLarge
	} else if err == nil && primary == nil {
		data := make([]byte, info.Size())
		if len(data) > 0 {
			n, readErr := s.file.ReadAt(data, 0)
			if readErr != nil && readErr != io.EOF {
				primary = readErr
			} else if n != len(data) {
				primary = io.ErrUnexpectedEOF
			}
		}
		if primary == nil {
			st, ok := info.Sys().(*syscall.Stat_t)
			if !ok {
				primary = errors.New("snapshot stat identity unavailable")
			} else {
				s.run.mu.Lock()
				s.run.expectedSize = info.Size()
				s.run.expectedHash = sha256.Sum256(data)
				s.run.expectedModTime = info.ModTime().UnixNano()
				s.run.expectedInode = st.Ino
				s.run.mu.Unlock()
			}
		}
	}
	closeErr := s.file.Close()
	if primary == nil && closeErr == nil {
		s.run.mu.Lock()
		s.run.verified = true
		s.run.mu.Unlock()
	}
	return errors.Join(primary, closeErr)
}
func (r *nativeArtifactRun) ReadOwned(name string, maxBytes int64) (data []byte, resultErr error) {
	if name != "snapshot.json" {
		return nil, errors.New("artifact run only owns snapshot.json")
	}
	if maxBytes <= 0 {
		return nil, errors.New("snapshot byte limit must be positive")
	}
	r.mu.Lock()
	if r.closed {
		r.mu.Unlock()
		return nil, os.ErrClosed
	}
	if !r.created || r.ownedName != name || !r.verified {
		r.mu.Unlock()
		return nil, errors.New("snapshot is not a verified artifact owned by this run")
	}
	expectedSize, expectedHash, expectedModTime, expectedInode, childExpected := r.expectedSize, r.expectedHash, r.expectedModTime, r.expectedInode, r.childExpected
	r.mu.Unlock()
	fd, err := syscall.Openat(int(r.file.Fd()), name, syscall.O_RDONLY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return nil, err
	}
	f := os.NewFile(uintptr(fd), filepath.Join(r.root, name))
	defer func() {
		panicValue := recover()
		closeErr := f.Close()
		resultErr = errors.Join(resultErr, closeErr)
		if panicValue != nil {
			panic(panicValue)
		}
	}()
	info, err := f.Stat()
	if err != nil {
		return nil, err
	}
	if !info.Mode().IsRegular() {
		return nil, errors.New("snapshot is not regular")
	}
	data, readErr := io.ReadAll(io.LimitReader(f, maxBytes+1))
	if int64(len(data)) > maxBytes {
		readErr = errors.Join(readErr, ErrInputTooLarge)
		data = data[:maxBytes]
	}
	after, statErr := f.Stat()
	readErr = errors.Join(readErr, statErr)
	if statErr == nil {
		st, ok := after.Sys().(*syscall.Stat_t)
		beforeStat, beforeOK := info.Sys().(*syscall.Stat_t)
		identityChanged := !ok || !beforeOK || after.ModTime().UnixNano() != info.ModTime().UnixNano() || st.Ino != beforeStat.Ino
		if !ok || identityChanged || int64(len(data)) != expectedSize || after.Size() != expectedSize || sha256.Sum256(data) != expectedHash || (!childExpected && (after.ModTime().UnixNano() != expectedModTime || st.Ino != expectedInode)) {
			readErr = errors.Join(readErr, errors.New("owned snapshot changed after close"))
		}
	}
	if readErr != nil {
		return nil, readErr
	}
	return data, nil
}
