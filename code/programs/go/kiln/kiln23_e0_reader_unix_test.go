//go:build unix

package main

// KILN23 E0, the reader of section 3.3 on Linux and macOS.  Go's standard
// library has no openat on macOS, so the form under test is: hold the directory
// with O_DIRECTORY|O_NOFOLLOW, open an os.Root on the same path, require the two
// to be the same directory, then per file Lstat, Open without blocking, and
// check the OPEN HANDLE: same file as the Lstat, regular, owner, size, one link.

import (
	"errors"
	"fmt"
	"io"
	"io/fs"
	"net"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"syscall"
)

const k23SizeBound = 1 << 20

func k23Owner(info fs.FileInfo) (uid uint32, links uint64, err error) {
	st, ok := info.Sys().(*syscall.Stat_t)
	if !ok {
		return 0, 0, errors.New("no stat_t")
	}
	return st.Uid, uint64(st.Nlink), nil //nolint:unconvert // Nlink's width differs by system
}

// k23HoldDir is the directory half of the reader.  `between` runs after the
// handle is held and before the os.Root is opened, so a test can swap the
// directory in exactly that window.
func k23HoldDir(dir string, between func()) (*os.File, *os.Root, error) {
	fd, err := syscall.Open(dir, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_NOFOLLOW|syscall.O_CLOEXEC, 0)
	if err != nil {
		return nil, nil, fmt.Errorf("open: %w", err)
	}
	held := os.NewFile(uintptr(fd), dir)
	fail := func(err error) (*os.File, *os.Root, error) { held.Close(); return nil, nil, err }
	heldInfo, err := held.Stat()
	if err != nil {
		return fail(err)
	}
	uid, _, err := k23Owner(heldInfo)
	if err != nil {
		return fail(err)
	}
	if !heldInfo.IsDir() || uid != uint32(os.Getuid()) {
		return fail(fmt.Errorf("directory: isDir=%t owner=%d", heldInfo.IsDir(), uid))
	}
	between()
	root, err := os.OpenRoot(dir)
	if err != nil {
		return fail(err)
	}
	rootInfo, err := root.Stat(".")
	if err != nil || !os.SameFile(heldInfo, rootInfo) {
		root.Close()
		return fail(errors.New("os.Root is not the held directory"))
	}
	return held, root, nil
}

// k23ReadFile is the file half.  `between` runs after the Lstat and before the
// open.  It returns "" for an accepted file, else why it was refused.
func k23ReadFile(root *os.Root, name string, between func()) string {
	before, err := root.Lstat(name)
	if err != nil {
		return "lstat: " + err.Error()
	}
	if !before.Mode().IsRegular() {
		return "lstat: not regular (" + before.Mode().Type().String() + ")"
	}
	between()
	f, err := root.OpenFile(name, os.O_RDONLY|syscall.O_NONBLOCK, 0)
	if err != nil {
		return "open: " + err.Error()
	}
	defer f.Close()
	info, err := f.Stat()
	if err != nil {
		return "fstat: " + err.Error()
	}
	if !info.Mode().IsRegular() {
		return "fstat: not regular"
	}
	if !os.SameFile(before, info) {
		return "not the file lstat saw"
	}
	uid, links, err := k23Owner(info)
	switch {
	case err != nil:
		return err.Error()
	case uid != uint32(os.Getuid()):
		return fmt.Sprintf("owner %d", uid)
	case links != 1:
		return fmt.Sprintf("nlink %d", links)
	}
	// The bound is applied while reading, not from the stated size alone.
	data, err := io.ReadAll(io.LimitReader(f, k23SizeBound+1))
	switch {
	case err != nil:
		return "read: " + err.Error()
	case len(data) > k23SizeBound:
		return "size over 1 MiB"
	}
	return ""
}

// chownAway gives a path to another user, if this machine lets us.
func (s *k23Spike) chownAway(path string) error {
	if os.Geteuid() == 0 {
		return os.Lchown(path, 65534, 65534)
	}
	if os.Getenv("KILN23_E0_SUDO") != "1" {
		return errors.New("not root and KILN23_E0_SUDO is not 1")
	}
	p := s.command(s.work, k23Env(), "sudo", "-n", "chown", "-h", "65534", path)
	if p.Exit != 0 {
		return fmt.Errorf("sudo chown: %s", p.Output)
	}
	return nil
}

func (s *k23Spike) reader() {
	base := filepath.Join(s.work, "reader")
	ev := filepath.Join(base, "ev")
	s.must(os.Mkdir(base, 0o755))
	s.must(os.Mkdir(ev, 0o700))
	at := func(name string) string { return filepath.Join(ev, name) }
	write := func(path string, data []byte) { s.must(os.WriteFile(path, data, 0o600)) }

	// The planted files.  Each name says what is wrong with it.
	write(at("1-good.jsonl"), []byte("real\n"))
	s.must(os.Symlink("1-good.jsonl", at("2-symlink.jsonl")))
	s.must(syscall.Mkfifo(at("3-fifo.jsonl"), 0o600))
	s.must(os.Mkdir(at("4-directory.jsonl"), 0o700))
	// A socket's path is limited to about 100 bytes and macOS temporary paths
	// are long: bind it somewhere short and move it in.
	short, err := os.MkdirTemp("/tmp", "k23-")
	s.must(err)
	defer os.RemoveAll(short)
	listener, err := net.Listen("unix", filepath.Join(short, "s"))
	s.must(err)
	defer listener.Close()
	socketErr := os.Rename(filepath.Join(short, "s"), at("5-socket.jsonl"))
	write(filepath.Join(base, "outside"), []byte("o\n"))
	s.must(os.Link(filepath.Join(base, "outside"), at("6-hardlink.jsonl")))
	write(at("7-oversize.jsonl"), make([]byte, k23SizeBound+1))
	write(at("8-other-owner.jsonl"), []byte("x\n"))
	ownerErr := s.chownAway(at("8-other-owner.jsonl"))

	held, root, err := k23HoldDir(ev, func() {})
	s.must(err)
	defer held.Close()
	defer root.Close()
	names, err := held.Readdirnames(-1)
	s.must(err)
	sort.Strings(names)
	s.add("reader.list-held-handle", "observed", "the held directory lists its entries", names)

	for _, c := range []struct{ name, expected, want string }{
		{"1-good.jsonl", "accepted", ""},
		{"2-symlink.jsonl", "refused: a link", "lstat: not regular"},
		{"3-fifo.jsonl", "refused: a FIFO, without blocking", "lstat: not regular"},
		{"4-directory.jsonl", "refused: a directory", "lstat: not regular"},
		{"5-socket.jsonl", "refused: a socket", "lstat: not regular"},
		{"6-hardlink.jsonl", "refused: nlink != 1", "nlink "},
		{"7-oversize.jsonl", "refused: over 1 MiB", "size over"},
		{"8-other-owner.jsonl", "refused: another user's file", "owner "},
	} {
		id := "reader.file." + strings.TrimSuffix(c.name[2:], ".jsonl")
		switch {
		case c.name == "5-socket.jsonl" && socketErr != nil:
			s.add(id, "not-run", c.expected, socketErr.Error())
		case c.name == "8-other-owner.jsonl" && ownerErr != nil:
			s.add(id, "not-run", c.expected, ownerErr.Error())
		default:
			why := k23ReadFile(root, c.name, func() {})
			s.holds(id, (c.want == "") == (why == "") && strings.HasPrefix(why, c.want), c.expected, why)
		}
	}

	// The non-blocking open itself, without the Lstat in front of it: a FIFO
	// put there after the Lstat must not hang the reader.
	write(at("9-swapped.jsonl"), []byte("a\n"))
	why := k23ReadFile(root, "9-swapped.jsonl", func() {
		s.must(os.Remove(at("9-swapped.jsonl")))
		s.must(syscall.Mkfifo(at("9-swapped.jsonl"), 0o600))
	})
	s.holds("reader.file.swapped-for-fifo", why != "", "refused on the handle, without blocking", why)
	write(at("10-swapped.jsonl"), []byte("a\n"))
	write(filepath.Join(base, "replacement"), []byte("b\n"))
	why = k23ReadFile(root, "10-swapped.jsonl", func() {
		s.must(os.Rename(filepath.Join(base, "replacement"), at("10-swapped.jsonl")))
	})
	s.holds("reader.file.swapped-for-file", why == "not the file lstat saw", "refused by the same-file check", why)

	// The directory itself.
	refused := func(dir string, between func()) string {
		h, r, err := k23HoldDir(dir, between)
		if err != nil {
			return err.Error()
		}
		h.Close()
		r.Close()
		return ""
	}
	link := filepath.Join(base, "dirlink")
	s.must(os.Symlink("ev", link))
	why = refused(link, func() {})
	s.holds("reader.dir.link", why != "", "a link in the directory's place is refused", why)
	write(filepath.Join(base, "plain"), nil)
	why = refused(filepath.Join(base, "plain"), func() {})
	s.holds("reader.dir.file-in-place", why != "", "a file in the directory's place is refused", why)
	etc, err := filepath.EvalSymlinks("/etc") // a link to /private/etc on macOS
	s.must(err)
	why = refused(etc, func() {})
	if os.Getuid() == 0 {
		s.add("reader.dir.other-owner", "not-run", "another user's directory is refused", "running as root, which owns /etc")
	} else {
		s.holds("reader.dir.other-owner", strings.Contains(why, "owner="), "another user's directory is refused", why)
	}

	// os.Root's own behaviour, which is why the checks above are all needed.
	followed, err := os.OpenRoot(link)
	seen := map[string]any{"error": fmt.Sprint(err)}
	if err == nil {
		a, errA := followed.Stat(".")
		b, errB := held.Stat()
		s.must(errors.Join(errA, errB))
		seen["reachedTheLinkedDirectory"] = os.SameFile(a, b)
		followed.Close()
	}
	s.add("reader.osroot.follows-directory-link", "observed", "Linux: os.OpenRoot follows a directory link", seen)
	f, err := root.OpenFile("2-symlink.jsonl", os.O_RDONLY|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0)
	if err == nil {
		f.Close()
	}
	s.add("reader.osroot.follows-file-link-despite-nofollow", "observed", "Linux: os.Root opens a link inside the root", map[string]any{"opened": err == nil, "error": fmt.Sprint(err)})

	// Swap the directory in the window between the held handle and os.Root.
	swap := func() {
		s.must(os.Rename(ev, ev+".moved"))
		s.must(os.Mkdir(ev, 0o700))
		write(at("1-good.jsonl"), []byte("forged\n"))
	}
	why = refused(ev, swap)
	s.holds("reader.dir.swapped-before-root", why == "os.Root is not the held directory", "refused by the same-file check", why)
	// And after: the root opened first still reads the directory that was held.
	data, err := root.ReadFile("1-good.jsonl")
	s.holds("reader.dir.swapped-after-root", err == nil && string(data) == "real\n", "the held root still reads the original",
		map[string]any{"read": string(data), "error": fmt.Sprint(err)})
}

// k23ShortPath exists only on Windows.
func k23ShortPath(path string) (string, error) { return path, errors.New("no 8.3 names here") }
