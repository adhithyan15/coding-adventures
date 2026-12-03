// Package storagesstreadtable opens a checked SST index and reads one data
// block only when a separator lower-bound candidate exists.
package storagesstreadtable

import (
	"errors"
	"io"

	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocklowerbound "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-lower-bound"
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
	compare       storagesstindexsearch.Comparator
	handles       []storagesstblockhandle.Handle
	metadataStart int64
}

// Open validates the table footer and index before admitting its separators.
// Data extents remain unread until SeekBlock selects a candidate. The caller
// keeps the ReaderAt's backing bytes stable for the Table's lifetime. Shared
// concurrent queries require a concurrency-safe ReaderAt and comparator.
// For Get's absent result to mean a file-wide miss, each nonfinal index
// separator must compare at least equal to the final key in its block and
// strictly less than the first key in the following block. The last separator
// must compare at least equal to its block's final key. Open validates
// separator ordering but does not compare separators with data-block contents.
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
		compare:       compare,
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
	block, err := table.readBlock(position)
	if err != nil {
		return storagesstrestartblock.Block{}, false, err
	}
	return block, true, nil
}

// LowerBound returns the first checked entry whose key compares greater than
// or equal to key across the entire table. It reads the separator candidate
// and, only when the key lies after that block's final key, its immediate
// successor. A query beyond the final separator performs no data read. The
// backing table view must remain stable and must have passed separator
// coverage verification, such as storage-sst-index-coverage.Verify. Open
// checks the index format and order but does not establish data coverage.
// Comparator, index, block, and reader failures are preserved unchanged.
func (table Table) LowerBound(key []byte) (storagesstrestartblock.Entry, bool, error) {
	if table.reader == nil {
		return storagesstrestartblock.Entry{}, false, ErrUnopenedTable
	}
	position, found, err := table.search.LowerBound(key)
	if err != nil || !found {
		return storagesstrestartblock.Entry{}, false, err
	}
	block, err := table.readBlock(position)
	if err != nil {
		return storagesstrestartblock.Entry{}, false, err
	}
	entry, found, err := storagesstblocklowerbound.LowerBound(block, key, storagesstblocklowerbound.Comparator(table.compare))
	if err != nil || found {
		return entry, found, err
	}
	position++
	if position >= len(table.handles) {
		return storagesstrestartblock.Entry{}, false, nil
	}
	block, err = table.readBlock(position)
	if err != nil {
		return storagesstrestartblock.Entry{}, false, err
	}
	return storagesstblocklowerbound.LowerBound(block, key, storagesstblocklowerbound.Comparator(table.compare))
}

func (table Table) readBlock(position int) (storagesstrestartblock.Block, error) {
	return storagesstopendatablock.Open(table.reader, table.handles[position], table.metadataStart)
}

// Get returns the value whose key compares equal to key. It reads only the
// selected candidate block and validates that entire block before returning a
// record. A missing key performs no additional read after SeekBlock's lookup.
// The returned value is detached, including when it is empty. Its absent result
// relies on the separator-to-block key relationship documented by Open.
func (table Table) Get(key []byte) ([]byte, bool, error) {
	block, found, err := table.SeekBlock(key)
	if err != nil || !found {
		return nil, false, err
	}
	entry, found, err := storagesstblocklowerbound.LowerBound(block, key, storagesstblocklowerbound.Comparator(table.compare))
	if err != nil || !found {
		return nil, false, err
	}
	order, err := table.compare(entry.Key, key)
	if err != nil {
		return nil, false, err
	}
	if order != 0 {
		return nil, false, nil
	}
	return entry.Value, true, nil
}
