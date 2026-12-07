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

var (
	ErrUnpreparedBatch     = errors.New("LevelDB durable batch commit: invalid prepared value")
	ErrUnacknowledgedBatch = errors.New("LevelDB durable batch commit: token has no acknowledged append")
)

// PreparedBatch binds one owned canonical WriteBatch to the detached
// sequence-qualified memtable plan derived by decoding those exact bytes. Its
// fields are private; copying a prepared value is safe, while its zero value is
// rejected by Publish.
type PreparedBatch struct {
	wire  []byte
	apply storageleveldbwalbatchapply.PreparedApply
}

// SyncedBatch is the opaque authorization to install a PreparedBatch after its
// WAL append returned a successful Sync acknowledgement. The private bit also
// distinguishes an acknowledged empty batch from the zero value.
type SyncedBatch struct {
	apply        storageleveldbwalbatchapply.PreparedApply
	acknowledged bool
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

// Append durably appends the prepared bytes at offset. Only acknowledged Sync
// success returns a nonzero SyncedBatch token. Receipt and lower errors retain
// their exact values; every error returns the zero token.
func Append(writer storageleveldblogdurableappend.SyncWriter, offset int64, prepared PreparedBatch) (storageleveldblogdurableappend.Receipt, SyncedBatch, error) {
	if prepared.wire == nil {
		return storageleveldblogdurableappend.Receipt{Stage: storageleveldblogdurableappend.StageNoEffects}, SyncedBatch{}, ErrUnpreparedBatch
	}
	receipt, err := storageleveldblogdurableappend.Append(writer, offset, prepared.wire)
	if err != nil {
		return receipt, SyncedBatch{}, err
	}
	return receipt, SyncedBatch{apply: prepared.apply, acknowledged: true}, nil
}

// Install makes one acknowledged batch visible in the serialized memtable
// owner. It performs no I/O. The token is reusable with independent owners.
// Nil table admission precedes rejection of a zero token.
func Install(table *storagelsmversionedmemtable.Memtable, synced SyncedBatch) error {
	if table == nil {
		return storagelsmversionedmemtable.ErrNilMemtable
	}
	if !synced.acknowledged {
		return ErrUnacknowledgedBatch
	}
	_, err := storageleveldbwalbatchapply.InstallPrepared(table, synced.apply)
	return err
}

// Publish is the synchronous convenience path: it checks the table before
// any I/O, then composes Append and Install without repeating mutation
// admission. The exact durable append receipt and lower error are returned.
func Publish(writer storageleveldblogdurableappend.SyncWriter, offset int64, table *storagelsmversionedmemtable.Memtable, prepared PreparedBatch) (storageleveldblogdurableappend.Receipt, error) {
	if table == nil {
		return storageleveldblogdurableappend.Receipt{Stage: storageleveldblogdurableappend.StageNoEffects}, storagelsmversionedmemtable.ErrNilMemtable
	}
	receipt, synced, err := Append(writer, offset, prepared)
	if err != nil {
		return receipt, err
	}
	if err := Install(table, synced); err != nil {
		return receipt, err
	}
	return receipt, nil
}
