//go:build linux && amd64

package main

import (
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"os"
	"path"
	"path/filepath"
	"runtime"
	"sort"
	"strings"
	"syscall"
	"unicode/utf8"
	"unsafe"
)

type nativeWorkspace struct {
	Path string
	root *os.File
	dev  uint64
	ino  uint64
	// Nil preserves v1's existing I/O. V2 records each file's initial mode
	// through its creation FD; Openat's requested mode is umask-dependent.
	creationModes map[string]uint32
}
type nativeCollectedOutput struct {
	Path   string
	Size   int64
	SHA256 string
	Bytes  []byte
}

func openNativeWorkspace(name string) (*nativeWorkspace, error) {
	fd, abs, err := openNativeDirectoryPath(name)
	if err != nil {
		return nil, err
	}
	f := os.NewFile(uintptr(fd), abs)
	var st syscall.Stat_t
	if err := syscall.Fstat(fd, &st); err != nil {
		f.Close()
		return nil, err
	}
	if st.Mode&syscall.S_IFMT != syscall.S_IFDIR {
		f.Close()
		return nil, errors.New("phase workspace is not a directory")
	}
	return &nativeWorkspace{Path: abs, root: f, dev: uint64(st.Dev), ino: st.Ino}, nil
}
func (w *nativeWorkspace) Close() error {
	if w.root == nil {
		return nil
	}
	return w.root.Close()
}

func (w *nativeWorkspace) checkStable() error {
	var held syscall.Stat_t
	if err := syscall.Fstat(int(w.root.Fd()), &held); err != nil {
		return err
	}
	info, err := os.Lstat(w.Path)
	if err != nil {
		return err
	}
	if !info.IsDir() {
		return errors.New("phase workspace path was replaced")
	}
	real, err := filepath.EvalSymlinks(w.Path)
	if err != nil || real != w.Path {
		return errors.New("phase workspace path is not canonical")
	}
	var named syscall.Stat_t
	if err := syscall.Stat(w.Path, &named); err != nil {
		return err
	}
	if uint64(held.Dev) != w.dev || held.Ino != w.ino || uint64(named.Dev) != w.dev || named.Ino != w.ino {
		return errors.New("phase workspace directory identity changed")
	}
	return nil
}

func validateNativeWorkspacePath(name string) error {
	if !utf8.ValidString(name) || name == "" || path.IsAbs(name) || path.Clean(name) != name || strings.ContainsAny(name, `\:`) {
		return errors.New("workspace path is not a clean portable relative path")
	}
	if err := validateNativeExecutionPath(name); err != nil {
		return err
	}
	for _, part := range strings.Split(name, "/") {
		if part == "" || part == "." || part == ".." || windowsDeviceSegment(part) {
			return fmt.Errorf("workspace path component %q is not admitted", part)
		}
	}
	return nil
}

func (w *nativeWorkspace) populate(files map[string][]byte, names []string) error {
	if err := w.checkStable(); err != nil {
		return err
	}
	for _, name := range names {
		if err := validateNativeWorkspacePath(name); err != nil {
			return err
		}
		data, ok := files[name]
		if !ok {
			return fmt.Errorf("frozen input %q is unavailable", name)
		}
		if err := w.writeNew(name, data, 0o600, true); err != nil {
			return fmt.Errorf("copy frozen input %q: %w", name, err)
		}
	}
	return nil
}

func createNativePhaseWorkspaces(l *nativeLayout, frozen *frozenNativePlan) (*nativeWorkspace, *nativeWorkspace, error) {
	return createNativePhaseWorkspacesWithCapture(l, frozen, false)
}

func createNativePhaseWorkspacesWithCapture(l *nativeLayout, frozen *frozenNativePlan, capture bool) (*nativeWorkspace, *nativeWorkspace, error) {
	build, err := openNativeWorkspace(l.BuildPath)
	if err != nil {
		return nil, nil, err
	}
	test, err := openNativeWorkspace(l.TestPath)
	if err != nil {
		build.Close()
		return nil, nil, err
	}
	overlap, err := nativePathsOverlap(build.Path, test.Path)
	if err != nil {
		build.Close()
		test.Close()
		return nil, nil, err
	}
	if overlap {
		build.Close()
		test.Close()
		return nil, nil, errors.New("build and test workspaces overlap")
	}
	if capture {
		build.creationModes = make(map[string]uint32)
		test.creationModes = make(map[string]uint32)
	}
	buildNames := append([]string(nil), frozen.Plan.Inputs...)
	if err := populateNativePhase(build, frozen, frozen.Plan.Package, buildNames); err != nil {
		build.Close()
		test.Close()
		return nil, nil, err
	}
	var testNames []string
	for _, phase := range frozen.Plan.Phases {
		if phase.Name == "test" {
			testNames = append(testNames, phase.Inputs...)
		}
	}
	if err := populateNativePhase(test, frozen, frozen.Plan.Package, testNames); err != nil {
		build.Close()
		test.Close()
		return nil, nil, err
	}
	return build, test, nil
}

func populateNativePhase(w *nativeWorkspace, frozen *frozenNativePlan, pkg string, names []string) error {
	files := make(map[string][]byte, len(names))
	for _, name := range names {
		full := path.Join(pkg, name)
		data, ok := frozen.Source.bytes[full]
		if !ok {
			return fmt.Errorf("phase input %q was not frozen", full)
		}
		files[name] = data
	}
	return w.populate(files, names)
}

func (w *nativeWorkspace) ApplyBuiltin(step NativePlanStep) error {
	if step.Kind != "builtin" {
		return errors.New("not a builtin step")
	}
	if err := w.checkStable(); err != nil {
		return err
	}
	args := step.Argv
	switch step.Name {
	case "copy":
		if len(args) != 2 {
			return errors.New("copy requires source and destination")
		}
		return w.copyNew(args[0], args[1])
	case "mkdir":
		if len(args) != 1 {
			return errors.New("mkdir requires one directory")
		}
		return w.mkdirNew(args[0])
	case "remove":
		if len(args) != 1 {
			return errors.New("remove requires one path")
		}
		return w.removeOne(args[0])
	case "write":
		if len(args) != 2 || !nativePlanText(args[1]) {
			return errors.New("write requires a path and UTF-8 text")
		}
		return w.writeNew(args[0], []byte(args[1]), 0o600, false)
	default:
		return fmt.Errorf("unsupported builtin %q", step.Name)
	}
}

func (w *nativeWorkspace) copyNew(src, dst string) error {
	if err := validateNativeWorkspacePath(src); err != nil {
		return err
	}
	if err := validateNativeWorkspacePath(dst); err != nil {
		return err
	}
	sf, _, err := w.openRegular(src)
	if err != nil {
		return err
	}
	defer sf.Close()
	dfd, name, err := w.openParent(dst, false)
	if err != nil {
		return err
	}
	defer syscall.Close(dfd)
	fd, err := syscall.Openat(dfd, name, syscall.O_WRONLY|syscall.O_CREAT|syscall.O_EXCL|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0o600)
	if err != nil {
		return err
	}
	out := os.NewFile(uintptr(fd), name)
	_, copyErr := io.Copy(out, sf)
	closeErr := out.Close()
	if copyErr != nil {
		return copyErr
	}
	return closeErr
}

func (w *nativeWorkspace) mkdirNew(name string) error {
	if err := validateNativeWorkspacePath(name); err != nil {
		return err
	}
	parent, leaf, err := w.openParent(name, false)
	if err != nil {
		return err
	}
	defer syscall.Close(parent)
	if err := syscall.Mkdirat(parent, leaf, 0o700); err != nil {
		return err
	}
	fd, err := syscall.Openat(parent, leaf, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return err
	}
	defer syscall.Close(fd)
	var st syscall.Stat_t
	if err := syscall.Fstat(fd, &st); err != nil {
		return err
	}
	if st.Mode&syscall.S_IFMT != syscall.S_IFDIR {
		return errors.New("mkdir result is not a directory")
	}
	return nil
}

func (w *nativeWorkspace) removeOne(name string) error {
	if err := validateNativeWorkspacePath(name); err != nil {
		return err
	}
	parent, leaf, err := w.openParent(name, false)
	if err != nil {
		return err
	}
	defer syscall.Close(parent)
	fd, err := syscall.Openat(parent, leaf, 0x200000|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0) // O_PATH
	if err != nil {
		return err
	}
	defer syscall.Close(fd)
	var st syscall.Stat_t
	if err := syscall.Fstat(fd, &st); err != nil {
		return err
	}
	flags := uintptr(0)
	if st.Mode&syscall.S_IFMT == syscall.S_IFDIR {
		dfd, err := syscall.Openat(parent, leaf, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
		if err != nil {
			return err
		}
		d := os.NewFile(uintptr(dfd), leaf)
		names, err := d.Readdirnames(1)
		d.Close()
		if err != nil && err != io.EOF {
			return err
		}
		if len(names) != 0 {
			return errors.New("remove only accepts an empty directory")
		}
		flags = 0x200 // AT_REMOVEDIR
	} else if st.Mode&syscall.S_IFMT != syscall.S_IFREG {
		return errors.New("remove accepts only a regular file or empty directory")
	}
	leafPtr, err := syscall.BytePtrFromString(leaf)
	if err != nil {
		return err
	}
	_, _, errno := syscall.Syscall(syscall.SYS_UNLINKAT, uintptr(parent), uintptr(unsafe.Pointer(leafPtr)), flags)
	runtime.KeepAlive(leafPtr)
	if errno != 0 {
		return errno
	}
	return nil
}

func (w *nativeWorkspace) writeNew(name string, data []byte, mode uint32, makeParents bool) error {
	if err := validateNativeWorkspacePath(name); err != nil {
		return err
	}
	parent, leaf, err := w.openParent(name, makeParents)
	if err != nil {
		return err
	}
	defer syscall.Close(parent)
	fd, err := syscall.Openat(parent, leaf, syscall.O_WRONLY|syscall.O_CREAT|syscall.O_EXCL|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, mode)
	if err != nil {
		return err
	}
	f := os.NewFile(uintptr(fd), leaf)
	n, writeErr := f.Write(data)
	if writeErr == nil && n != len(data) {
		writeErr = io.ErrShortWrite
	}
	if writeErr == nil && w.creationModes != nil {
		writeErr = w.recordCreationMode(name, f)
	}
	closeErr := f.Close()
	if writeErr != nil {
		return writeErr
	}
	return closeErr
}

// recordCreationMode observes only the already-held, newly created regular
// file. It never reopens a name or samples ambient umask. The application
// copies the relevant source/product facts before later steps may rewrite
// those names; this map is not continuous file observation.
func (w *nativeWorkspace) recordCreationMode(name string, file *os.File) error {
	var st syscall.Stat_t
	if err := syscall.Fstat(int(file.Fd()), &st); err != nil {
		return err
	}
	if st.Mode&syscall.S_IFMT != syscall.S_IFREG {
		return errors.New("capture creation descriptor is not a regular file")
	}
	w.creationModes[name] = st.Mode & 0o7777
	return nil
}

func (w *nativeWorkspace) openParent(name string, create bool) (int, string, error) {
	parts := strings.Split(name, "/")
	parent, err := dupNativeCloexec(int(w.root.Fd()))
	if err != nil {
		return -1, "", err
	}
	for _, part := range parts[:len(parts)-1] {
		next, e := syscall.Openat(parent, part, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
		if e == syscall.ENOENT && create {
			if e = syscall.Mkdirat(parent, part, 0o700); e == nil || e == syscall.EEXIST {
				next, e = syscall.Openat(parent, part, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
			}
		}
		if e != nil {
			syscall.Close(parent)
			return -1, "", e
		}
		syscall.Close(parent)
		parent = next
	}
	return parent, parts[len(parts)-1], nil
}

func (w *nativeWorkspace) openRegular(name string) (*os.File, syscall.Stat_t, error) {
	if err := validateNativeWorkspacePath(name); err != nil {
		return nil, syscall.Stat_t{}, err
	}
	parent, leaf, err := w.openParent(name, false)
	if err != nil {
		return nil, syscall.Stat_t{}, err
	}
	fd, err := syscall.Openat(parent, leaf, syscall.O_RDONLY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0)
	syscall.Close(parent)
	if err != nil {
		return nil, syscall.Stat_t{}, err
	}
	f := os.NewFile(uintptr(fd), name)
	var st syscall.Stat_t
	if err := syscall.Fstat(fd, &st); err != nil {
		f.Close()
		return nil, syscall.Stat_t{}, err
	}
	if st.Mode&syscall.S_IFMT != syscall.S_IFREG {
		f.Close()
		return nil, syscall.Stat_t{}, errors.New("workspace entry is not a regular file")
	}
	return f, st, nil
}

func (w *nativeWorkspace) readRegular(name string, max int64) ([]byte, error) {
	f, before, err := w.openRegular(name)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	if before.Size > max {
		return nil, fmt.Errorf("workspace file exceeds %d bytes", max)
	}
	b, err := io.ReadAll(io.LimitReader(f, max+1))
	if err != nil {
		return nil, err
	}
	if int64(len(b)) > max {
		return nil, fmt.Errorf("workspace file exceeds %d bytes", max)
	}
	var after syscall.Stat_t
	if err := syscall.Fstat(int(f.Fd()), &after); err != nil {
		return nil, err
	}
	if before.Dev != after.Dev || before.Ino != after.Ino || before.Size != after.Size || before.Mtim != after.Mtim || before.Ctim != after.Ctim {
		return nil, errors.New("workspace file changed while reading")
	}
	return b, nil
}

func (w *nativeWorkspace) collectOutputs(names []string) ([]nativeCollectedOutput, error) {
	if err := w.checkStable(); err != nil {
		return nil, err
	}
	if len(names) > maxNativeDeclaredOutputs {
		return nil, errors.New("too many declared outputs")
	}
	out := make([]nativeCollectedOutput, 0, len(names))
	total := int64(0)
	seen := map[string]bool{}
	for _, name := range names {
		if seen[name] {
			return nil, fmt.Errorf("duplicate output %q", name)
		}
		seen[name] = true
		remaining := maxNativeOutputTotalBytes - total
		limit := maxNativeOutputBytes
		if remaining < limit {
			limit = remaining
		}
		if limit < 0 {
			return nil, fmt.Errorf("declared outputs exceed %d bytes", maxNativeOutputTotalBytes)
		}
		data, err := w.readRegular(name, limit)
		if err != nil {
			return nil, fmt.Errorf("output %q: %w", name, err)
		}
		total += int64(len(data))
		digest := sha256.Sum256(data)
		out = append(out, nativeCollectedOutput{Path: name, Size: int64(len(data)), SHA256: hex.EncodeToString(digest[:]), Bytes: data})
	}
	return out, nil
}

func transferNativeOutputs(from, to *nativeWorkspace, names []string) ([]nativeCollectedOutput, error) {
	collected, err := from.collectOutputs(names)
	if err != nil {
		return nil, err
	}
	if err := to.checkStable(); err != nil {
		return nil, err
	}
	for _, item := range collected {
		if err := to.writeNew(item.Path, item.Bytes, 0o600, true); err != nil {
			return nil, fmt.Errorf("transfer output %q: %w", item.Path, err)
		}
	}
	// Keep the exact original bytes that passed collection and were copied to
	// test. Test copies are writable and must never be recollected for export.
	sort.Slice(collected, func(i, j int) bool { return collected[i].Path < collected[j].Path })
	return collected, nil
}

func nativeOutputReceiptRows(collected []nativeCollectedOutput) []nativeReceiptOutput {
	rows := make([]nativeReceiptOutput, 0, len(collected))
	for _, item := range collected {
		rows = append(rows, nativeReceiptOutput{Path: item.Path, Size: item.Size, SHA256: item.SHA256})
	}
	return rows
}

func dupNativeCloexec(fd int) (int, error) {
	dup, _, errno := syscall.Syscall(syscall.SYS_FCNTL, uintptr(fd), uintptr(syscall.F_DUPFD_CLOEXEC), 0)
	if errno != 0 {
		return -1, errno
	}
	return int(dup), nil
}
