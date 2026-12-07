// Package storageleveldbwalbatchapply composes checked LevelDB WriteBatch
// decoding and sequence admission with one atomic memtable update.
package storageleveldbwalbatchapply

import (
	"github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-sequence-span"
	"github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch"
	"github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
	"github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

// Apply validates one complete WriteBatch record and installs its operations
// as one atomic memtable batch. The caller must serialize access to memtable
// writes and reads according to the memtable package's ownership contract.
func Apply(memtable *storagelsmversionedmemtable.Memtable, wire []byte, maxOperations int, maxFieldBytes uint32) (storageleveldbsequencespan.Span, error) {
	if memtable == nil {
		return storageleveldbsequencespan.Span{}, storagelsmversionedmemtable.ErrNilMemtable
	}
	batch, err := storageleveldbwritebatch.Decode(wire, maxOperations, maxFieldBytes)
	if err != nil {
		return storageleveldbsequencespan.Span{}, err
	}
	span, err := storageleveldbsequencespan.Admit(batch.Sequence, uint64(len(batch.Operations)))
	if err != nil {
		return storageleveldbsequencespan.Span{}, err
	}
	if !span.Present {
		return span, nil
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
	if err := memtable.ApplyBatch(mutations); err != nil {
		return storageleveldbsequencespan.Span{}, err
	}
	return span, nil
}
