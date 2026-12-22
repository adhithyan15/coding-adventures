//go:build aix || darwin || dragonfly || freebsd || linux || netbsd || openbsd || solaris

package executor

import (
	"os"
	"path/filepath"
	"syscall"
	"testing"
	"time"
)

// A FIFO is a tripwire: opening one for reading blocks until a writer
// appears, so if the scan ever opened a FIFO it would hang and this test
// would time out. Key derivation runs inside a build goroutine after a
// semaphore slot is taken, so a hang there stalls the whole build.
//
// Two cases: a FIFO outside the package reached through a symlink inside it
// (an escape), and a FIFO inside the package (not a regular file). Both must
// be refused without opening, and a Lua package must fail closed.
// Mkfifo is unavailable in Go's syscall package on Windows.
func TestLuaRocksLockNeverOpensAFIFO(t *testing.T) {
	root := t.TempDir()
	tools := filepath.Join(root, "pkg", "tools")
	if err := os.MkdirAll(tools, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := syscall.Mkfifo(filepath.Join(root, "outside.fifo"), 0o644); err != nil {
		t.Skipf("mkfifo unavailable: %v", err)
	}
	if err := syscall.Mkfifo(filepath.Join(tools, "inside.sh"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(filepath.Join(root, "outside.fifo"), filepath.Join(tools, "build.sh")); err != nil {
		t.Skipf("symlinks unavailable: %v", err)
	}

	for _, command := range []string{"sh tools/build.sh", "sh tools/inside.sh", "sh ../outside.fifo"} {
		done := make(chan bool, 1)
		go func() { done <- luaRocksLocked(t, root, "lua", "linux", command) }()
		select {
		case locked := <-done:
			if !locked {
				t.Errorf("%q: a Lua package must fail closed on a FIFO", command)
			}
		case <-time.After(3 * time.Second):
			t.Fatalf("%q: key derivation blocked opening a FIFO", command)
		}
	}
}

// The open itself must not block. The scan used to Lstat a path and then
// os.Open it; a FIFO renamed into place between the two made os.Open wait
// for a writer forever, outside any timeout. readPackageScript now has no
// separate check: it opens through the package root with O_NONBLOCK and
// decides on the handle. A FIFO already in place when it opens is the same
// situation as one swapped in just before the open, so this drives the
// open straight at one.
//
// The control shows the old open blocks on exactly this file, so the test
// would catch a return to it.
func TestReadPackageScriptOpenDoesNotBlockOnFIFO(t *testing.T) {
	dir := t.TempDir()
	fifo := filepath.Join(dir, "swapped.sh")
	if err := syscall.Mkfifo(fifo, 0o644); err != nil {
		t.Skipf("mkfifo unavailable: %v", err)
	}
	root, err := os.OpenRoot(dir)
	if err != nil {
		t.Fatal(err)
	}
	defer root.Close()

	done := make(chan scriptStatus, 1)
	go func() {
		_, status := readPackageScript(root, ".", "swapped.sh")
		done <- status
	}()
	select {
	case status := <-done:
		if status != scriptRefused {
			t.Errorf("a FIFO must be refused, got status %v", status)
		}
	case <-time.After(3 * time.Second):
		t.Fatal("readPackageScript blocked opening a FIFO")
	}

	// Control: the pre-fix open (os.Open, no O_NONBLOCK) blocks on it.
	opened := make(chan struct{})
	go func() {
		if f, err := os.Open(fifo); err == nil {
			f.Close()
		}
		close(opened)
	}()
	select {
	case <-opened:
		t.Fatal("control broken: a plain open of the FIFO did not block")
	case <-time.After(200 * time.Millisecond):
	}
	// Release the blocked control open by opening the write end.
	if w, err := os.OpenFile(fifo, os.O_WRONLY, 0); err == nil {
		w.Close()
	}
	<-opened
}
