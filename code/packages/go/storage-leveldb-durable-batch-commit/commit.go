// Package storageleveldbdurablebatchcommit prepares one WriteBatch as matching
// canonical WAL bytes and immutable memtable mutations, then publishes memory
// only after the WAL append has been synced successfully.
package storageleveldbdurablebatchcommit

import (
	"errors"

	storageleveldblogdurableappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append"
	storageleveldbsequencespan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-sequence-span"
	storageleveldbwalbatchapply "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-batch-apply"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
	storageleveldbwritebatch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

var ErrUnpreparedBatch = errors.New("LevelDB durable batch commit: invalid prepared value")

// PreparedBatch binds one owned canonical WriteBatch to the detached
// sequence-qualified memtable plan derived by decoding those exact bytes. Its
// fields are private; copying a prepared value is safe, while its zero value is
// rejected by Publish.
type PreparedBatch struct {
	wire  []byte
	apply storageleveldbwalbatchapply.PreparedApply
}

// Span returns the immutable sequence interval admitted during preparation.
// An empty prepared batch has an absent span.
func (prepared PreparedBatch) Span() storageleveldbsequencespan.Span {
	return prepared.apply.Span()
}

// Prepare encodes operations at the caller-selected firstSequence under the
// recovery byte limits, then derives the sequence-qualified detached mutation
// plan from those exact owned bytes. Operation and field buffers must remain
// stable for this synchronous call; later caller mutation cannot affect the
// prepared value.
func Prepare(firstSequence uint64, operations []storageleveldbwritebatch.Operation, limits storageleveldbwalfilerecovery.Limits) (PreparedBatch, error) {
	batch := storageleveldbwritebatch.Batch{Sequence: firstSequence, Operations: operations}
	wire, err := storageleveldbwritebatch.EncodeBounded(batch, limits.MaxOperations, limits.MaxFieldBytes, limits.MaxRecordBytes)
	if err != nil {
		return PreparedBatch{}, err
	}
	apply, err := storageleveldbwalbatchapply.Prepare(wire, limits.MaxOperations, limits.MaxFieldBytes)
	if err != nil {
		return PreparedBatch{}, err
	}
	return PreparedBatch{wire: wire, apply: apply}, nil
}

// Publish durably appends the prepared bytes at offset, then installs their
// matching prepared mutations into the serialized memtable owner. It refuses
// a nil table or zero PreparedBatch before any physical write. The returned
// append receipt is exact even on error; all lower errors are returned
// unchanged. A successful return means the batch is both durable and applied.
func Publish(writer storageleveldblogdurableappend.SyncWriter, offset int64, table *storagelsmversionedmemtable.Memtable, prepared PreparedBatch) (storageleveldblogdurableappend.Receipt, error) {
	if table == nil {
		return storageleveldblogdurableappend.Receipt{Stage: storageleveldblogdurableappend.StageNoEffects}, storagelsmversionedmemtable.ErrNilMemtable
	}
	if prepared.wire == nil {
		return storageleveldblogdurableappend.Receipt{Stage: storageleveldblogdurableappend.StageNoEffects}, ErrUnpreparedBatch
	}
	receipt, err := storageleveldblogdurableappend.Append(writer, offset, prepared.wire)
	if err != nil {
		return receipt, err
	}
	if _, err := storageleveldbwalbatchapply.InstallPrepared(table, prepared.apply); err != nil {
		return receipt, err
	}
	return receipt, nil
}
