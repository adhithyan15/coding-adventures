// Package storagesstreadtable opens a checked SST index and reads one data
// block only when a separator lower-bound candidate exists.
package storagesstreadtable

import (
	"errors"
	"io"

	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
	storagesstindexsearch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-index-search"
	storagesstopendatablock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-data-block"
	storagesstopenindex "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-index"
	storagesstrestartblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block"
)

var ErrUnopenedTable = errors.New("SST read table: table is not open")

// Table retains the ReaderAt, checked data handles, metadata bound, and
// immutable comparator index. Its zero value is unopened.
type Table struct {
	reader        io.ReaderAt
	search        storagesstindexsearch.Index
	handles       []storagesstblockhandle.Handle
	metadataStart int64
}

// Open validates the table footer and index before admitting its separators.
// Data extents remain unread until SeekBlock selects a candidate. The caller
// keeps the ReaderAt's backing bytes stable for the Table's lifetime. Shared
// concurrent queries require a concurrency-safe ReaderAt and comparator.
func Open(reader io.ReaderAt, fileSize int64, compare storagesstindexsearch.Comparator) (Table, error) {
	if compare == nil {
		return Table{}, storagesstindexsearch.ErrMissingComparator
	}
	openedIndex, err := storagesstopenindex.Open(reader, fileSize)
	if err != nil {
		return Table{}, err
	}
	keys := make([][]byte, len(openedIndex.Entries))
	handles := make([]storagesstblockhandle.Handle, len(openedIndex.Entries))
	trailerWidth, err := storagesstblocktrailer.FramedSize(0)
	if err != nil {
		return Table{}, err
	}
	for i, entry := range openedIndex.Entries {
		keys[i] = entry.Key
		handles[i] = storagesstblockhandle.Handle{
			Offset: uint64(entry.Extent.Offset),
			Size:   uint64(entry.Extent.Length) - trailerWidth,
		}
	}
	search, err := storagesstindexsearch.New(keys, compare)
	if err != nil {
		return Table{}, err
	}
	return Table{
		reader:        reader,
		search:        search,
		handles:       handles,
		metadataStart: openedIndex.Directory.Metaindex.Offset,
	}, nil
}

// SeekBlock returns the checked data block for the first separator that is
// greater than or equal to key. A missing candidate performs no data read.
// A zero Table returns ErrUnopenedTable.
func (table Table) SeekBlock(key []byte) (storagesstrestartblock.Block, bool, error) {
	if table.reader == nil {
		return storagesstrestartblock.Block{}, false, ErrUnopenedTable
	}
	position, found, err := table.search.LowerBound(key)
	if err != nil {
		return storagesstrestartblock.Block{}, false, err
	}
	if !found {
		return storagesstrestartblock.Block{}, false, nil
	}
	block, err := storagesstopendatablock.Open(table.reader, table.handles[position], table.metadataStart)
	if err != nil {
		return storagesstrestartblock.Block{}, false, err
	}
	return block, true, nil
}
