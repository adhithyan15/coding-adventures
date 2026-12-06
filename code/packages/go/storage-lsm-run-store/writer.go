package storagelsmrunstore

import (
	"io"

	orderedrun "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-ordered-run"
	memtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

// Writer appends one ordered run. It is owned by its Store and must not be
// copied or used concurrently. Append input is borrowed only for that call.
type Writer struct {
	store    *Store
	id       ID
	record   *runRecord
	file     io.WriteCloser
	codec    *orderedrun.Writer
	firstErr error
	closeErr error
	closed   bool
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

// Append encodes one entry. The codec's first refusal is sticky. A failed run
// remains charged and known-owned until explicit Remove succeeds.
func (writer *Writer) Append(entry memtable.Entry) error {
	if writer == nil {
		return ErrWriterClosed
	}
	if writer.store == nil {
		return ErrWriterClosed
	}
	if writer.store.closed {
		return ErrStoreClosed
	}
	if writer.firstErr != nil {
		return writer.firstErr
	}
	if writer.finished {
		return orderedrun.ErrWriterFinished
	}
	if writer.closed || writer.codec == nil {
		return ErrWriterClosed
	}
	if err := writer.codec.Append(entry); err != nil {
		writer.firstErr = err
		return err
	}
	return nil
}

// Finish writes the codec footer, closes the file exactly once, and seals the
// ID only when both operations succeed. It returns a receipt even on failure
// so the caller can distinguish a sealed run from a known-owned partial file.
func (writer *Writer) Finish() (RunReceipt, error) {
	if writer == nil {
		return RunReceipt{}, ErrWriterClosed
	}
	if writer.finished {
		return writer.receipt, writer.firstErr
	}
	if writer.closed || writer.store == nil || writer.codec == nil || writer.store.closed {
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
	writer.store.active = nil
	writer.receipt = RunReceipt{ID: writer.id, Run: codecReceipt, CleanupError: closeErr}
	if primary == nil {
		writer.record.state = runSealed
		writer.record.receipt = codecReceipt
		writer.store.retained -= writer.record.reservation - codecReceipt.FileBytes
		writer.record.reservation = codecReceipt.FileBytes
		writer.receipt.Sealed = true
	} else {
		writer.record.state = runOwnedUnsealed
	}
	return writer.receipt, primary
}

// CleanupError reports an underlying Close error separately when Finish had
// an earlier append or codec failure.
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
