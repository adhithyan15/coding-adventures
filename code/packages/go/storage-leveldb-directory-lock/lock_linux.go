//go:build linux

package storageleveldbdirectorylock

import (
	"errors"
	"io"
	"os"
	"syscall"
)

// F_OFD_SETLK is Linux fcntl command 37; a zero-length lock extends to EOF.
const fOFDSetLK = 37

func acquirePlatform(root *os.Root) (Lease, error) {
	file, err := root.OpenFile("LOCK", os.O_RDWR|os.O_CREATE|syscall.O_NONBLOCK, 0644)
	if err != nil {
		return Lease{}, err
	}
	info, err := file.Stat()
	if err != nil {
		_ = file.Close()
		return Lease{}, err
	}
	if !info.Mode().IsRegular() {
		_ = file.Close()
		return Lease{}, ErrNotRegular
	}
	flock := syscall.Flock_t{Type: syscall.F_WRLCK, Whence: int16(io.SeekStart), Start: 0, Len: 0}
	if err := syscall.FcntlFlock(file.Fd(), fOFDSetLK, &flock); err != nil {
		_ = file.Close()
		if errors.Is(err, syscall.EAGAIN) || errors.Is(err, syscall.EACCES) {
			return Lease{}, &BusyError{cause: err}
		}
		return Lease{}, err
	}
	return Lease{state: &leaseState{file: file}}, nil
}
