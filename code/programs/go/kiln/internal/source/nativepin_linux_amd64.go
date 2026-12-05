//go:build linux && amd64

package source

import (
	"fmt"
	"os"
	"strconv"
	"syscall"
)

// Linux UAPI O_PATH is omitted by Go's frozen syscall package on amd64.
// A metadata-only pin never invokes a leaf device driver's open operation.
const nativeOPath = 0x200000
const nativeLeafPinFlags = nativeOPath | syscall.O_NOFOLLOW | syscall.O_CLOEXEC

// openNativeLeafPinAt performs ONLY the initial leaf lookup. In particular,
// ENOENT here can mean an absent optional control; callers must never interpret
// a later stat/procfs/readable-reopen failure as optional absence.
func openNativeLeafPinAt(parent int, name string) (*os.File, error) {
	fd, err := syscall.Openat(parent, name, nativeLeafPinFlags, 0)
	if err != nil {
		return nil, err
	}
	f := os.NewFile(uintptr(fd), "native source pin")
	if f == nil {
		syscall.Close(fd)
		return nil, fmt.Errorf("invalid native source pin")
	}
	return f, nil
}

func nativeRegularPinStat(pin *os.File) (syscall.Stat_t, error) {
	var st syscall.Stat_t
	if pin == nil {
		return st, fmt.Errorf("native source pin is unavailable")
	}
	if err := syscall.Fstat(int(pin.Fd()), &st); err != nil {
		return st, err
	}
	if st.Mode&syscall.S_IFMT != syscall.S_IFREG {
		return st, fmt.Errorf("native source is not a regular file")
	}
	return st, nil
}

func sameNativePinSnapshot(a, b syscall.Stat_t) bool {
	// atime can change because of our own read; padding is not source metadata.
	return a.Dev == b.Dev && a.Ino == b.Ino && a.Mode == b.Mode && a.Size == b.Size && a.Mtim == b.Mtim && a.Ctim == b.Ctim
}

// openNativeReadablePin requires the caller's still-held REGULAR pin and first
// snapshot. The caller checks its expected inventory identity and size BEFORE
// this call. It owns the pin; the returned readable file is separately owned.
func openNativeReadablePin(pin *os.File, first syscall.Stat_t) (*os.File, error) {
	if first.Mode&syscall.S_IFMT != syscall.S_IFREG {
		return nil, fmt.Errorf("native pin is not regular")
	}
	now, err := nativeRegularPinStat(pin)
	if err != nil || !sameNativePinSnapshot(first, now) {
		return nil, fmt.Errorf("native source changed before readable acquisition")
	}
	// The host must provide trusted kernel CURRENT-PROCESS procfs. Type alone
	// does not establish that identity. This fixed internal path does not grant
	// callers permission to traverse a supplied /proc symlink or expose a new
	// host root to sandbox children. No path-based fallback is permitted.
	proc, err := syscall.Open("/proc/self/fd", nativeOPath|syscall.O_DIRECTORY|syscall.O_CLOEXEC, 0)
	if err != nil {
		return nil, fmt.Errorf("open trusted procfs descriptor directory: %w", err)
	}
	defer syscall.Close(proc)
	var fs syscall.Statfs_t
	if err := syscall.Fstatfs(proc, &fs); err != nil {
		return nil, fmt.Errorf("stat trusted procfs: %w", err)
	}
	if fs.Type != 0x9fa0 {
		return nil, fmt.Errorf("native admission requires trusted current-process procfs")
	}
	// Only this owned descriptor magic-link is intentionally followed. The
	// pin stays live, so replacing the untrusted name cannot redirect this open.
	fd, err := syscall.Openat(proc, strconv.Itoa(int(pin.Fd())), syscall.O_RDONLY|syscall.O_NONBLOCK|syscall.O_CLOEXEC, 0)
	if err != nil {
		return nil, fmt.Errorf("open exact native regular inode: %w", err)
	}
	f := os.NewFile(uintptr(fd), "native readable source")
	if f == nil {
		syscall.Close(fd)
		return nil, fmt.Errorf("invalid native readable handle")
	}
	var after syscall.Stat_t
	if syscall.Fstat(fd, &after) != nil || !sameNativePinSnapshot(first, after) {
		f.Close()
		return nil, fmt.Errorf("native source changed during readable acquisition")
	}
	return f, nil
}
