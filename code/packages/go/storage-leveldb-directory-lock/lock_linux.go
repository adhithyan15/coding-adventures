//go:build linux

package storageleveldbdirectorylock

import (
	"errors"
	"io"
	"io/fs"
	"os"
	"syscall"
)

// F_OFD_SETLK is Linux fcntl command 37; a zero-length lock extends to EOF.
const fOFDSetLK = 37

// linuxAcquisitionFile is the only place the acquisition seam sees the native
// os.File. Its lock method owns raw descriptor access; common state-machine
// code and test fakes do not receive or invent file descriptors.
type linuxAcquisitionFile struct{ file *os.File }

func (file *linuxAcquisitionFile) Stat() (fs.FileInfo, error) { return file.file.Stat() }
func (file *linuxAcquisitionFile) Close() error               { return file.file.Close() }

func (file *linuxAcquisitionFile) acquireLock() error {
	flock := syscall.Flock_t{Type: syscall.F_WRLCK, Whence: int16(io.SeekStart), Start: 0, Len: 0}
	if err := syscall.FcntlFlock(file.file.Fd(), fOFDSetLK, &flock); err != nil {
		if errors.Is(err, syscall.EAGAIN) || errors.Is(err, syscall.EACCES) {
			return &BusyError{cause: err}
		}
		return err
	}
	return nil
}

func acquirePlatformWithReceipt(root *os.Root) (Lease, AcquisitionReceipt, error) {
	return acquireWithLifecycle(root, acquisitionLifecycle{
		open: func(root *os.Root) (acquisitionFile, error) {
			file, err := root.OpenFile("LOCK", os.O_RDWR|os.O_CREATE|syscall.O_NONBLOCK, 0644)
			if file == nil {
				return nil, err
			}
			return &linuxAcquisitionFile{file: file}, err
		},
		stat: func(file acquisitionFile) (fs.FileInfo, error) {
			return file.Stat()
		},
		lock: func(file acquisitionFile) error {
			return file.acquireLock()
		},
		close: func(file acquisitionFile) error { return file.Close() },
	})
}
