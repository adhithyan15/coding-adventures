// Package storagesstindexcoverage verifies that each checked SST separator
// covers its indexed block and leaves the next block uncovered.
package storagesstindexcoverage

import (
	"errors"
	"io"

	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocklowerbound "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-lower-bound"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
	storagesstindexsearch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-index-search"
	storagesstopendatablock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-data-block"
	storagesstopenindex "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-index"
)

var (
	// ErrEmptyIndexedBlock reports an index entry that points to a valid empty block.
	ErrEmptyIndexedBlock = errors.New("SST index coverage: indexed data block is empty")
	// ErrSeparatorBeforeBlock reports a separator less than its own block's last key.
	ErrSeparatorBeforeBlock = errors.New("SST index coverage: separator precedes its block's last key")
	// ErrSeparatorCoversNextBlock reports a prior separator not strictly less than
	// the following block's first key.
	ErrSeparatorCoversNextBlock = errors.New("SST index coverage: separator covers the next block")
)

// Verify checks each data block against its own separator and then against the
// preceding separator. The source and comparator must remain stable during the
// call. It borrows but never closes source and reads every indexed data frame
// exactly once after admitting the complete index separator order.
func Verify(source io.ReaderAt, extent int64, compare storagesstindexsearch.Comparator) error {
	if compare == nil {
		return storagesstindexsearch.ErrMissingComparator
	}
	index, err := storagesstopenindex.Open(source, extent)
	if err != nil {
		return err
	}
	separators := make([][]byte, len(index.Entries))
	for position := range index.Entries {
		separators[position] = index.Entries[position].Key
	}
	if _, err := storagesstindexsearch.New(separators, compare); err != nil {
		return err
	}
	trailerWidth, err := storagesstblocktrailer.FramedSize(0)
	if err != nil {
		return err
	}
	var previousSeparator []byte
	for position, indexed := range index.Entries {
		// OpenIndex has already checked the signed extent and its five-byte frame.
		handle := storagesstblockhandle.Handle{
			Offset: uint64(indexed.Extent.Offset),
			Size:   uint64(indexed.Extent.Length) - trailerWidth,
		}
		block, err := storagesstopendatablock.Open(source, handle, index.Directory.Metaindex.Offset)
		if err != nil {
			return err
		}
		bounds, found, err := storagesstblocklowerbound.KeyBounds(block, storagesstblocklowerbound.Comparator(compare))
		if err != nil {
			return err
		}
		if !found {
			return ErrEmptyIndexedBlock
		}
		order, err := compare(bounds.Last, indexed.Key)
		if err != nil {
			return err
		}
		if order > 0 {
			return ErrSeparatorBeforeBlock
		}
		if position > 0 {
			order, err = compare(previousSeparator, bounds.First)
			if err != nil {
				return err
			}
			if order >= 0 {
				return ErrSeparatorCoversNextBlock
			}
		}
		previousSeparator = indexed.Key
	}
	return nil
}
