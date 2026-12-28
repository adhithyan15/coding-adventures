//go:build linux && amd64

package source

import (
	"errors"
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
		return nil, errors.New(msgInvalidNativePin)
	}
	return f, nil
}

func nativeRegularPinStat(pin *os.File) (syscall.Stat_t, error) {
	var st syscall.Stat_t
	if pin == nil {
		return st, errors.New(msgNativePinUnavailable)
	}
	if err := syscall.Fstat(int(pin.Fd()), &st); err != nil {
		return st, err
	}
	if st.Mode&syscall.S_IFMT != syscall.S_IFREG {
		return st, errors.New(msgNativeNotRegular)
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
		return nil, errors.New(msgNativePinNotRegular)
	}
	now, err := nativeRegularPinStat(pin)
	if err != nil || !sameNativePinSnapshot(first, now) {
		return nil, errors.New(msgNativeChangedBefore)
	}
	// The host must provide trusted kernel CURRENT-PROCESS procfs. Type alone
	// does not establish that identity. This fixed internal path does not grant
	// callers permission to traverse a supplied /proc symlink or expose a new
	// host root to sandbox children. No path-based fallback is permitted.
	proc, err := syscall.Open("/proc/self/fd", nativeOPath|syscall.O_DIRECTORY|syscall.O_CLOEXEC, 0)
	if err != nil {
		return nil, wrap(msgOpenProcfsFdDir, err)
	}
	defer syscall.Close(proc)
	var fs syscall.Statfs_t
	if err := syscall.Fstatfs(proc, &fs); err != nil {
		return nil, wrap(msgStatProcfs, err)
	}
	if fs.Type != 0x9fa0 {
		return nil, errors.New(msgNeedsTrustedProcfs)
	}
	// Only this owned descriptor magic-link is intentionally followed. The
	// pin stays live, so replacing the untrusted name cannot redirect this open.
	fd, err := syscall.Openat(proc, strconv.Itoa(int(pin.Fd())), syscall.O_RDONLY|syscall.O_NONBLOCK|syscall.O_CLOEXEC, 0)
	if err != nil {
		return nil, wrap(msgOpenExactInode, err)
	}
	f := os.NewFile(uintptr(fd), "native readable source")
	if f == nil {
		syscall.Close(fd)
		return nil, errors.New(msgInvalidReadableHandle)
	}
	var after syscall.Stat_t
	if syscall.Fstat(fd, &after) != nil || !sameNativePinSnapshot(first, after) {
		f.Close()
		return nil, errors.New(msgNativeChangedDuring)
	}
	return f, nil
}
