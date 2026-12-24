package storagelsmrunstore

import (
	"io"

	orderedrun "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-ordered-run"
	memtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

// RunReader verifies one sealed run incrementally. Callers must read through
// successful EOF before treating the full run as verified. Close may be used
// early to release the one reader slot.
type RunReader struct {
	owner      *storeState
	id         ID
	record     *runRecord
	file       ReadAtCloser
	codec      *orderedrun.Reader
	terminal   error
	cleanupErr error
	verified   bool
	closed     bool
	receipt    orderedrun.Receipt
}

// Next returns the next detached entry. The final EOF is successful only when
// the codec has verified the extent and its receipt equals the sealed receipt.
func (reader *RunReader) Next() (memtable.Entry, bool, error) {
	if reader == nil {
		return memtable.Entry{}, false, ErrReaderClosed
	}
	if reader.terminal != nil {
		return memtable.Entry{}, false, reader.terminal
	}
	if reader.verified {
		return memtable.Entry{}, false, nil
	}
	if reader.closed || reader.codec == nil {
		return memtable.Entry{}, false, ErrReaderClosed
	}
	entry, more, err := reader.codec.Next()
	if err != nil {
		return memtable.Entry{}, false, reader.fail(err)
	}
	if more {
		return entry, true, nil
	}
	actual, ok := reader.codec.Verified()
	if !ok {
		return memtable.Entry{}, false, reader.fail(ErrReceiptMismatch)
	}
	if !sameReceipt(actual, reader.record.receipt) {
		reader.terminal = ErrReceiptMismatch
		reader.receipt = actual
		_ = reader.closeFile()
		return memtable.Entry{}, false, ErrReceiptMismatch
	}
	reader.receipt = actual
	if err := reader.closeFile(); err != nil {
		return memtable.Entry{}, false, reader.fail(err)
	}
	reader.verified = true
	return memtable.Entry{}, false, nil
}

// Verified reports the detached codec receipt only after successful EOF and
// equality with the store's sealed receipt. It remains available after Close.
func (reader *RunReader) Verified() (orderedrun.Receipt, bool) {
	if reader == nil || !reader.verified || reader.terminal == ErrReceiptMismatch {
		return orderedrun.Receipt{}, false
	}
	return reader.receipt, true
}

// CleanupError reports a file-close failure that followed an earlier read
// failure. When Close itself is the first failure, it is returned directly.
func (reader *RunReader) CleanupError() error {
	if reader == nil {
		return nil
	}
	return reader.cleanupErr
}

// Close releases this reader exactly once. It is safe after EOF or a read error.
func (reader *RunReader) Close() error {
	if reader == nil {
		return nil
	}
	if reader.closed {
		return reader.cleanupErr
	}
	return reader.closeFile()
}

func (reader *RunReader) fail(err error) error {
	reader.terminal = err
	closeErr := reader.closeFile()
	if closeErr != nil && reader.cleanupErr == nil {
		reader.cleanupErr = closeErr
	}
	return err
}

func (reader *RunReader) closeFile() error {
	if reader.closed {
		return reader.cleanupErr
	}
	reader.closed = true
	reader.codec = nil
	if reader.owner != nil {
		delete(reader.owner.readers, reader.id)
	}
	if reader.file == nil {
		return nil
	}
	file := reader.file
	reader.file = nil
	err := file.Close()
	if err != nil {
		reader.cleanupErr = err
	}
	return err
}

func sameReceipt(left, right orderedrun.Receipt) bool { return left == right }

var _ io.Closer = (*RunReader)(nil)
