//go:build unix

package content_addressable_storage

import (
	"os"
	"syscall"
)

// openObjectFile opens an object path without following a trailing
// symlink (ELOOP) and without blocking on a swapped-in FIFO; callers
// fstat the descriptor and refuse non-regular files.
func openObjectFile(path string) (*os.File, error) {
	return os.OpenFile(path, os.O_RDONLY|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0)
}
