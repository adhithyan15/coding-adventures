//go:build unix

package content_addressable_storage

import "syscall"

// makeFifo creates a FIFO for the non-blocking read test.
func makeFifo(path string) error {
	return syscall.Mkfifo(path, 0o666)
}
