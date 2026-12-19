//go:build linux && amd64

package main

import (
	"bytes"
	"crypto/rand"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"regexp"
	"runtime"
	"sort"
	"strings"
	"syscall"
	"unicode"
	"unicode/utf8"
	"unsafe"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/sandbox"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/source"
)

const (
	maxNativeCallerTools          = 32
	maxNativeExecutableBytes      = int64(64 << 20)
	maxNativeExecutableTotalBytes = int64(256 << 20)
	maxNativePlanSteps            = 256
	maxNativeDeclaredOutputs      = 256
	maxNativeOutputPathBytes      = 256
	maxNativeOutputBytes          = int64(16 << 20)
	maxNativeOutputTotalBytes     = int64(64 << 20)
	maxNativeReceiptBytes         = 256 << 10
	nativeELF64HeaderSize         = uint64(64)
	nativeELF64ProgramHeaderSize  = uint64(56)
	maxNativeProgramTableBytes    = uint64(64 << 10)
	nativeELFPageSize             = uint64(4096)
	atRemovedir                   = uintptr(0x200)
)

var nativeToolNamePattern = regexp.MustCompile(`^[A-Za-z_][A-Za-z0-9_-]*$`)

type nativeToolPin struct{ Name, SHA256, Path string }
type nativeStagedTool struct {
	Name, SHA256, Path string
	Size               int64
	Identity           nativeFileIdentity
}
type nativeStagedExecutables struct {
	RunnerPath     string
	RunnerSHA256   string
	RunnerSize     int64
	RunnerIdentity nativeFileIdentity
	Tools          []nativeStagedTool
	TotalBytes     int64
}

type nativeReceiptTool struct {
	Name   string `json:"name"`
	SHA256 string `json:"sha256"`
}
type nativeReceiptOutput struct {
	Path   string `json:"path"`
	Size   int64  `json:"size"`
	SHA256 string `json:"sha256"`
}
type nativeReceipt struct {
	Schema     string                `json:"schema"`
	Package    string                `json:"package"`
	Target     string                `json:"target"`
	BuildSteps int                   `json:"build_steps"`
	TestSteps  int                   `json:"test_steps"`
	Tools      []nativeReceiptTool   `json:"tools"`
	Outputs    []nativeReceiptOutput `json:"outputs"`
}

// nativeLayout keeps the action-visible roots and private control/executable
// staging in sibling directories under one unique owner-only run directory.
// The run root itself is never mounted into an action.
type nativeLayout struct {
	RunID, RootPath, RunsPath              string
	RunnerPath, ToolsPath, ControlPath     string
	BuildPath, TestPath, HomePath, TmpPath string
	root                                   *os.File
	runsParent                             *os.File
	dirs                                   map[string]*os.File
	rootIdentity                           nativeFileIdentity
	runsIdentity                           nativeFileIdentity
	dirIdentities                          map[string]nativeFileIdentity
}

var nativeLayoutChildren = []struct{ key, name string }{
	{key: "runner", name: "runner"},
	{key: "tools", name: "tools"},
	{key: "control", name: "control"},
	{key: "build", name: "build"},
	{key: "test", name: "test"},
	{key: "home", name: "home"},
	{key: "tmp", name: "tmp"},
}

type nativeFileIdentity struct{ Dev, Ino uint64 }

type nativeLayoutCleanupFailure struct {
	RunID string
	Cause error
}

func (e *nativeLayoutCleanupFailure) Error() string { return e.Cause.Error() }
func (e *nativeLayoutCleanupFailure) Unwrap() error { return e.Cause }

func (l *nativeLayout) CloseDescriptors() error {
	var first error
	for key, f := range l.dirs {
		if err := f.Close(); err != nil && first == nil {
			first = err
		}
		delete(l.dirs, key)
	}
	if l.root != nil {
		if err := l.root.Close(); err != nil && first == nil {
			first = err
		}
		l.root = nil
	}
	if l.runsParent != nil {
		if err := l.runsParent.Close(); err != nil && first == nil {
			first = err
		}
		l.runsParent = nil
	}
	return first
}

func (l *nativeLayout) dir(name string) *os.File { return l.dirs[name] }

func nativeUserHome() (string, error) {
	home, ok := os.LookupEnv("HOME")
	if !ok || home == "" {
		return "", errors.New("HOME candidate is unavailable")
	}
	if !filepath.IsAbs(home) {
		return "", errors.New("HOME candidate is not absolute")
	}
	return home, nil
}

type nativeDirTrust uint8

const (
	nativeDirRootOrEUID nativeDirTrust = iota
	nativeDirEUID
	nativeDirPrivate
)

type nativeDataPathPart struct {
	name   string
	policy nativeDirTrust
}

var nativeDataPathParts = []nativeDataPathPart{
	{name: ".local", policy: nativeDirRootOrEUID},
	{name: "share", policy: nativeDirEUID},
	{name: "kiln", policy: nativeDirPrivate},
	{name: "native-n2", policy: nativeDirPrivate},
	{name: "runs", policy: nativeDirPrivate},
}

func openTrustedNativeHome(name string) (int, string, error) {
	if !filepath.IsAbs(name) {
		return -1, "", errors.New("home path is not absolute")
	}
	for _, part := range strings.Split(name, string(filepath.Separator)) {
		if part == ".." {
			return -1, "", errors.New("home path contains parent traversal")
		}
	}
	clean := filepath.Clean(name)
	fd, err := syscall.Open(string(filepath.Separator), syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC, 0)
	if err != nil {
		return -1, "", err
	}
	if err := verifyNativePathAncestor(fd); err != nil {
		syscall.Close(fd)
		return -1, "", err
	}
	parts := strings.Split(strings.TrimPrefix(clean, string(filepath.Separator)), string(filepath.Separator))
	for _, part := range parts {
		if part == "" || part == "." {
			continue
		}
		next, e := syscall.Openat(fd, part, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
		if e != nil {
			syscall.Close(fd)
			return -1, "", fmt.Errorf("open home component %q: %w", part, e)
		}
		if e := verifyNativePathAncestor(next); e != nil {
			syscall.Close(next)
			syscall.Close(fd)
			return -1, "", fmt.Errorf("home component %q: %w", part, e)
		}
		syscall.Close(fd)
		fd = next
	}
	if err := verifyNativeOwnerDir(fd, nativeDirEUID); err != nil {
		syscall.Close(fd)
		return -1, "", fmt.Errorf("final home: %w", err)
	}
	return fd, clean, nil
}

func verifyNativePathAncestor(fd int) error {
	var st syscall.Stat_t
	if err := syscall.Fstat(fd, &st); err != nil {
		return err
	}
	uid := uint32(os.Geteuid())
	if st.Mode&syscall.S_IFMT != syscall.S_IFDIR || (st.Uid != 0 && st.Uid != uid) || st.Mode&0o022 != 0 {
		return errors.New("home path ancestor has an untrusted owner or write mode")
	}
	return nil
}

func preflightNativeDataPath(homeFD int) error {
	current, err := dupNativeCloexec(homeFD)
	if err != nil {
		return err
	}
	defer func() {
		if current >= 0 {
			_ = syscall.Close(current)
		}
	}()
	for _, item := range nativeDataPathParts {
		fd, err := syscall.Openat(current, item.name, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
		if err == syscall.ENOENT {
			return nil
		}
		if err != nil {
			return fmt.Errorf("open existing %s: %w", item.name, err)
		}
		if err := verifyNativeOwnerDir(fd, item.policy); err != nil {
			syscall.Close(fd)
			return fmt.Errorf("existing %s: %w", item.name, err)
		}
		syscall.Close(current)
		current = -1
		current = fd
	}
	return nil
}

func createNativeLayout(home, checkout string) (*nativeLayout, error) {
	checkoutPath, checkoutFD, err := openCanonicalNativeRoot(checkout)
	if err != nil {
		return nil, fmt.Errorf("open checkout root for staging isolation: %w", err)
	}
	defer syscall.Close(checkoutFD)
	homeFD, homePath, err := openTrustedNativeHome(home)
	if err != nil {
		return nil, fmt.Errorf("open user home: %w", err)
	}
	defer syscall.Close(homeFD)
	runsPath := filepath.Join(homePath, ".local", "share", "kiln", "native-n2", "runs")
	if err := checkNativeStageLocation(runsPath, checkoutPath); err != nil {
		return nil, err
	}
	if err := preflightNativeDataPath(homeFD); err != nil {
		return nil, fmt.Errorf("private user data path preflight: %w", err)
	}
	parent := homeFD
	owned := []int{}
	defer func() {
		for _, fd := range owned {
			syscall.Close(fd)
		}
	}()
	for _, item := range nativeDataPathParts {
		fd, e := openOrCreateNativeDir(parent, item.name, 0o700, item.policy)
		if e != nil {
			return nil, fmt.Errorf("prepare private data path: %w", e)
		}
		owned = append(owned, fd)
		parent = fd
	}
	runsFD := parent
	// Pin and identify the trusted runs parent before creating a run name. If
	// this fails there is no new namespace entry to identify or clean up.
	runsParentFD, err := dupNativeCloexec(runsFD)
	if err != nil {
		return nil, fmt.Errorf("pin private runs parent: %w", err)
	}
	runsParent := os.NewFile(uintptr(runsParentFD), runsPath)
	runsIdentity, err := nativeIdentityForFD(runsParentFD)
	if err != nil {
		_ = runsParent.Close()
		return nil, fmt.Errorf("identify private runs parent: %w", err)
	}
	var token [8]byte
	if _, err := rand.Read(token[:]); err != nil {
		_ = runsParent.Close()
		return nil, err
	}
	runID := hex.EncodeToString(token[:])
	if err := syscall.Mkdirat(runsFD, runID, 0o700); err != nil {
		_ = runsParent.Close()
		return nil, fmt.Errorf("create private run directory: %w", err)
	}
	runFD, rootIdentity, err := openVerifiedInitialNativeRunRoot(runsFD, runID)
	if err != nil {
		_ = runsParent.Close()
		return nil, err
	}
	rootFile := os.NewFile(uintptr(runFD), runID)
	rootPath := filepath.Join(runsPath, runID)
	l := &nativeLayout{RunID: runID, RootPath: rootPath, RunsPath: runsPath, root: rootFile, runsParent: runsParent, dirs: map[string]*os.File{}, rootIdentity: rootIdentity, runsIdentity: runsIdentity, dirIdentities: map[string]nativeFileIdentity{}}
	childPath := map[string]*string{
		"runner": &l.RunnerPath, "tools": &l.ToolsPath, "control": &l.ControlPath,
		"build": &l.BuildPath, "test": &l.TestPath, "home": &l.HomePath, "tmp": &l.TmpPath,
	}
	for _, child := range nativeLayoutChildren {
		*childPath[child.key] = filepath.Join(rootPath, child.name)
		if err := syscall.Mkdirat(runFD, child.name, 0o700); err != nil {
			return nil, cleanupNativeLayoutError(l, err)
		}
		fd, err := syscall.Openat(runFD, child.name, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
		if err != nil {
			return nil, cleanupNativeLayoutError(l, err)
		}
		f := os.NewFile(uintptr(fd), child.name)
		l.dirs[child.key] = f
		identity, err := nativeIdentityForFD(fd)
		if err != nil {
			return nil, cleanupNativeLayoutError(l, err)
		}
		l.dirIdentities[child.key] = identity
		if err := verifyPrivateDirectory(fd); err != nil {
			return nil, cleanupNativeLayoutError(l, err)
		}
	}
	return l, nil
}

func unlinkNativeAt(parent int, name string, flags uintptr) error {
	namePtr, err := syscall.BytePtrFromString(name)
	if err != nil {
		return err
	}
	_, _, errno := syscall.Syscall(syscall.SYS_UNLINKAT, uintptr(parent), uintptr(unsafe.Pointer(namePtr)), flags)
	runtime.KeepAlive(namePtr)
	if errno != 0 {
		return errno
	}
	return nil
}

func removeNativeTreeContents(dirfd int) error {
	dup, err := dupNativeCloexec(dirfd)
	if err != nil {
		return err
	}
	dir := os.NewFile(uintptr(dup), "native-staging-cleanup")
	for {
		names, readErr := dir.Readdirnames(128)
		for _, name := range names {
			if name == "." || name == ".." {
				continue
			}
			child, openErr := syscall.Openat(dirfd, name, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0)
			if openErr == nil {
				removeErr := removeNativeTreeContents(child)
				childCloseErr := syscall.Close(child)
				if removeErr != nil {
					_ = dir.Close()
					return fmt.Errorf("remove staged directory %q: %w", name, removeErr)
				}
				if childCloseErr != nil {
					_ = dir.Close()
					return childCloseErr
				}
				if err := unlinkNativeAt(dirfd, name, atRemovedir); err != nil {
					_ = dir.Close()
					return fmt.Errorf("unlink staged directory %q: %w", name, err)
				}
				continue
			}
			if openErr == syscall.ENOENT {
				continue
			}
			if openErr != syscall.ENOTDIR && openErr != syscall.ELOOP {
				_ = dir.Close()
				return fmt.Errorf("inspect staged entry %q: %w", name, openErr)
			}
			if err := unlinkNativeAt(dirfd, name, 0); err != nil && err != syscall.ENOENT {
				_ = dir.Close()
				return fmt.Errorf("unlink staged file %q: %w", name, err)
			}
		}
		if readErr != nil {
			closeErr := dir.Close()
			if readErr != io.EOF {
				return errors.Join(readErr, closeErr)
			}
			return closeErr
		}
	}
}

func nativeLayoutChildKey(name string) (string, bool) {
	for _, child := range nativeLayoutChildren {
		if child.name == name {
			return child.key, true
		}
	}
	return "", false
}

func preflightNativeLayoutChildren(l *nativeLayout) error {
	fd, err := syscall.Openat(int(l.root.Fd()), ".", syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return fmt.Errorf("open fresh run-root directory description: %w", err)
	}
	dir := os.NewFile(uintptr(fd), "native-run-preflight")
	seen := make(map[string]bool, len(nativeLayoutChildren))
	for {
		names, readErr := dir.Readdirnames(128)
		for _, name := range names {
			key, known := nativeLayoutChildKey(name)
			if !known {
				_ = dir.Close()
				return fmt.Errorf("run root contains unowned top-level entry %q", name)
			}
			held, ok := l.dirs[key]
			if !ok {
				_ = dir.Close()
				return fmt.Errorf("run root entry %q has no held directory", name)
			}
			if seen[key] {
				_ = dir.Close()
				return fmt.Errorf("run root entry %q was listed more than once", name)
			}
			heldID, err := nativeIdentityForFD(int(held.Fd()))
			if err != nil {
				_ = dir.Close()
				return fmt.Errorf("held %s directory identity: %w", key, err)
			}
			if heldID != l.dirIdentities[key] {
				_ = dir.Close()
				return fmt.Errorf("held %s directory identity changed", key)
			}
			namedFD, err := syscall.Openat(int(l.root.Fd()), name, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0)
			if err != nil {
				_ = dir.Close()
				return fmt.Errorf("open named %s directory: %w", key, err)
			}
			namedID, statErr := nativeIdentityForFD(namedFD)
			closeErr := syscall.Close(namedFD)
			if statErr != nil || closeErr != nil {
				_ = dir.Close()
				return errors.Join(statErr, closeErr)
			}
			if namedID != l.dirIdentities[key] || namedID != heldID {
				_ = dir.Close()
				return fmt.Errorf("named %s directory no longer identifies its held subtree", key)
			}
			seen[key] = true
		}
		if readErr != nil {
			closeErr := dir.Close()
			if readErr != io.EOF {
				return errors.Join(readErr, closeErr)
			}
			if closeErr != nil {
				return closeErr
			}
			break
		}
	}
	for _, child := range nativeLayoutChildren {
		if _, held := l.dirs[child.key]; held && !seen[child.key] {
			return fmt.Errorf("held %s subtree is missing from the run root", child.key)
		}
	}
	return nil
}

func verifyNativeRunRootName(l *nativeLayout) error {
	heldID, err := nativeIdentityForFD(int(l.root.Fd()))
	if err != nil {
		return fmt.Errorf("held run-root identity: %w", err)
	}
	if heldID != l.rootIdentity {
		return errors.New("held run-root identity changed")
	}
	fd, err := syscall.Openat(int(l.runsParent.Fd()), l.RunID, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0)
	if err != nil {
		return fmt.Errorf("open run-root name before removal: %w", err)
	}
	namedID, statErr := nativeIdentityForFD(fd)
	closeErr := syscall.Close(fd)
	if statErr != nil || closeErr != nil {
		return errors.Join(statErr, closeErr)
	}
	if namedID != l.rootIdentity {
		return errors.New("run-root name no longer identifies the held root")
	}
	return nil
}

func verifyNativeLayoutChildName(l *nativeLayout, child struct{ key, name string }) error {
	held, ok := l.dirs[child.key]
	if !ok {
		return fmt.Errorf("held %s directory is unavailable before removal", child.key)
	}
	heldID, err := nativeIdentityForFD(int(held.Fd()))
	if err != nil {
		return err
	}
	if heldID != l.dirIdentities[child.key] {
		return fmt.Errorf("held %s identity changed before removal", child.key)
	}
	fd, err := syscall.Openat(int(l.root.Fd()), child.name, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0)
	if err != nil {
		return err
	}
	namedID, statErr := nativeIdentityForFD(fd)
	closeErr := syscall.Close(fd)
	if statErr != nil || closeErr != nil {
		return errors.Join(statErr, closeErr)
	}
	if namedID != l.dirIdentities[child.key] || namedID != heldID {
		return fmt.Errorf("%s name no longer identifies held subtree", child.key)
	}
	return nil
}

func cleanupNativeLayout(l *nativeLayout) error {
	if l == nil || l.root == nil || l.runsParent == nil {
		return errors.New("private run handles are unavailable")
	}
	if err := l.VerifyPathIdentities(); err != nil {
		closeErr := l.CloseDescriptors()
		if closeErr != nil {
			return errors.Join(fmt.Errorf("run %s identity check before cleanup: %w", l.RunID, err), closeErr)
		}
		return fmt.Errorf("run %s identity check before cleanup: %w", l.RunID, err)
	}
	if err := preflightNativeLayoutChildren(l); err != nil {
		closeErr := l.CloseDescriptors()
		return errors.Join(fmt.Errorf("run %s top-level ownership preflight: %w", l.RunID, err), closeErr)
	}
	var held syscall.Stat_t
	if err := syscall.Fstat(int(l.root.Fd()), &held); err != nil {
		return err
	}
	namedFD, err := syscall.Openat(int(l.runsParent.Fd()), l.RunID, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		_ = l.CloseDescriptors()
		return fmt.Errorf("verify run %s pathname before cleanup: %w", l.RunID, err)
	}
	var named syscall.Stat_t
	statErr := syscall.Fstat(namedFD, &named)
	closeErr := syscall.Close(namedFD)
	if statErr != nil || closeErr != nil {
		_ = l.CloseDescriptors()
		if statErr != nil {
			return fmt.Errorf("stat run %s cleanup name: %w", l.RunID, statErr)
		}
		return closeErr
	}
	if named.Dev != held.Dev || named.Ino != held.Ino || named.Mode&syscall.S_IFMT != syscall.S_IFDIR {
		_ = l.CloseDescriptors()
		return fmt.Errorf("run %s name no longer identifies the owned directory", l.RunID)
	}
	for _, child := range nativeLayoutChildren {
		file, ok := l.dirs[child.key]
		if !ok {
			continue
		}
		if err := removeNativeTreeContents(int(file.Fd())); err != nil {
			closeErr := l.CloseDescriptors()
			return errors.Join(fmt.Errorf("clean run %s %s subtree: %w", l.RunID, child.key, err), closeErr)
		}
	}
	for _, child := range nativeLayoutChildren {
		file, ok := l.dirs[child.key]
		if !ok {
			continue
		}
		if err := verifyNativeLayoutChildName(l, child); err != nil {
			closeErr := l.CloseDescriptors()
			return errors.Join(fmt.Errorf("run %s child identity before removal: %w", l.RunID, err), closeErr)
		}
		if err := unlinkNativeAt(int(l.root.Fd()), child.name, atRemovedir); err != nil {
			closeErr := l.CloseDescriptors()
			return errors.Join(fmt.Errorf("remove run %s child directory %s: %w", l.RunID, child.key, err), closeErr)
		}
		if err := file.Close(); err != nil {
			closeErr := l.CloseDescriptors()
			return errors.Join(fmt.Errorf("close removed run %s directory %s: %w", l.RunID, child.key, err), closeErr)
		}
		delete(l.dirs, child.key)
	}
	if err := verifyNativeRunRootName(l); err != nil {
		closeErr := l.CloseDescriptors()
		return errors.Join(fmt.Errorf("run %s identity before final removal: %w", l.RunID, err), closeErr)
	}
	if err := unlinkNativeAt(int(l.runsParent.Fd()), l.RunID, atRemovedir); err != nil {
		closeErr := l.CloseDescriptors()
		if closeErr != nil {
			return errors.Join(fmt.Errorf("remove run %s directory: %w", l.RunID, err), closeErr)
		}
		return fmt.Errorf("remove run %s directory: %w", l.RunID, err)
	}
	return l.CloseDescriptors()
}

func cleanupNativeLayoutError(l *nativeLayout, cause error) error {
	cleanupErr := cleanupNativeLayout(l)
	if cleanupErr != nil {
		joined := fmt.Errorf("run %s setup failed: %v; cleanup failed: %w", l.RunID, cause, cleanupErr)
		return &nativeLayoutCleanupFailure{RunID: l.RunID, Cause: joined}
	}
	return fmt.Errorf("run %s setup failed: %w", l.RunID, cause)
}

func nativeLayoutPreparationFailure(err error) error {
	var cleanupFailure *nativeLayoutCleanupFailure
	if errors.As(err, &cleanupFailure) {
		return nativeBuildFail("CLEANUP", "", 0, cleanupFailure.RunID, err)
	}
	return nativeBuildFail("ADMISSION", "", 0, "", err)
}

func openCanonicalNativeRoot(name string) (string, int, error) {
	if name == "" {
		return "", -1, errors.New("checkout root is empty")
	}
	for _, part := range strings.Split(name, string(filepath.Separator)) {
		if part == ".." {
			return "", -1, errors.New("checkout root contains parent traversal")
		}
	}
	abs, err := filepath.Abs(name)
	if err != nil {
		return "", -1, err
	}
	fd, canonical, err := openNativeDirectoryPath(abs)
	if err != nil {
		return "", -1, err
	}
	return canonical, fd, nil
}

func openNativeDirectoryPath(name string) (int, string, error) {
	if !filepath.IsAbs(name) {
		return -1, "", errors.New("directory path is not absolute")
	}
	for _, part := range strings.Split(name, string(filepath.Separator)) {
		if part == ".." {
			return -1, "", errors.New("directory path contains parent traversal")
		}
	}
	clean := filepath.Clean(name)
	fd, err := syscall.Open(string(filepath.Separator), syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC, 0)
	if err != nil {
		return -1, "", err
	}
	parts := strings.Split(strings.TrimPrefix(clean, string(filepath.Separator)), string(filepath.Separator))
	for _, part := range parts {
		if part == "" || part == "." {
			continue
		}
		next, e := syscall.Openat(fd, part, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
		if e != nil {
			syscall.Close(fd)
			return -1, "", e
		}
		syscall.Close(fd)
		fd = next
	}
	return fd, clean, nil
}

func nativeIdentityForFD(fd int) (nativeFileIdentity, error) {
	var st syscall.Stat_t
	if err := syscall.Fstat(fd, &st); err != nil {
		return nativeFileIdentity{}, err
	}
	if st.Mode&syscall.S_IFMT != syscall.S_IFDIR && st.Mode&syscall.S_IFMT != syscall.S_IFREG {
		return nativeFileIdentity{}, errors.New("held path has unsupported file type")
	}
	return nativeFileIdentity{Dev: uint64(st.Dev), Ino: st.Ino}, nil
}

func compareNativeDirectoryPath(path string, expected nativeFileIdentity) error {
	fd, canonical, err := openNativeDirectoryPath(path)
	if err != nil {
		return err
	}
	defer syscall.Close(fd)
	if canonical != path {
		return errors.New("directory path is not canonical")
	}
	got, err := nativeIdentityForFD(fd)
	if err != nil {
		return err
	}
	if got != expected {
		return errors.New("directory path no longer identifies its held inode")
	}
	return nil
}

// VerifyPathIdentities lets the future supervisor recheck pathname identities
// immediately before any path-based re-exec or mount. It launches nothing.
func (l *nativeLayout) VerifyPathIdentities() error {
	if l.root == nil || l.runsParent == nil {
		return errors.New("private run directory handles are closed")
	}
	rootID, err := nativeIdentityForFD(int(l.root.Fd()))
	if err != nil {
		return err
	}
	if rootID != l.rootIdentity {
		return errors.New("held run root identity changed")
	}
	runsID, err := nativeIdentityForFD(int(l.runsParent.Fd()))
	if err != nil {
		return err
	}
	if runsID != l.runsIdentity {
		return errors.New("held runs directory identity changed")
	}
	if err := compareNativeDirectoryPath(l.RunsPath, l.runsIdentity); err != nil {
		return fmt.Errorf("runs pathname identity: %w", err)
	}
	if err := compareNativeDirectoryPath(l.RootPath, l.rootIdentity); err != nil {
		return fmt.Errorf("run pathname identity: %w", err)
	}
	namedFD, err := syscall.Openat(int(l.runsParent.Fd()), l.RunID, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return fmt.Errorf("open run entry: %w", err)
	}
	namedID, statErr := nativeIdentityForFD(namedFD)
	closeErr := syscall.Close(namedFD)
	if statErr != nil {
		return statErr
	}
	if closeErr != nil {
		return closeErr
	}
	if namedID != l.rootIdentity {
		return errors.New("run entry no longer identifies held root")
	}
	paths := map[string]string{"runner": l.RunnerPath, "tools": l.ToolsPath, "control": l.ControlPath, "build": l.BuildPath, "test": l.TestPath, "home": l.HomePath, "tmp": l.TmpPath}
	for key, name := range paths {
		if name == "" {
			continue
		}
		if _, ok := l.dirs[key]; ok {
			continue
		}
		if _, err := os.Lstat(name); err == nil {
			return fmt.Errorf("%s pathname exists without a held directory", key)
		} else if !errors.Is(err, os.ErrNotExist) {
			return fmt.Errorf("inspect unheld %s pathname: %w", key, err)
		}
	}
	for key, held := range l.dirs {
		fdID, err := nativeIdentityForFD(int(held.Fd()))
		if err != nil {
			return fmt.Errorf("held %s directory: %w", key, err)
		}
		if fdID != l.dirIdentities[key] {
			return fmt.Errorf("held %s directory identity changed", key)
		}
		if err := compareNativeDirectoryPath(paths[key], l.dirIdentities[key]); err != nil {
			return fmt.Errorf("%s pathname identity: %w", key, err)
		}
	}
	return nil
}

func openOrCreateNativeDir(parent int, name string, mode uint32, policy nativeDirTrust) (int, error) {
	err := syscall.Mkdirat(parent, name, mode)
	if err != nil && err != syscall.EEXIST {
		return -1, err
	}
	fd, err := syscall.Openat(parent, name, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return -1, err
	}
	if err := verifyNativeOwnerDir(fd, policy); err != nil {
		syscall.Close(fd)
		return -1, err
	}
	return fd, nil
}

// openVerifiedInitialNativeRunRoot is the setup-completion cut point after
// mkdirat. A failed open, ownership check, or identity read leaves the name in
// place: without a held positive identity it is not safe to remove by name.
func openVerifiedInitialNativeRunRoot(runsFD int, runID string) (int, nativeFileIdentity, error) {
	runFD, err := syscall.Openat(runsFD, runID, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return -1, nativeFileIdentity{}, &nativeLayoutCleanupFailure{RunID: runID, Cause: fmt.Errorf("run %s initial ownership is unknown; preserving residue: %w", runID, err)}
	}
	if err := verifyNativeOwnerDir(runFD, nativeDirPrivate); err != nil {
		_ = syscall.Close(runFD)
		return -1, nativeFileIdentity{}, &nativeLayoutCleanupFailure{RunID: runID, Cause: fmt.Errorf("run %s initial ownership is unknown; preserving residue: %w", runID, err)}
	}
	identity, err := nativeIdentityForFD(runFD)
	if err != nil {
		_ = syscall.Close(runFD)
		return -1, nativeFileIdentity{}, &nativeLayoutCleanupFailure{RunID: runID, Cause: fmt.Errorf("run %s initial ownership is unknown; preserving residue: %w", runID, err)}
	}
	return runFD, identity, nil
}

func verifyNativeOwnerDir(fd int, policy nativeDirTrust) error {
	var st syscall.Stat_t
	if err := syscall.Fstat(fd, &st); err != nil {
		return err
	}
	uid := uint32(os.Geteuid())
	ownerOK := st.Uid == uid
	if policy == nativeDirRootOrEUID {
		ownerOK = st.Uid == 0 || st.Uid == uid
	}
	modeOK := st.Mode&0o022 == 0
	if policy == nativeDirPrivate {
		modeOK = st.Mode&0o7777 == 0o700
	}
	if st.Mode&syscall.S_IFMT != syscall.S_IFDIR || !ownerOK || !modeOK {
		return errors.New("private user data directory has unsafe owner or mode")
	}
	return nil
}
func verifyPrivateDirectory(fd int) error { return verifyNativeOwnerDir(fd, nativeDirPrivate) }

func checkNativeStageLocation(stage, checkout string) error {
	if err := validateNativeConfigAbsolutePath(stage); err != nil {
		return fmt.Errorf("private staging path: %w", err)
	}
	if err := validateNativeAbsolutePath(checkout); err != nil {
		return fmt.Errorf("checkout path: %w", err)
	}
	for _, scratch := range []string{"/tmp", "/var/tmp", "/run"} {
		overlap, err := nativePathsOverlap(stage, scratch)
		if err != nil {
			return err
		}
		if overlap {
			return fmt.Errorf("private staging location overlaps %s", scratch)
		}
	}
	overlap, err := nativePathsOverlap(stage, checkout)
	if err != nil {
		return err
	}
	if overlap {
		return errors.New("private staging location overlaps checkout")
	}
	return nil
}

func validateNativeAbsolutePath(name string) error {
	if !filepath.IsAbs(name) || filepath.Clean(name) != name || !utf8.ValidString(name) {
		return errors.New("path must be absolute and clean")
	}
	for _, r := range name {
		if unicode.IsControl(r) {
			return errors.New("path contains a control character")
		}
	}
	return nil
}

func validateNativeConfigAbsolutePath(name string) error {
	if err := validateNativeAbsolutePath(name); err != nil {
		return err
	}
	if strings.ContainsAny(name, ":,") {
		return errors.New("path contains a configuration separator")
	}
	return nil
}

func nativePathsOverlap(a, b string) (bool, error) {
	aUnderB, err := nativeWithin(a, b)
	if err != nil || aUnderB {
		return aUnderB, err
	}
	return nativeWithin(b, a)
}
func nativeWithin(child, parent string) (bool, error) {
	if err := validateNativeAbsolutePath(child); err != nil {
		return false, err
	}
	if err := validateNativeAbsolutePath(parent); err != nil {
		return false, err
	}
	rel, err := filepath.Rel(parent, child)
	if err != nil {
		return false, err
	}
	return rel == "." || (rel != ".." && !strings.HasPrefix(rel, ".."+string(filepath.Separator))), nil
}

func validateNativeRunPlan(plan NativePlan) error {
	if err := validateNativeExecutionPackage(plan.Package); err != nil {
		return err
	}
	if len(plan.Target) > 256 || !validIdentifier(plan.Target) {
		return errors.New("target identifier is invalid or too long")
	}
	if len(plan.Tools) > maxNativeCallerTools {
		return fmt.Errorf("too many tools (maximum %d)", maxNativeCallerTools)
	}
	declared := map[string]bool{}
	for _, name := range plan.Tools {
		if len(name) > 64 || !nativeToolNamePattern.MatchString(name) {
			return fmt.Errorf("tool name %q is not executable by N2", name)
		}
		if declared[name] {
			return fmt.Errorf("duplicate declared tool %q", name)
		}
		declared[name] = true
	}
	phaseSteps := map[string]int{}
	stepCount := 0
	for _, phase := range plan.Phases {
		if phase.Name != "build" && phase.Name != "test" {
			return fmt.Errorf("phase %q is not supported by N2", phase.Name)
		}
		if _, exists := phaseSteps[phase.Name]; exists {
			return fmt.Errorf("duplicate %s phase", phase.Name)
		}
		phaseSteps[phase.Name] = len(phase.Steps)
		for _, step := range phase.Steps {
			stepCount++
			if step.Kind != "tool" && step.Kind != "builtin" {
				return fmt.Errorf("step kind %q is unsupported", step.Kind)
			}
			if step.Kind == "tool" && !declared[step.Name] {
				return fmt.Errorf("undeclared tool %q", step.Name)
			}
			if step.Kind == "builtin" && step.Name != "copy" && step.Name != "mkdir" && step.Name != "remove" && step.Name != "write" {
				return fmt.Errorf("builtin %q is unsupported", step.Name)
			}
			for _, arg := range step.Argv {
				if !nativePlanText(arg) {
					return errors.New("step argument is not valid UTF-8 text or contains NUL")
				}
			}
		}
	}
	if _, ok := phaseSteps["build"]; !ok {
		return errors.New("build phase is missing")
	}
	if phaseSteps["test"] == 0 {
		return errors.New("N2 requires a nonempty test phase")
	}
	if stepCount > maxNativePlanSteps {
		return fmt.Errorf("plan exceeds %d total steps", maxNativePlanSteps)
	}
	if len(plan.Outputs) > maxNativeDeclaredOutputs {
		return fmt.Errorf("plan exceeds %d declared outputs", maxNativeDeclaredOutputs)
	}
	inputs := map[string]bool{}
	for _, name := range plan.Inputs {
		if err := validateNativeWorkspacePath(name); err != nil {
			return fmt.Errorf("input path: %w", err)
		}
		inputs[name] = true
	}
	for _, phase := range plan.Phases {
		if phase.Name == "test" {
			for _, name := range phase.Inputs {
				if err := validateNativeWorkspacePath(name); err != nil {
					return fmt.Errorf("test input path: %w", err)
				}
				inputs[name] = true
			}
		}
	}
	outputs := map[string]bool{}
	for _, out := range plan.Outputs {
		if len(out) > maxNativeOutputPathBytes || !utf8.ValidString(out) {
			return fmt.Errorf("output path exceeds %d UTF-8 bytes or is invalid", maxNativeOutputPathBytes)
		}
		if err := validateNativeWorkspacePath(out); err != nil {
			return fmt.Errorf("output path: %w", err)
		}
		if outputs[out] {
			return fmt.Errorf("duplicate output %q", out)
		}
		outputs[out] = true
		for in := range inputs {
			if nativePathCollision(out, in) {
				return fmt.Errorf("input/output path collision: %q and %q", in, out)
			}
		}
	}
	outs := make([]string, 0, len(outputs))
	for out := range outputs {
		outs = append(outs, out)
	}
	sort.Strings(outs)
	for i, out := range outs {
		for _, other := range outs[i+1:] {
			if nativePathCollision(out, other) {
				return fmt.Errorf("output path collision: %q and %q", out, other)
			}
		}
	}
	return nil
}

func nativePlanText(s string) bool { return utf8.ValidString(s) && !strings.ContainsRune(s, 0) }
func nativePathCollision(a, b string) bool {
	return a == b || strings.HasPrefix(a, b+"/") || strings.HasPrefix(b, a+"/")
}

func parseNativeToolPins(raw []string, declared []string) ([]nativeToolPin, error) {
	if len(raw) > maxNativeCallerTools {
		return nil, fmt.Errorf("too many --tool pins (maximum %d)", maxNativeCallerTools)
	}
	want := map[string]bool{}
	for _, name := range declared {
		want[name] = true
	}
	seen := map[string]bool{}
	pins := make([]nativeToolPin, 0, len(raw))
	for _, value := range raw {
		eq := strings.IndexByte(value, '=')
		if eq <= 0 {
			return nil, errors.New("malformed --tool pin")
		}
		name, tail := value[:eq], value[eq+1:]
		at := strings.IndexByte(tail, '@')
		if at != 64 {
			return nil, fmt.Errorf("pin %q must use NAME=SHA256@ABSFILE", name)
		}
		digest, file := tail[:at], tail[at+1:]
		if !nativeToolNamePattern.MatchString(name) || len(name) > 64 {
			return nil, fmt.Errorf("invalid tool name %q", name)
		}
		if !nativeLowerSHA256(digest) {
			return nil, fmt.Errorf("tool %q has malformed lowercase SHA-256", name)
		}
		if !want[name] {
			return nil, fmt.Errorf("extra tool pin %q", name)
		}
		if seen[name] {
			return nil, fmt.Errorf("duplicate tool pin %q", name)
		}
		if !filepath.IsAbs(file) || !utf8.ValidString(file) {
			return nil, fmt.Errorf("tool %q path must be absolute UTF-8", name)
		}
		for _, r := range file {
			if unicode.IsControl(r) {
				return nil, fmt.Errorf("tool %q path contains a control character", name)
			}
		}
		seen[name] = true
		pins = append(pins, nativeToolPin{Name: name, SHA256: digest, Path: file})
	}
	for _, name := range declared {
		if !seen[name] {
			return nil, fmt.Errorf("missing tool pin %q", name)
		}
	}
	sort.Slice(pins, func(i, j int) bool { return pins[i].Name < pins[j].Name })
	return pins, nil
}

func nativeLowerSHA256(s string) bool {
	if len(s) != 64 {
		return false
	}
	for _, c := range s {
		if !((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f')) {
			return false
		}
	}
	return true
}

func nativeReceiptFromPlan(plan NativePlan, toolRows []nativeReceiptTool, outputRows []nativeReceiptOutput) nativeReceipt {
	build, test := 0, 0
	for _, phase := range plan.Phases {
		if phase.Name == "build" {
			build = len(phase.Steps)
		}
		if phase.Name == "test" {
			test = len(phase.Steps)
		}
	}
	tools := append(make([]nativeReceiptTool, 0, len(toolRows)), toolRows...)
	outputs := append(make([]nativeReceiptOutput, 0, len(outputRows)), outputRows...)
	sort.Slice(tools, func(i, j int) bool { return tools[i].Name < tools[j].Name })
	sort.Slice(outputs, func(i, j int) bool { return outputs[i].Path < outputs[j].Path })
	return nativeReceipt{Schema: "kiln.native-run.v1", Package: plan.Package, Target: plan.Target, BuildSteps: build, TestSteps: test, Tools: tools, Outputs: outputs}
}

func encodeNativeReceipt(r nativeReceipt) ([]byte, error) {
	var out bytes.Buffer
	enc := json.NewEncoder(&out)
	enc.SetEscapeHTML(false)
	if err := enc.Encode(r); err != nil {
		return nil, err
	}
	return out.Bytes(), nil
}

func nativeReceiptWorstCase(plan NativePlan) ([]byte, error) {
	tools := make([]nativeReceiptTool, 0, len(plan.Tools))
	for _, name := range plan.Tools {
		tools = append(tools, nativeReceiptTool{Name: name, SHA256: strings.Repeat("0", 64)})
	}
	outputs := make([]nativeReceiptOutput, 0, len(plan.Outputs))
	for _, name := range plan.Outputs {
		outputs = append(outputs, nativeReceiptOutput{Path: name, Size: maxNativeOutputBytes, SHA256: strings.Repeat("0", 64)})
	}
	return encodeNativeReceipt(nativeReceiptFromPlan(plan, tools, outputs))
}

func checkNativeReceiptBudget(plan NativePlan, limit int) error {
	b, err := nativeReceiptWorstCase(plan)
	if err != nil {
		return err
	}
	if len(b) > limit {
		return fmt.Errorf("worst-case receipt exceeds %d bytes", limit)
	}
	return nil
}

func stageCurrentNativeExecutable(l *nativeLayout) (string, string, int64, nativeFileIdentity, error) {
	// /proc/self/exe is intentionally followed: it is the kernel magic link to
	// this running image, not an ordinary symlink path.
	f, err := os.Open("/proc/self/exe")
	if err != nil {
		return "", "", 0, nativeFileIdentity{}, fmt.Errorf("open running executable image: %w", err)
	}
	data, err := readNativeHandle(f, maxNativeExecutableBytes)
	closeErr := f.Close()
	if err != nil {
		return "", "", 0, nativeFileIdentity{}, err
	}
	if closeErr != nil {
		return "", "", 0, nativeFileIdentity{}, closeErr
	}
	if err := checkNativeStaticELF(data); err != nil {
		return "", "", 0, nativeFileIdentity{}, fmt.Errorf("running executable profile: %w", err)
	}
	digest := nativeDigest(data)
	staged, identity, err := stageNativeExecutable(l.dir("runner"), l.RunnerPath, "kiln", data, digest, maxNativeExecutableBytes)
	if err != nil {
		return "", "", 0, nativeFileIdentity{}, err
	}
	return staged, digest, int64(len(data)), identity, nil
}

func readNativeHandle(f *os.File, max int64) ([]byte, error) {
	var before syscall.Stat_t
	if err := syscall.Fstat(int(f.Fd()), &before); err != nil {
		return nil, err
	}
	if before.Mode&syscall.S_IFMT != syscall.S_IFREG {
		return nil, errors.New("executable source is not a regular file")
	}
	if before.Size > max {
		return nil, fmt.Errorf("executable exceeds %d bytes", max)
	}
	b, err := io.ReadAll(io.LimitReader(f, max+1))
	if err != nil {
		return nil, err
	}
	if int64(len(b)) > max {
		return nil, fmt.Errorf("executable exceeds %d bytes", max)
	}
	var after syscall.Stat_t
	if err := syscall.Fstat(int(f.Fd()), &after); err != nil {
		return nil, err
	}
	if before.Dev != after.Dev || before.Ino != after.Ino || before.Size != after.Size || before.Mtim != after.Mtim || before.Ctim != after.Ctim {
		return nil, errors.New("executable changed while being read")
	}
	return b, nil
}

func checkNativeStaticELF(data []byte) error {
	if uint64(len(data)) < nativeELF64HeaderSize || !bytes.Equal(data[:4], []byte{0x7f, 'E', 'L', 'F'}) {
		return errors.New("executable is not a complete ELF64 header")
	}
	if data[4] != 2 || data[5] != 1 || data[6] != 1 {
		return errors.New("ELF must be current-version little-endian ELF64")
	}
	if data[7] != 0 && data[7] != 3 {
		return errors.New("ELF ABI must be System V or Linux")
	}
	if binary.LittleEndian.Uint16(data[16:18]) != 2 || binary.LittleEndian.Uint16(data[18:20]) != 62 {
		return errors.New("executable must be ELF64 ET_EXEC for EM_X86_64")
	}
	if binary.LittleEndian.Uint32(data[20:24]) != 1 || binary.LittleEndian.Uint16(data[52:54]) != uint16(nativeELF64HeaderSize) {
		return errors.New("ELF header version or size is invalid")
	}
	phoff := binary.LittleEndian.Uint64(data[32:40])
	phentsize := uint64(binary.LittleEndian.Uint16(data[54:56]))
	phnum := uint64(binary.LittleEndian.Uint16(data[56:58]))
	if phnum == 0 || phnum == 0xffff || phentsize != nativeELF64ProgramHeaderSize {
		return errors.New("ELF requires a nonempty ordinary program-header table")
	}
	tableBytes := phnum * nativeELF64ProgramHeaderSize
	if tableBytes/nativeELF64ProgramHeaderSize != phnum || tableBytes > maxNativeProgramTableBytes {
		return errors.New("ELF program-header table exceeds 64 KiB")
	}
	fileSize := uint64(len(data))
	if phoff < nativeELF64HeaderSize || phoff > fileSize || tableBytes > fileSize-phoff {
		return errors.New("ELF program-header table is outside the staged bytes")
	}
	entry := binary.LittleEndian.Uint64(data[24:32])
	type loadRange struct {
		start, end, mapStart, mapEnd, fileStart, fileEnd uint64
		flags                                            uint32
	}
	var loads []loadRange
	entryIsExecutableFileBacked := false
	for index := uint64(0); index < phnum; index++ {
		off := phoff + index*nativeELF64ProgramHeaderSize
		h := data[int(off):int(off+nativeELF64ProgramHeaderSize)]
		kind := binary.LittleEndian.Uint32(h[0:4])
		flags := binary.LittleEndian.Uint32(h[4:8])
		pOffset := binary.LittleEndian.Uint64(h[8:16])
		vaddr := binary.LittleEndian.Uint64(h[16:24])
		fileBytes := binary.LittleEndian.Uint64(h[32:40])
		memoryBytes := binary.LittleEndian.Uint64(h[40:48])
		align := binary.LittleEndian.Uint64(h[48:56])
		switch kind {
		case 2:
			return errors.New("PT_DYNAMIC is not allowed")
		case 3:
			return errors.New("PT_INTERP is not allowed")
		case 1:
			if fileBytes > memoryBytes {
				return errors.New("PT_LOAD file size exceeds memory size")
			}
			if pOffset > fileSize || fileBytes > fileSize-pOffset {
				return errors.New("PT_LOAD file range is outside staged bytes")
			}
			if fileBytes != 0 && pOffset&(nativeELFPageSize-1) != vaddr&(nativeELFPageSize-1) {
				return errors.New("PT_LOAD file offset and virtual address are not page-congruent")
			}
			if vaddr > ^uint64(0)-memoryBytes {
				return errors.New("PT_LOAD virtual range overflows")
			}
			if align > 1 {
				if align&(align-1) != 0 || pOffset%align != vaddr%align {
					return errors.New("PT_LOAD alignment is invalid")
				}
			}
			end := vaddr + memoryBytes
			if memoryBytes != 0 {
				if end > ^uint64(0)-(nativeELFPageSize-1) {
					return errors.New("PT_LOAD page-rounded range overflows")
				}
				mapStart := vaddr &^ (nativeELFPageSize - 1)
				mapEnd := (end + nativeELFPageSize - 1) &^ (nativeELFPageSize - 1)
				for _, previous := range loads {
					if mapStart < previous.mapEnd && previous.mapStart < mapEnd {
						return errors.New("PT_LOAD page mappings overlap ambiguously")
					}
				}
				loads = append(loads, loadRange{start: vaddr, end: end, mapStart: mapStart, mapEnd: mapEnd, fileStart: pOffset, fileEnd: pOffset + fileBytes, flags: flags})
			}
			if flags&1 != 0 && entry >= vaddr && entry-vaddr < fileBytes {
				entryIsExecutableFileBacked = true
			}
		}
	}
	if len(loads) == 0 || !entryIsExecutableFileBacked {
		return errors.New("ELF entry is not in an executable file-backed PT_LOAD")
	}
	return nil
}

func stageNativeExecutable(dir *os.File, dirPath, name string, data []byte, expected string, max int64) (string, nativeFileIdentity, error) {
	if int64(len(data)) > max {
		return "", nativeFileIdentity{}, fmt.Errorf("executable exceeds %d bytes", max)
	}
	fd, err := syscall.Openat(int(dir.Fd()), name, syscall.O_WRONLY|syscall.O_CREAT|syscall.O_EXCL|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0o700)
	if err != nil {
		return "", nativeFileIdentity{}, err
	}
	f := os.NewFile(uintptr(fd), name)
	n, writeErr := f.Write(data)
	if writeErr == nil && n != len(data) {
		writeErr = io.ErrShortWrite
	}
	if writeErr == nil {
		writeErr = f.Sync()
	}
	if writeErr == nil {
		writeErr = f.Chmod(0o500)
	}
	closeErr := f.Close()
	if writeErr != nil {
		return "", nativeFileIdentity{}, writeErr
	}
	if closeErr != nil {
		return "", nativeFileIdentity{}, closeErr
	}
	rfd, err := syscall.Openat(int(dir.Fd()), name, syscall.O_RDONLY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0)
	if err != nil {
		return "", nativeFileIdentity{}, err
	}
	r := os.NewFile(uintptr(rfd), name)
	readback, err := readNativeHandle(r, max)
	identity, identityErr := nativeIdentityForFD(int(r.Fd()))
	var stagedStat syscall.Stat_t
	statErr := syscall.Fstat(int(r.Fd()), &stagedStat)
	closeErr = r.Close()
	if err != nil {
		return "", nativeFileIdentity{}, err
	}
	if identityErr != nil {
		return "", nativeFileIdentity{}, identityErr
	}
	if statErr != nil {
		return "", nativeFileIdentity{}, statErr
	}
	if closeErr != nil {
		return "", nativeFileIdentity{}, closeErr
	}
	if stagedStat.Uid != uint32(os.Geteuid()) || stagedStat.Mode&0o7777 != 0o500 {
		return "", nativeFileIdentity{}, errors.New("staged executable owner or mode changed")
	}
	if int64(len(readback)) != int64(len(data)) || nativeDigest(readback) != expected {
		return "", nativeFileIdentity{}, errors.New("staged executable digest does not match source bytes")
	}
	if err := checkNativeStaticELF(readback); err != nil {
		return "", nativeFileIdentity{}, fmt.Errorf("staged executable profile: %w", err)
	}
	full := filepath.Join(dirPath, name)
	real, err := filepath.EvalSymlinks(full)
	if err != nil || real != full {
		return "", nativeFileIdentity{}, errors.New("staged executable path is not canonical")
	}
	return full, identity, nil
}

func stageNativeExecutables(l *nativeLayout, raw []string, plan NativePlan) (nativeStagedExecutables, error) {
	// Admit the maximum receipt before opening any caller-supplied tool path.
	if err := checkNativeReceiptBudget(plan, maxNativeReceiptBytes); err != nil {
		return nativeStagedExecutables{}, err
	}
	if len(plan.Tools) > maxNativeCallerTools {
		return nativeStagedExecutables{}, fmt.Errorf("too many tools")
	}
	pins, err := parseNativeToolPins(raw, plan.Tools)
	if err != nil {
		return nativeStagedExecutables{}, err
	}
	runnerPath, runnerHash, runnerSize, runnerIdentity, err := stageCurrentNativeExecutable(l)
	if err != nil {
		return nativeStagedExecutables{}, err
	}
	out := nativeStagedExecutables{RunnerPath: runnerPath, RunnerSHA256: runnerHash, RunnerSize: runnerSize, RunnerIdentity: runnerIdentity}
	tools, total, err := stageNativePinnedTools(l, pins, runnerSize)
	if err != nil {
		return nativeStagedExecutables{}, err
	}
	out.Tools = tools
	out.TotalBytes = total
	return out, nil
}

func stageNativePinnedTools(l *nativeLayout, pins []nativeToolPin, runnerSize int64) ([]nativeStagedTool, int64, error) {
	total := runnerSize
	var tools []nativeStagedTool
	for _, pin := range pins {
		remaining := maxNativeExecutableTotalBytes - total
		limit := maxNativeExecutableBytes
		if remaining < limit {
			limit = remaining
		}
		if limit < 0 {
			return nil, total, errors.New("runner exceeds aggregate executable budget")
		}
		data, err := source.ReadNativeRegular(pin.Path, limit)
		if err != nil {
			return nil, total, fmt.Errorf("tool %q: %w", pin.Name, err)
		}
		if nativeDigest(data) != pin.SHA256 {
			return nil, total, fmt.Errorf("tool %q digest mismatch", pin.Name)
		}
		file, identity, err := stageNativeExecutable(l.dir("tools"), l.ToolsPath, pin.Name, data, pin.SHA256, limit)
		if err != nil {
			return nil, total, fmt.Errorf("stage tool %q: %w", pin.Name, err)
		}
		total += int64(len(data))
		tools = append(tools, nativeStagedTool{Name: pin.Name, SHA256: pin.SHA256, Path: file, Size: int64(len(data)), Identity: identity})
	}
	return tools, total, nil
}

// Verify checks that protected executable paths still name the exact staged
// inode and bytes before any later path-based launch. It does not launch them.
func (e nativeStagedExecutables) Verify(l *nativeLayout) error {
	if l == nil {
		return errors.New("private staging layout is unavailable")
	}
	if err := l.VerifyPathIdentities(); err != nil {
		return err
	}
	if err := verifyNativeStagedExecutable(l.dir("runner"), l.RunnerPath, "kiln", e.RunnerPath, e.RunnerIdentity, e.RunnerSize, e.RunnerSHA256); err != nil {
		return fmt.Errorf("runner: %w", err)
	}
	for _, tool := range e.Tools {
		if err := verifyNativeStagedExecutable(l.dir("tools"), l.ToolsPath, tool.Name, tool.Path, tool.Identity, tool.Size, tool.SHA256); err != nil {
			return fmt.Errorf("tool %q: %w", tool.Name, err)
		}
	}
	return nil
}

func verifyNativeStagedExecutable(dir *os.File, dirPath, name, stagedPath string, expectedIdentity nativeFileIdentity, size int64, digest string) error {
	if dir == nil || filepath.Join(dirPath, name) != stagedPath {
		return errors.New("staged executable path does not match its private directory")
	}
	fd, err := syscall.Openat(int(dir.Fd()), name, syscall.O_RDONLY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0)
	if err != nil {
		return err
	}
	f := os.NewFile(uintptr(fd), name)
	identity, err := nativeIdentityForFD(fd)
	if err != nil {
		f.Close()
		return err
	}
	var st syscall.Stat_t
	if err := syscall.Fstat(fd, &st); err != nil {
		f.Close()
		return err
	}
	if st.Uid != uint32(os.Geteuid()) || st.Mode&0o7777 != 0o500 {
		f.Close()
		return errors.New("staged executable owner or mode changed")
	}
	if identity != expectedIdentity {
		f.Close()
		return errors.New("staged executable inode changed")
	}
	data, err := readNativeHandle(f, maxNativeExecutableBytes)
	closeErr := f.Close()
	if err != nil {
		return err
	}
	if closeErr != nil {
		return closeErr
	}
	if int64(len(data)) != size || nativeDigest(data) != digest {
		return errors.New("staged executable bytes or digest changed")
	}
	if err := checkNativeStaticELF(data); err != nil {
		return fmt.Errorf("staged executable profile changed: %w", err)
	}
	canonical, err := filepath.EvalSymlinks(stagedPath)
	if err != nil || canonical != stagedPath {
		return errors.New("staged executable pathname is not canonical")
	}
	return nil
}

func nativeDigest(data []byte) string { sum := sha256.Sum256(data); return hex.EncodeToString(sum[:]) }

func sealNativeStepConfig(l *nativeLayout, exe nativeStagedExecutables, workspace, phase string, step int) (sandbox.Config, []byte, string, string, error) {
	if (phase != "build" && phase != "test") || step < 0 || step >= maxNativePlanSteps {
		return sandbox.Config{}, nil, "", "", errors.New("invalid phase configuration identity")
	}
	homeName := fmt.Sprintf("%s-%03d", phase, step)
	tmpName := homeName
	homePath, err := createNativeChild(l.dir("home"), l.HomePath, homeName)
	if err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	tmpPath, err := createNativeChild(l.dir("tmp"), l.TmpPath, tmpName)
	if err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	env := []string{"PATH=" + l.ToolsPath, "HOME=" + homePath, "TMPDIR=" + tmpPath, "LC_ALL=C", "SOURCE_DATE_EPOCH=0"}
	cfg := sandbox.Config{RepoRoot: workspace, Home: homePath, Tmpdir: tmpPath, RoRoots: []string{l.ToolsPath}, StateRoots: []string{}, Masks: []string{}, EnvByAction: map[string][]string{".": env}, KilnExe: exe.RunnerPath}
	if err := cfg.Validate(); err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	var buf bytes.Buffer
	enc := json.NewEncoder(&buf)
	enc.SetEscapeHTML(false)
	if err := enc.Encode(cfg); err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	data := buf.Bytes()
	if _, err := sandbox.ParseConfig(data); err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	name := fmt.Sprintf("%s-%03d.json", phase, step)
	configPath := filepath.Join(l.ControlPath, name)
	fd, err := syscall.Openat(int(l.dir("control").Fd()), name, syscall.O_WRONLY|syscall.O_CREAT|syscall.O_EXCL|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0o600)
	if err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	f := os.NewFile(uintptr(fd), name)
	n, writeErr := f.Write(data)
	if writeErr == nil && n != len(data) {
		writeErr = io.ErrShortWrite
	}
	if writeErr == nil {
		writeErr = f.Sync()
	}
	if writeErr == nil {
		writeErr = f.Chmod(0o400)
	}
	closeErr := f.Close()
	if writeErr != nil {
		return sandbox.Config{}, nil, "", "", writeErr
	}
	if closeErr != nil {
		return sandbox.Config{}, nil, "", "", closeErr
	}
	if err := cfg.CheckHost(".", sandbox.HostFacts{Exe: exe.RunnerPath, Cwd: workspace, ConfigPath: configPath}); err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	rfd, err := syscall.Openat(int(l.dir("control").Fd()), name, syscall.O_RDONLY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0)
	if err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	r := os.NewFile(uintptr(rfd), name)
	readback, err := readNativeHandle(r, sandbox.MaxConfigBytes)
	closeErr = r.Close()
	if err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	if closeErr != nil {
		return sandbox.Config{}, nil, "", "", closeErr
	}
	if !bytes.Equal(readback, data) {
		return sandbox.Config{}, nil, "", "", errors.New("sealed configuration bytes changed")
	}
	return cfg, data, nativeDigest(data), configPath, nil
}

func createNativeChild(parent *os.File, parentPath, name string) (string, error) {
	if err := syscall.Mkdirat(int(parent.Fd()), name, 0o700); err != nil {
		return "", err
	}
	fd, err := syscall.Openat(int(parent.Fd()), name, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return "", err
	}
	if err := verifyPrivateDirectory(fd); err != nil {
		syscall.Close(fd)
		return "", err
	}
	parentPathFD := os.NewFile(uintptr(fd), name)
	// The parent layout retains its descriptors; per-step directories are
	// intentionally retained in the owned run root and not exposed in PATH.
	_ = parentPathFD.Close() // the sandbox config refers to the canonical path
	return filepath.Join(parentPath, name), nil
}

// nativePreparedRun owns only private preparation state. Close releases its
// held descriptors; it does not erase staging residue or represent execution.
type nativePreparedRun struct {
	ReceiptVersion   int
	RequestAudit     bool
	requestAssertion *nativeRequestAssertion
	Capture          *nativePreparedCapture
	Frozen           *frozenNativePlan
	Plan             NativePlan
	Executables      nativeStagedExecutables
	Layout           *nativeLayout
	Build            *nativeWorkspace
	Test             *nativeWorkspace
	Configs          map[string]nativeSealedConfig
}

type nativeSealedConfig struct {
	Config sandbox.Config
	Bytes  []byte
	SHA256 string
	Path   string
}

func (p *nativePreparedRun) Close() error {
	retireNativeRequestAssertion(p)
	var first error
	for _, closeFn := range []func() error{
		func() error {
			if p.Build != nil {
				return p.Build.Close()
			}
			return nil
		},
		func() error {
			if p.Test != nil {
				return p.Test.Close()
			}
			return nil
		},
		func() error {
			if p.Frozen != nil {
				return p.Frozen.Close()
			}
			return nil
		},
		func() error {
			if p.Layout != nil {
				return p.Layout.CloseDescriptors()
			}
			return nil
		},
	} {
		if err := closeFn(); err != nil && first == nil {
			first = err
		}
	}
	return first
}

// prepareNativeRun completes admission, freezing, private staging, and phase
// workspace construction. It never launches Kiln or a caller tool.
func prepareNativeRun(root, pkg, home string, rawPins []string) (result *nativePreparedRun, retErr error) {
	return prepareNativeRunVersion(root, pkg, home, rawPins, 1)
}

func prepareNativeRunVersion(root, pkg, home string, rawPins []string, receiptVersion int) (result *nativePreparedRun, retErr error) {
	return prepareNativeRunWithOptions(root, pkg, home, rawPins, nativeRunOptions{receiptVersion: receiptVersion})
}

type nativeRunOptions struct {
	receiptVersion int
	requestAudit   bool
}

func prepareNativeRunWithOptions(root, pkg, home string, rawPins []string, opts nativeRunOptions) (result *nativePreparedRun, retErr error) {
	receiptVersion := opts.receiptVersion
	if receiptVersion != 1 && receiptVersion != 2 {
		return nil, nativeBuildFail("ADMISSION", "", 0, "", errors.New("unsupported native receipt version"))
	}
	if opts.requestAudit && receiptVersion != 2 {
		return nil, nativeBuildFail("ADMISSION", "", 0, "", errors.New("native request audit requires receipt version 2"))
	}
	frozen, err := prepareFrozenNativePlan(root, pkg)
	if err != nil {
		return nil, nativeBuildFail("INPUT", "", 0, "", err)
	}
	prepared := &nativePreparedRun{ReceiptVersion: receiptVersion, RequestAudit: opts.requestAudit, Frozen: frozen, Plan: frozen.Plan, Configs: map[string]nativeSealedConfig{}}
	failed := true
	defer func() {
		if failed {
			retireNativeRequestAssertion(prepared)
			var cleanupErr error
			runID := ""
			var priorCleanupFailure *nativeLayoutCleanupFailure
			if errors.As(retErr, &priorCleanupFailure) {
				runID = priorCleanupFailure.RunID
			}
			var priorBuildFailure *nativeBuildFailure
			if runID == "" && errors.As(retErr, &priorBuildFailure) {
				runID = priorBuildFailure.RunID
			}
			if prepared.Build != nil {
				cleanupErr = errors.Join(cleanupErr, prepared.Build.Close())
				prepared.Build = nil
			}
			if prepared.Test != nil {
				cleanupErr = errors.Join(cleanupErr, prepared.Test.Close())
				prepared.Test = nil
			}
			if prepared.Layout != nil {
				runID = prepared.Layout.RunID
				if err := cleanupNativeLayout(prepared.Layout); err != nil {
					cleanupErr = errors.Join(cleanupErr, fmt.Errorf("run %s cleanup failed: %w", runID, err))
				}
			}
			if prepared.Frozen != nil {
				cleanupErr = errors.Join(cleanupErr, prepared.Frozen.Close())
				prepared.Frozen = nil
			}
			if closeErr := prepared.Close(); closeErr != nil {
				cleanupErr = errors.Join(cleanupErr, closeErr)
			}
			if cleanupErr != nil {
				retErr = errors.Join(nativeBuildFail("CLEANUP", "", 0, runID, cleanupErr), retErr)
			}
		}
	}()
	if err := validateNativeRunPlan(prepared.Plan); err != nil {
		return nil, nativeBuildFail("ADMISSION", "", 0, "", err)
	}
	// This worst-case check precedes every caller-supplied pin-file open.
	if err := checkNativeReceiptBudget(prepared.Plan, maxNativeReceiptBytes); err != nil {
		return nil, nativeBuildFail("ADMISSION", "", 0, "", err)
	}
	if home == "" {
		home, err = nativeUserHome()
		if err != nil {
			return nil, nativeBuildFail("ADMISSION", "", 0, "", err)
		}
	}
	prepared.Layout, err = createNativeLayout(home, root)
	if err != nil {
		return nil, nativeLayoutPreparationFailure(err)
	}
	prepared.Executables, err = stageNativeExecutables(prepared.Layout, rawPins, prepared.Plan)
	if err != nil {
		return nil, nativeBuildFail("TOOL_PIN", "", 0, "", err)
	}
	if err := prepared.Executables.Verify(prepared.Layout); err != nil {
		return nil, nativeBuildFail("TOOL_PIN", "", 0, "", fmt.Errorf("verify staged executable paths: %w", err))
	}
	prepared.Build, prepared.Test, err = createNativePhaseWorkspacesWithCapture(prepared.Layout, frozen, receiptVersion == 2)
	if err != nil {
		return nil, nativeBuildFail("INPUT", "", 0, "", err)
	}
	if opts.requestAudit {
		prepared.requestAssertion, err = sealNativeRequestInputs(prepared)
		if err != nil {
			return nil, nativeBuildFail("ADMISSION", "", 0, "", err)
		}
	}
	for _, phase := range prepared.Plan.Phases {
		workspace := prepared.Build
		if phase.Name == "test" {
			workspace = prepared.Test
		}
		for index, step := range phase.Steps {
			if step.Kind != "tool" {
				continue
			}
			cfg, data, digest, configPath, err := sealNativeStepConfig(prepared.Layout, prepared.Executables, workspace.Path, phase.Name, index)
			if err != nil {
				return nil, nativeBuildFail("SANDBOX", phase.Name, index+1, "", fmt.Errorf("prepare step configuration: %w", err))
			}
			prepared.Configs[fmt.Sprintf("%s:%d", phase.Name, index)] = nativeSealedConfig{Config: cfg, Bytes: data, SHA256: digest, Path: configPath}
		}
	}
	if receiptVersion == 2 {
		prepared.Capture, err = prepareNativeCapture(prepared)
		if err != nil {
			return nil, nativeBuildFail("ADMISSION", "", 0, "", err)
		}
	}
	failed = false
	return prepared, nil
}
