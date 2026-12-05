//go:build linux && amd64

package source

import (
	"fmt"
	"io"
	"os"
	"path/filepath"
	"syscall"
	"testing"
)

func TestNativeLeafPinsClassifyBeforeReadableAcquisition(t *testing.T) {
	root := t.TempDir()
	if err := os.WriteFile(filepath.Join(root, "regular"), []byte("original"), 0600); err != nil {
		t.Fatal(err)
	}
	if err := syscall.Mkfifo(filepath.Join(root, "fifo"), 0600); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink("regular", filepath.Join(root, "link")); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(filepath.Join(root, "directory"), 0700); err != nil {
		t.Fatal(err)
	}
	dir, err := os.Open(root)
	if err != nil {
		t.Fatal(err)
	}
	defer dir.Close()
	for _, name := range []string{"regular", "fifo", "link", "directory"} {
		pin, err := openNativeLeafPinAt(int(dir.Fd()), name)
		if err != nil {
			t.Fatal(err)
		}
		flags, _, e := syscall.Syscall(syscall.SYS_FCNTL, pin.Fd(), syscall.F_GETFL, 0)
		if e != 0 || flags&nativeOPath == 0 {
			pin.Close()
			t.Fatal("leaf was read-opened before type admission")
		}
		flags, _, e = syscall.Syscall(syscall.SYS_FCNTL, pin.Fd(), syscall.F_GETFD, 0)
		if e != 0 || flags&syscall.FD_CLOEXEC == 0 {
			pin.Close()
			t.Fatal("pin not atomic CLOEXEC")
		}
		st, err := nativeRegularPinStat(pin)
		if name != "regular" {
			if err == nil {
				pin.Close()
				t.Fatalf("nonregular %s admitted", name)
			}
			if f, e := openNativeReadablePin(pin, st); e == nil {
				f.Close()
				pin.Close()
				t.Fatal("invalid type became readable")
			}
			pin.Close()
			continue
		}
		if err != nil {
			pin.Close()
			t.Fatal(err)
		}
		f, err := openNativeReadablePin(pin, st)
		if err != nil {
			pin.Close()
			t.Fatal(err)
		}
		b, err := io.ReadAll(f)
		f.Close()
		pin.Close()
		if err != nil || string(b) != "original" {
			t.Fatal("regular read failed")
		}
	}
	if _, err := dir.Stat(); err != nil {
		t.Fatal("caller directory handle closed")
	}
}

// Metadata-only witness. O_PATH does not invoke a character device's driver.
// No readable device descriptor is requested by this test.
func TestNativeCharacterDevicePinRefusesReadableAcquisition(t *testing.T) {
	dir, err := os.Open("/dev")
	if err != nil {
		t.Skip("host has no /dev metadata witness")
	}
	defer dir.Close()
	pin, err := openNativeLeafPinAt(int(dir.Fd()), "null")
	if err != nil {
		t.Skip("host has no /dev/null metadata witness")
	}
	defer pin.Close()
	flags, _, e := syscall.Syscall(syscall.SYS_FCNTL, pin.Fd(), syscall.F_GETFL, 0)
	if e != 0 || flags&nativeOPath == 0 {
		t.Fatal("device driver was opened instead of metadata-only pin")
	}
	st, err := nativeRegularPinStat(pin)
	if st.Mode&syscall.S_IFMT != syscall.S_IFCHR {
		t.Skip("/dev/null is not a character-device witness")
	}
	if err == nil {
		t.Fatal("character device admitted as regular")
	}
	if f, err := openNativeReadablePin(pin, st); err == nil {
		f.Close()
		t.Fatal("character device became readable")
	}
}

func TestNativeReadablePinKeepsInodeAndFirstSnapshot(t *testing.T) {
	root := t.TempDir()
	file := filepath.Join(root, "regular")
	if err := os.WriteFile(file, []byte("original"), 0600); err != nil {
		t.Fatal(err)
	}
	dir, err := os.Open(root)
	if err != nil {
		t.Fatal(err)
	}
	defer dir.Close()
	pin, err := openNativeLeafPinAt(int(dir.Fd()), "regular")
	if err != nil {
		t.Fatal(err)
	}
	defer pin.Close()
	st, err := nativeRegularPinStat(pin)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.Rename(file, file+"-held"); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(file, []byte("wrong"), 0600); err != nil {
		t.Fatal(err)
	}
	// Rename updates ctime. Take a new explicitly observed snapshot for this
	// exact-inode property; the earlier snapshot must itself be refused.
	if f, err := openNativeReadablePin(pin, st); err == nil {
		f.Close()
		t.Fatal("changed first snapshot accepted")
	}
	st, err = nativeRegularPinStat(pin)
	if err != nil {
		t.Fatal(err)
	}
	f, err := openNativeReadablePin(pin, st)
	if err != nil {
		t.Fatal(err)
	}
	b, err := io.ReadAll(f)
	f.Close()
	if err != nil || string(b) != "original" {
		t.Fatalf("read redirected by name replacement: %q %v", b, err)
	}
	if err := os.Chmod(file+"-held", 0400); err != nil {
		t.Fatal(err)
	}
	if f, err := openNativeReadablePin(pin, st); err == nil {
		f.Close()
		t.Fatal("metadata mutation reset first snapshot")
	}
}

func TestNativeLeafLookupAbsenceAndHelperFDClosure(t *testing.T) {
	root := t.TempDir()
	if err := os.WriteFile(filepath.Join(root, "regular"), []byte("original"), 0600); err != nil {
		t.Fatal(err)
	}
	dir, err := os.Open(root)
	if err != nil {
		t.Fatal(err)
	}
	defer dir.Close()
	if p, err := openNativeLeafPinAt(int(dir.Fd()), "missing"); err != syscall.ENOENT {
		if p != nil {
			p.Close()
		}
		t.Fatalf("initial missing leaf: %v", err)
	}
	var object syscall.Stat_t
	if err := syscall.Stat(filepath.Join(root, "regular"), &object); err != nil {
		t.Fatal(err)
	}
	count := func() int {
		entries, err := os.ReadDir("/proc/self/fd")
		if err != nil {
			t.Fatal(err)
		}
		n := 0
		for _, e := range entries {
			var fd int
			if _, err := fmt.Sscan(e.Name(), &fd); err != nil {
				continue
			}
			var st syscall.Stat_t
			if syscall.Fstat(fd, &st) == nil && st.Dev == object.Dev && st.Ino == object.Ino {
				n++
			}
		}
		return n
	}
	before := count()
	for n := 0; n < 20; n++ {
		if _, err := ReadNativeRegular(filepath.Join(root, "regular"), 8); err != nil {
			t.Fatal(err)
		}
		if _, err := ReadNativeRegular(filepath.Join(root, "regular"), 1); err == nil {
			t.Fatal("oversize accepted")
		}
	}
	if after := count(); after != before {
		t.Fatalf("owned fixture inode handles leaked: %d -> %d", before, after)
	}
	pin, err := openNativeLeafPinAt(int(dir.Fd()), "regular")
	if err != nil {
		t.Fatal(err)
	}
	st, err := nativeRegularPinStat(pin)
	if err != nil {
		t.Fatal(err)
	}
	pin.Close()
	if f, err := openNativeReadablePin(pin, st); err == nil {
		f.Close()
		t.Fatal("lost held pin silently became absent or readable")
	}
}
