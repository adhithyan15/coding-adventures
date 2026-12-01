//go:build linux && amd64

package source

import (
	"fmt"
	"io"
	"os"
	"path"
	"strings"
	"syscall"
	"unicode"
	"unicode/utf8"
)

// ReadNativeRegular reads one absolute caller-pinned executable through a
// descriptor-rooted no-follow walk. The leaf is opened nonblocking before its
// type is inspected, and its identity/metadata must remain stable through the
// bounded read.
func ReadNativeRegular(name string, max int64) ([]byte, error) {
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
	fd, err := syscall.Openat(parent, parts[len(parts)-1], syscall.O_RDONLY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0)
	if err != nil {
		return nil, fmt.Errorf("open pin: %w", err)
	}
	f := os.NewFile(uintptr(fd), name)
	defer f.Close()
	var before syscall.Stat_t
	if err := syscall.Fstat(fd, &before); err != nil {
		return nil, err
	}
	if before.Mode&syscall.S_IFMT != syscall.S_IFREG {
		return nil, fmt.Errorf("pin is not a regular file")
	}
	if before.Size > max {
		return nil, fmt.Errorf("pin exceeds %d bytes", max)
	}
	b, err := io.ReadAll(io.LimitReader(f, max+1))
	if err != nil {
		return nil, err
	}
	if int64(len(b)) > max {
		return nil, fmt.Errorf("pin exceeds %d bytes", max)
	}
	var after syscall.Stat_t
	if err := syscall.Fstat(fd, &after); err != nil {
		return nil, err
	}
	if before.Dev != after.Dev || before.Ino != after.Ino || before.Size != after.Size || before.Mtim != after.Mtim || before.Ctim != after.Ctim {
		return nil, fmt.Errorf("pin changed while being read")
	}
	return b, nil
}
