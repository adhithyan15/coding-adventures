//go:build linux && amd64

package source

import (
	"fmt"
	"io"
	"path"
	"strings"
	"syscall"
	"unicode"
	"unicode/utf8"
)

// ReadNativeRegular reads one absolute caller-pinned executable through a
// descriptor-rooted no-follow walk. Pin and admit the regular leaf before any
// readable open; acquire that exact inode and retain its first snapshot through
// the bounded read. An invalid device/FIFO is never driver-opened for reading.
func ReadNativeRegular(name string, max int64) ([]byte, error) {
	if max < 0 || max == 1<<63-1 {
		return nil, fmt.Errorf("invalid native read limit")
	}
	if !path.IsAbs(name) || path.Clean(name) != name || !utf8.ValidString(name) {
		return nil, fmt.Errorf("pin path must be clean, absolute UTF-8")
	}
	for _, r := range name {
		if unicode.IsControl(r) {
			return nil, fmt.Errorf("pin path contains a control character")
		}
	}
	parts := strings.Split(strings.TrimPrefix(name, "/"), "/")
	if len(parts) == 0 || parts[len(parts)-1] == "" {
		return nil, fmt.Errorf("pin path has no file name")
	}
	for _, part := range parts {
		if part == "" || part == "." || part == ".." {
			return nil, fmt.Errorf("pin path is not normalized")
		}
	}
	parent, err := syscall.Open("/", syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC, 0)
	if err != nil {
		return nil, err
	}
	defer func() {
		if parent >= 0 {
			syscall.Close(parent)
		}
	}()
	for _, component := range parts[:len(parts)-1] {
		next, e := syscall.Openat(parent, component, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
		if e != nil {
			return nil, fmt.Errorf("open pin ancestor: %w", e)
		}
		syscall.Close(parent)
		parent = next
	}
	pin, err := openNativeLeafPinAt(parent, parts[len(parts)-1])
	if err != nil {
		return nil, fmt.Errorf("open pin: %w", err)
	}
	defer pin.Close()
	before, err := nativeRegularPinStat(pin)
	if err != nil {
		return nil, err
	}
	if before.Size < 0 || before.Size > max {
		return nil, fmt.Errorf("pin exceeds %d bytes", max)
	}
	f, err := openNativeReadablePin(pin, before)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	b, err := io.ReadAll(io.LimitReader(f, max+1))
	if err != nil {
		return nil, err
	}
	if int64(len(b)) > max {
		return nil, fmt.Errorf("pin exceeds %d bytes", max)
	}
	var after syscall.Stat_t
	if err := syscall.Fstat(int(f.Fd()), &after); err != nil {
		return nil, err
	}
	if !sameNativePinSnapshot(before, after) {
		return nil, fmt.Errorf("pin changed while being read")
	}
	return b, nil
}
