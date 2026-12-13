// Package storageleveldbflushtablebuild builds the immutable SST bytes and
// exact internal-key bounds for one complete sealed WAL input.
package storageleveldbflushtablebuild

import (
	"bytes"

	storageleveldbwalsealinput "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-seal-input"
	storagelsmmergefrozenruns "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-merge-frozen-runs"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
	storagessttableassemble "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-assemble"
)

// Result contains one detached, complete SST when HasTable is true. Bounds
// are the exact first and last internal keys consumed from the same merged
// stream passed to the assembler. Empty sealed inputs return no file, bounds,
// or assembler receipt; the canonical 74-byte empty table is intentionally
// discarded after the assembler validates limits and sequence cutoff.
type Result struct {
	HasTable            bool
	Data                []byte
	Receipt             storagessttableassemble.Receipt
	SmallestInternalKey []byte
	LargestInternalKey  []byte
}

// Build merges exactly the runs and cutoff carried by input, then assembles
// one bounded SST. Input's run slice and immutable run backing must remain
// stable for this synchronous call. Merge tie precedence follows the supplied
// run order; every nonduplicate version and deletion is retained. Errors are
// returned unchanged from the cursor or assembler with a zero Result.
func Build(input storageleveldbwalsealinput.Input, limits storagessttableassemble.Limits) (Result, error) {
	cursor, err := storagelsmmergefrozenruns.NewCursor(input.Runs)
	if err != nil {
		return Result{}, err
	}
	source := &cursorSource{cursor: cursor}
	data, receipt, err := storagessttableassemble.Assemble(source, input.LastSequence, limits)
	if err != nil {
		return Result{}, err
	}
	if receipt.EntryCount == 0 {
		return Result{}, nil
	}
	return Result{
		HasTable:            true,
		Data:                data,
		Receipt:             receipt,
		SmallestInternalKey: bytes.Clone(source.first),
		LargestInternalKey:  bytes.Clone(source.last),
	}, nil
}

type cursorSource struct {
	cursor *storagelsmmergefrozenruns.Cursor
	first  []byte
	last   []byte
}

func (source *cursorSource) Next() (storagelsmversionedmemtable.Entry, bool, error) {
	entry, ok := source.cursor.Next()
	if !ok {
		return storagelsmversionedmemtable.Entry{}, false, nil
	}
	if source.first == nil {
		// Cursor.Next returns EntryAt's detached key, which remains valid for
		// this complete synchronous stream. The public result clones its bounds.
		source.first = entry.InternalKey
	}
	source.last = entry.InternalKey
	return entry, true, nil
}
