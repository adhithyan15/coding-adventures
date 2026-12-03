//go:build linux && amd64

package source

import (
	"bytes"
	"fmt"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"syscall"
)

const (
	maxInventoryEntries        = uint64(1_048_576)
	maxInventoryPathBytes      = uint64(128 << 20)
	maxInventoryPathComponents = uint64(128)
	inventoryReadBatchSize     = 128
)

type inventoryMetadataLimits struct {
	entries    uint64
	pathBytes  uint64
	components uint64
}

type inventoryMetadataBudget struct {
	entries   uint64
	pathBytes uint64
}

var nativeInventoryMetadataLimits = inventoryMetadataLimits{
	entries: maxInventoryEntries, pathBytes: maxInventoryPathBytes, components: maxInventoryPathComponents,
}

// charge accounts for one raw directory entry before its relative path is
// joined, stored, filtered, or traversed. Relative path bytes include the
// separator between prefix and name.
func (b *inventoryMetadataBudget) charge(prefix, name string, limits inventoryMetadataLimits) error {
	if b.entries >= limits.entries {
		return fmt.Errorf("source inventory exceeds %d entries", limits.entries)
	}
	components := uint64(1)
	if prefix != "" {
		components += uint64(strings.Count(prefix, "/")) + 1
	}
	if components > limits.components {
		return fmt.Errorf("source inventory path exceeds %d components", limits.components)
	}
	pathBytes := uint64(len(name))
	if prefix != "" {
		pathBytes += uint64(len(prefix)) + 1
	}
	if pathBytes > limits.pathBytes || b.pathBytes > limits.pathBytes-pathBytes {
		return fmt.Errorf("source inventory paths exceed %d bytes", limits.pathBytes)
	}
	b.entries++
	b.pathBytes += pathBytes
	return nil
}

// Inventory is a descriptor-rooted snapshot of the N1-visible tree. Special
// entries are retained separately so execution admission can refuse a selected
// FIFO/device without changing Source.Files or package discovery.
type Inventory struct {
	root          *os.File
	entries       map[string]Entry
	files         []string
	special       []string
	ignorePresent bool
	ignoreEntry   Entry
}

// Entry records the observed identity and type of one path.
type Entry struct {
	Path     string
	Mode     fs.FileMode
	Dev      uint64
	Ino      uint64
	Size     int64
	MtimSec  int64
	MtimNsec int64
	CtimSec  int64
	CtimNsec int64
}

// OpenInventory creates a single rooted inventory. The caller must Close it.
func OpenInventory(dir string) (*Inventory, error) {
	fd, err := openDirectoryPath(dir)
	if err != nil {
		return nil, err
	}
	root := os.NewFile(uintptr(fd), dir)
	i := &Inventory{root: root, entries: map[string]Entry{}}
	pats, err := i.readIgnore()
	if err == nil {
		budget := inventoryMetadataBudget{}
		err = i.walk(fd, "", pats, &budget, nativeInventoryMetadataLimits)
	}
	if err == nil {
		err = i.verifyIgnore()
	}
	if err != nil {
		root.Close()
		return nil, err
	}
	sort.Strings(i.files)
	sort.Strings(i.special)
	return i, nil
}

// openDirectoryPath pins every component of the supplied root without
// following a symlink at any level.
func openDirectoryPath(dir string) (int, error) {
	// Check the raw argument before Abs/Clean: those helpers erase a traversal
	// segment such as link/../package before the descriptor walk can reject it.
	for _, part := range strings.Split(dir, string(filepath.Separator)) {
		if part == ".." {
			return -1, fmt.Errorf("inventory root contains a parent traversal component")
		}
	}
	abs, err := filepath.Abs(dir)
	if err != nil {
		return -1, err
	}
	clean := filepath.Clean(abs)
	fd, err := syscall.Open(string(filepath.Separator), syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC, 0)
	if err != nil {
		return -1, err
	}
	parts := strings.Split(strings.TrimPrefix(clean, string(filepath.Separator)), string(filepath.Separator))
	for _, part := range parts {
		if part == "" || part == "." {
			continue
		}
		next, e := syscall.Openat(fd, part, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
		syscall.Close(fd)
		if e != nil {
			return -1, fmt.Errorf("open root component %s: %w", part, e)
		}
		fd = next
	}
	return fd, nil
}

func (i *Inventory) Close() error { return i.root.Close() }

func (i *Inventory) readIgnore() ([]string, error) {
	fd, err := syscall.Openat(int(i.root.Fd()), IgnoreFile, syscall.O_RDONLY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0)
	if err == syscall.ENOENT {
		i.ignorePresent = false
		return nil, nil
	}
	if err != nil {
		return nil, fmt.Errorf("open %s: %w", IgnoreFile, err)
	}
	f := os.NewFile(uintptr(fd), IgnoreFile)
	defer f.Close()
	var st syscall.Stat_t
	if err := syscall.Fstat(fd, &st); err != nil {
		return nil, err
	}
	if st.Mode&syscall.S_IFMT != syscall.S_IFREG {
		return nil, fmt.Errorf("%s: not a regular file", IgnoreFile)
	}
	i.ignorePresent = true
	i.ignoreEntry = statEntry(IgnoreFile, st)
	b, err := io.ReadAll(io.LimitReader(f, MaxIgnoreBytes+1))
	if err != nil {
		return nil, err
	}
	var after syscall.Stat_t
	if err := syscall.Fstat(fd, &after); err != nil {
		return nil, err
	}
	if st.Dev != after.Dev || st.Ino != after.Ino || st.Size != after.Size || st.Mtim != after.Mtim || st.Ctim != after.Ctim {
		return nil, fmt.Errorf("%s changed while being read", IgnoreFile)
	}
	if len(b) > MaxIgnoreBytes {
		return nil, fmt.Errorf("%s exceeds the %d byte limit", IgnoreFile, MaxIgnoreBytes)
	}
	var pats []string
	for n, raw := range strings.Split(string(b), "\n") {
		line := strings.TrimSpace(raw)
		if line == "" || strings.HasPrefix(line, "#") {
			continue
		}
		if err := ValidatePattern(line); err != nil {
			return nil, fmt.Errorf("%s line %d: %w", IgnoreFile, n+1, err)
		}
		if len(pats) == MaxIgnorePatterns {
			return nil, fmt.Errorf("%s has more than %d patterns", IgnoreFile, MaxIgnorePatterns)
		}
		pats = append(pats, line)
	}
	return pats, nil
}

func (i *Inventory) walk(parent int, prefix string, pats []string, budget *inventoryMetadataBudget, limits inventoryMetadataLimits) error {
	dup, err := dupCloexec(parent)
	if err != nil {
		return err
	}
	d := os.NewFile(uintptr(dup), prefix)
	var names []string
	for {
		batch, readErr := d.Readdirnames(inventoryReadBatchSize)
		for _, name := range batch {
			if err := budget.charge(prefix, name, limits); err != nil {
				_ = d.Close()
				return err
			}
			names = append(names, name)
		}
		if readErr == io.EOF {
			break
		}
		if readErr != nil {
			_ = d.Close()
			return readErr
		}
	}
	if err := d.Close(); err != nil {
		return err
	}
	sort.Strings(names)
	for _, name := range names {
		rel := name
		if prefix != "" {
			rel = prefix + "/" + name
		}
		if name == "." || name == ".." {
			continue
		}
		fd, err := syscall.Openat(parent, name, 0x200000|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0) // O_PATH
		if err != nil {
			return fmt.Errorf("inventory %s: %w", rel, err)
		}
		var st syscall.Stat_t
		err = syscall.Fstat(fd, &st)
		syscall.Close(fd)
		if err != nil {
			return err
		}
		e := statEntry(rel, st)
		if prefix == "" && name == IgnoreFile {
			if !i.ignorePresent || !sameSnapshot(i.ignoreEntry, e) {
				return fmt.Errorf("%s changed during inventory", IgnoreFile)
			}
		}
		if ignored(pats, rel) {
			continue
		}
		i.entries[rel] = e
		switch st.Mode & syscall.S_IFMT {
		case syscall.S_IFDIR:
			if name == ".git" {
				continue
			}
			dfd, err := syscall.Openat(parent, name, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
			if err != nil {
				return fmt.Errorf("open directory %s: %w", rel, err)
			}
			var dst syscall.Stat_t
			if err = syscall.Fstat(dfd, &dst); err == nil && (dst.Dev != st.Dev || dst.Ino != st.Ino) {
				err = fmt.Errorf("directory %s changed during inventory", rel)
			}
			if err != nil {
				syscall.Close(dfd)
				return err
			}
			err = i.walk(dfd, rel, pats, budget, limits)
			syscall.Close(dfd)
			if err != nil {
				return err
			}
		case syscall.S_IFREG, syscall.S_IFLNK:
			i.files = append(i.files, rel)
		default:
			i.special = append(i.special, rel)
		}
	}
	return nil
}

func statEntry(name string, st syscall.Stat_t) Entry {
	return Entry{Path: name, Mode: fileMode(st.Mode), Dev: uint64(st.Dev), Ino: st.Ino, Size: st.Size, MtimSec: st.Mtim.Sec, MtimNsec: st.Mtim.Nsec, CtimSec: st.Ctim.Sec, CtimNsec: st.Ctim.Nsec}
}
func sameIdentity(a, b Entry) bool {
	return a.Dev == b.Dev && a.Ino == b.Ino && a.Mode.Type() == b.Mode.Type()
}

func sameSnapshot(a, b Entry) bool {
	return sameIdentity(a, b) && a.Size == b.Size && a.MtimSec == b.MtimSec && a.MtimNsec == b.MtimNsec && a.CtimSec == b.CtimSec && a.CtimNsec == b.CtimNsec
}

// verifyIgnore closes the gap where the control file could disappear from
// enumeration or change after its initial read but before inventory completes.
func (i *Inventory) verifyIgnore() error {
	fd, err := syscall.Openat(int(i.root.Fd()), IgnoreFile, syscall.O_RDONLY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0)
	if err == syscall.ENOENT {
		if i.ignorePresent {
			return fmt.Errorf("%s disappeared during inventory", IgnoreFile)
		}
		return nil
	}
	if err != nil {
		return fmt.Errorf("reopen %s: %w", IgnoreFile, err)
	}
	defer syscall.Close(fd)
	var st syscall.Stat_t
	if err := syscall.Fstat(fd, &st); err != nil {
		return err
	}
	if st.Mode&syscall.S_IFMT != syscall.S_IFREG || !i.ignorePresent || !sameSnapshot(i.ignoreEntry, statEntry(IgnoreFile, st)) {
		return fmt.Errorf("%s changed during inventory", IgnoreFile)
	}
	return nil
}

func fileMode(mode uint32) fs.FileMode {
	switch mode & syscall.S_IFMT {
	case syscall.S_IFDIR:
		return fs.ModeDir | fs.FileMode(mode&0o7777)
	case syscall.S_IFLNK:
		return fs.ModeSymlink | fs.FileMode(mode&0o7777)
	case syscall.S_IFIFO:
		return fs.ModeNamedPipe | fs.FileMode(mode&0o7777)
	case syscall.S_IFSOCK:
		return fs.ModeSocket | fs.FileMode(mode&0o7777)
	case syscall.S_IFCHR:
		return fs.ModeDevice | fs.ModeCharDevice | fs.FileMode(mode&0o7777)
	case syscall.S_IFBLK:
		return fs.ModeDevice | fs.FileMode(mode&0o7777)
	default:
		return fs.FileMode(mode & 0o7777)
	}
}

// Files preserves the Folder Source listing/matching contract.
func (i *Inventory) Files(root string, patterns []string) ([]string, error) {
	return filter(i.files, root, patterns)
}

// SpecialFiles returns raw matching special-entry names. The N2 planner applies
// package and N1 exclusion rules before deciding whether a selected special
// path is an execution refusal, so this method intentionally does not validate
// the candidate path before that filtering.
func (i *Inventory) SpecialFiles(root string, patterns []string) ([]string, error) {
	root, err := normRoot(root)
	if err != nil {
		return nil, err
	}
	for _, pattern := range patterns {
		if err := ValidatePattern(pattern); err != nil {
			return nil, err
		}
	}
	var out []string
	for _, name := range i.special {
		rel := name
		if root != "" {
			if !strings.HasPrefix(name, root+"/") {
				continue
			}
			rel = name[len(root)+1:]
		}
		if matchAny(patterns, rel) {
			out = append(out, name)
		}
	}
	return out, nil
}

// Open is the Source-compatible regular-file reader used by planner tests.
// Execution uses frozenNativeSource, which only returns bytes admitted by the
// N2 limits before the final plan is produced.
func (i *Inventory) Open(name string) (io.ReadCloser, error) {
	e, ok := i.Entry(name)
	if !ok || !e.Mode.IsRegular() {
		return nil, fmt.Errorf("%s: not a regular inventory file", name)
	}
	b, err := i.FreezeRegular(name, e, 1<<20)
	if err != nil {
		return nil, err
	}
	return io.NopCloser(bytes.NewReader(b)), nil
}
func (i *Inventory) Revision() (string, error)              { return "", nil }
func (i *Inventory) Changed(string) ([]string, bool, error) { return nil, false, nil }

// Entry returns the frozen metadata for a path.
func (i *Inventory) Entry(path string) (Entry, bool) {
	e, ok := i.entries[filepath.ToSlash(path)]
	return e, ok
}

// FreezeRegular opens a path beneath the held root without following any
// component, verifies the inventory identity, and reads at most max bytes.
func (i *Inventory) FreezeRegular(path string, expected Entry, max int64) ([]byte, error) {
	if err := checkSourcePath(path); err != nil {
		return nil, err
	}
	parts := strings.Split(path, "/")
	parent, err := dupCloexec(int(i.root.Fd()))
	if err != nil {
		return nil, err
	}
	defer func() {
		if parent >= 0 {
			syscall.Close(parent)
		}
	}()
	for _, part := range parts[:len(parts)-1] {
		next, e := syscall.Openat(parent, part, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
		if e != nil {
			return nil, fmt.Errorf("open input ancestor %s: %w", path, e)
		}
		syscall.Close(parent)
		parent = next
	}
	fd, err := syscall.Openat(parent, parts[len(parts)-1], syscall.O_RDONLY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0)
	if err != nil {
		return nil, fmt.Errorf("open input %s: %w", path, err)
	}
	f := os.NewFile(uintptr(fd), path)
	defer f.Close()
	var st syscall.Stat_t
	if err := syscall.Fstat(fd, &st); err != nil {
		return nil, err
	}
	if !expected.Mode.IsRegular() || st.Mode&syscall.S_IFMT != syscall.S_IFREG || uint64(st.Dev) != expected.Dev || st.Ino != expected.Ino || st.Size != expected.Size || st.Mtim.Sec != expected.MtimSec || st.Mtim.Nsec != expected.MtimNsec || st.Ctim.Sec != expected.CtimSec || st.Ctim.Nsec != expected.CtimNsec {
		return nil, fmt.Errorf("input %s changed since inventory or is not regular", path)
	}
	if st.Size > max {
		return nil, fmt.Errorf("input %s exceeds %d bytes", path, max)
	}
	b, err := io.ReadAll(io.LimitReader(f, max+1))
	if err != nil {
		return nil, err
	}
	if int64(len(b)) > max {
		return nil, fmt.Errorf("input %s exceeds %d bytes", path, max)
	}
	var after syscall.Stat_t
	if err := syscall.Fstat(fd, &after); err != nil {
		return nil, err
	}
	if st.Dev != after.Dev || st.Ino != after.Ino || st.Size != after.Size || st.Mtim.Sec != after.Mtim.Sec || st.Mtim.Nsec != after.Mtim.Nsec || st.Ctim.Sec != after.Ctim.Sec || st.Ctim.Nsec != after.Ctim.Nsec {
		return nil, fmt.Errorf("input %s changed while being read", path)
	}
	return b, nil
}

// dupCloexec creates a close-on-exec duplicate atomically, so a concurrent
// exec cannot inherit a traversal or source-root descriptor in the window
// between duplication and setting FD_CLOEXEC.
func dupCloexec(fd int) (int, error) {
	dup, _, errno := syscall.Syscall(syscall.SYS_FCNTL, uintptr(fd), uintptr(syscall.F_DUPFD_CLOEXEC), 0)
	if errno != 0 {
		return -1, errno
	}
	return int(dup), nil
}
