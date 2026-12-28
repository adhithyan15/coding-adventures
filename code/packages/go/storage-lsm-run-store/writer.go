package storagelsmrunstore

import (
	"io"

	orderedrun "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-ordered-run"
	memtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

// Writer appends one ordered run. It is owned by its Store and must not be
// copied or used concurrently. Append input is borrowed only for that call.
type Writer struct {
	owner    *storeState
	id       ID
	record   *runRecord
	file     io.WriteCloser
	codec    *orderedrun.Writer
	firstErr error
	closeErr error
	closed   bool
	aborted  bool
	finished bool
	receipt  RunReceipt
}

// ID returns the opaque identifier consumed by Store.Begin, including when a
// later Append or Finish fails and the caller needs explicit cleanup.
func (writer *Writer) ID() ID {
	if writer == nil {
		return 0
	}
	return writer.id
}

// Append encodes one entry. After Store.Close it returns ErrStoreClosed. While
// the Store remains open, the first Append refusal is sticky. After successful
// Finish it returns the codec's ErrWriterFinished; after Abort it returns
// ErrWriterClosed. An aborted run remains charged and known-owned until explicit
// Remove succeeds.
func (writer *Writer) Append(entry memtable.Entry) error {
	if writer == nil {
		return ErrWriterClosed
	}
	if writer.owner == nil {
		return ErrWriterClosed
	}
	if writer.owner.closed {
		return ErrStoreClosed
	}
	if writer.firstErr != nil {
		return writer.firstErr
	}
	if writer.finished {
		return orderedrun.ErrWriterFinished
	}
	if writer.aborted || writer.closed || writer.codec == nil {
		return ErrWriterClosed
	}
	if err := writer.codec.Append(entry); err != nil {
		writer.firstErr = err
		return err
	}
	return nil
}

// Finish writes the codec footer, closes the file exactly once, and seals the
// ID only when both operations succeed. An earlier Append error takes
// precedence over the footer/close result; otherwise the first Finish or Close
// error is returned. It returns a receipt even on failure so the caller can
// distinguish a sealed run from a known-owned partial file. After Store.Close,
// Finish returns ErrWriterClosed unless it had already finished.
func (writer *Writer) Finish() (RunReceipt, error) {
	if writer == nil {
		return RunReceipt{}, ErrWriterClosed
	}
	if writer.finished {
		return writer.receipt, writer.firstErr
	}
	if writer.owner == nil || writer.owner.closed {
		return writer.receipt, ErrWriterClosed
	}
	if writer.aborted || writer.closed || writer.codec == nil {
		if writer.firstErr != nil {
			return writer.receipt, writer.firstErr
		}
		return writer.receipt, ErrWriterClosed
	}
	primary := writer.firstErr
	var codecReceipt orderedrun.Receipt
	if primary == nil {
		codecReceipt, primary = writer.codec.Finish()
	}
	closeErr := writer.closeFile()
	if primary == nil {
		primary = closeErr
	}
	writer.finished = true
	writer.firstErr = primary
	writer.closeErr = closeErr
	writer.record.writer = nil
	writer.owner.active = nil
	writer.receipt = RunReceipt{ID: writer.id, Run: codecReceipt, CleanupError: closeErr}
	if primary == nil {
		writer.record.state = runSealed
		writer.record.receipt = codecReceipt
		writer.owner.retained -= writer.record.reservation - codecReceipt.FileBytes
		writer.record.reservation = codecReceipt.FileBytes
		writer.receipt.Sealed = true
	} else {
		writer.record.state = runOwnedUnsealed
	}
	return writer.receipt, primary
}

// Abort closes an unfinished run exactly once without writing its footer.
// The known-created ID remains unsealed and charged until Store.Remove succeeds.
// A prior Append error remains the returned primary error; CleanupError retains
// a later close error. Abort after a successful Finish is an idempotent no-op
// and never changes the sealed receipt. Store.Close aborts its active writer.
// A later Abort returns that writer's prior Append error or recorded close
// result, including nil after a clean close, and performs no further I/O.
func (writer *Writer) Abort() error {
	if writer == nil {
		return ErrWriterClosed
	}
	if writer.finished || writer.aborted {
		if writer.firstErr != nil {
			return writer.firstErr
		}
		return writer.closeErr
	}
	if writer.owner == nil {
		return ErrWriterClosed
	}
	if writer.owner.closed {
		if writer.firstErr != nil {
			return writer.firstErr
		}
		if writer.closeErr != nil {
			return writer.closeErr
		}
		return ErrStoreClosed
	}
	primary := writer.firstErr
	closeErr := writer.closeFile()
	if primary == nil {
		primary = closeErr
	}
	writer.firstErr = primary
	writer.aborted = true
	writer.record.writer = nil
	writer.record.state = runOwnedUnsealed
	writer.owner.active = nil
	return primary
}

// CleanupError reports a Close error separately when Append or codec work had
// already failed before Finish or Abort.
func (writer *Writer) CleanupError() error {
	if writer == nil {
		return nil
	}
	return writer.closeErr
}

func (writer *Writer) closeFile() error {
	if writer.closed {
		return writer.closeErr
	}
	writer.closed = true
	writer.codec = nil
	if writer.file == nil {
		return nil
	}
	file := writer.file
	writer.file = nil
	writer.closeErr = file.Close()
	return writer.closeErr
}
