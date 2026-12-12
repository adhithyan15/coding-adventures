// Package storageleveldbwalbatchapply composes checked LevelDB WriteBatch
// decoding and sequence admission with prepared versioned memtable updates.
package storageleveldbwalbatchapply

import (
	storageleveldbsequencespan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-sequence-span"
	storageleveldbwritebatch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch"
	storagelsminternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

// PreparedApply is an opaque, detached plan for one decoded WriteBatch. Its
// admitted span and prepared mutations are immutable and may be copied or
// installed into independent memtables.
type PreparedApply struct {
	span  storageleveldbsequencespan.Span
	batch storagelsmversionedmemtable.PreparedBatch
}

// Span returns the sequence range admitted for this plan. Empty batches have
// an absent span. No mutation or table state is exposed.
func (prepared PreparedApply) Span() storageleveldbsequencespan.Span {
	return prepared.span
}

// Prepare decodes and admits a complete WriteBatch, projects its operations
// to consecutive internal-key mutations, and owns those mutations without
// reading or changing a memtable.
func Prepare(wire []byte, maxOperations int, maxFieldBytes uint32) (PreparedApply, error) {
	batch, err := storageleveldbwritebatch.Decode(wire, maxOperations, maxFieldBytes)
	if err != nil {
		return PreparedApply{}, err
	}
	span, err := storageleveldbsequencespan.Admit(batch.Sequence, uint64(len(batch.Operations)))
	if err != nil {
		return PreparedApply{}, err
	}
	if !span.Present {
		return PreparedApply{span: span}, nil
	}

	mutations := make([]storagelsmversionedmemtable.Mutation, len(batch.Operations))
	for index, operation := range batch.Operations {
		kind := storagelsminternalkey.KindValue
		if operation.Kind == storageleveldbwritebatch.Delete {
			kind = storagelsminternalkey.KindDeletion
		}
		mutations[index] = storagelsmversionedmemtable.Mutation{
			UserKey:  operation.Key,
			Value:    operation.Value,
			Sequence: span.First + uint64(index),
			Kind:     kind,
		}
	}
	prepared, err := storagelsmversionedmemtable.PrepareBatch(mutations)
	if err != nil {
		return PreparedApply{}, err
	}
	return PreparedApply{span: span, batch: prepared}, nil
}

// InstallPrepared installs an admitted plan into the serialized memtable
// owner without repeating wire, sequence, or mutation validation. The zero
// value and plans for empty batches are no-op installs.
func InstallPrepared(memtable *storagelsmversionedmemtable.Memtable, prepared PreparedApply) (storageleveldbsequencespan.Span, error) {
	if err := memtable.InstallPrepared(prepared.batch); err != nil {
		return storageleveldbsequencespan.Span{}, err
	}
	return prepared.span, nil
}

// Apply validates one complete WriteBatch record and installs its operations
// as one atomic memtable batch. A nil memtable is rejected before the wire is
// inspected. The caller must serialize access to memtable writes and reads
// according to the memtable package's ownership contract.
func Apply(memtable *storagelsmversionedmemtable.Memtable, wire []byte, maxOperations int, maxFieldBytes uint32) (storageleveldbsequencespan.Span, error) {
	if memtable == nil {
		return storageleveldbsequencespan.Span{}, storagelsmversionedmemtable.ErrNilMemtable
	}
	prepared, err := Prepare(wire, maxOperations, maxFieldBytes)
	if err != nil {
		return storageleveldbsequencespan.Span{}, err
	}
	return InstallPrepared(memtable, prepared)
}
