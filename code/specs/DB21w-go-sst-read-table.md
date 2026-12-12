# DB21w — Seek to one candidate SST data block

Add `storage-sst-read-table`. The table opener takes a ReaderAt, a
signed file length and the caller's separator comparator. Refuse a
missing comparator before performing I/O. Open the checked table
index, then admit its separator keys through the ordered search
package. Preserve typed errors and return a zero table on failure.

Keep the validated data locations and metadata start private beside
the search index and ReaderAt. Derive the payload widths from the
checked framed extents using the admitted trailer width. A successful
open performs the footer and framed index reads and leaves the data
blocks for queries. The caller maintains the lifetime and stable
contents of the ReaderAt. Concurrent queries require a ReaderAt
and comparator that both support concurrent calls.

Provide `Table.SeekBlock(key []byte) (block storagesstrestartblock.Block,
found bool, err error)`. Select the first separator greater than or
equal to the query. An absent candidate returns a zero block, false
and nil error without reading. A present candidate reaches the
checked data-block opener once, using the start of metadata as the
exclusive bound. On success return the block and true. On failure
preserve the lower error and return zero and false. A zero Table
gives a typed unopened-table refusal. The candidate's keys are
available through the block cursor for later item lookup.

Check real written SST tables with ascending and descending
comparators, exact/between/before/after queries, empty storage,
duplicate and reversed separators, malformed chosen blocks,
intentional gaps, signed address bounds and concurrent query traces.
Verify ownership and exactly one or zero data reads per successful
query. Run both recipes, race, fuzz, controls, Linux/386, Windows
cross-compilation and the exact package graph.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
