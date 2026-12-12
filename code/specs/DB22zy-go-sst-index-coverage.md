# DB22zy Qualify SST separators against the held data blocks

Add Go `storage-sst-index-coverage`. Validate the data-block
ordering facts that a checked lazy block lookup relies on.

```go
func Verify(source io.ReaderAt, extent int64, compare storagesstindexsearch.Comparator) error
```

Reject a nil comparator before accessing the source. Use checked
SST index opening to obtain the footer, separator keys and full
data extents. Use the existing index search admission to validate
all separator keys and their order before the first data read.
An empty checked index admits without reading any data blocks.

Visit the declared data blocks in physical index order. Reuse the
bounded data-block opener and the existing checked KeyBounds.
An indexed block must have at least one ordered entry. For every
block, compare its last key with its own separator and permit
equality. Starting with the second block, require the preceding
separator to compare strictly less than this block's first key.
A comparison error is preserved. Return ErrEmptyIndexedBlock for an empty indexed block,
ErrSeparatorBeforeBlock for a separator preceding its own last
key, and ErrSeparatorCoversNextBlock for a separator covering
the next block. Check each block's own
separator before comparing with the preceding separator. Stop
on the first refused block or comparison.

The caller keeps the backing view and comparator stable during
verification and on any subsequent use of these guarantees.
This operation borrows and never closes the source. It reads each
indexed data frame once and leaves unrelated metadata unread.
The existing lazy reader can retain its read-on-candidate contract.
This package qualifies the extra condition for relying on a
file-wide miss in an external table.

Use original LevelDB 1.23 uncompressed tables with changing
restart lengths, exact separator endpoints, empty indexes, and
multi-block tables. Rebuild checksum-valid fixtures whose
separators miss their own endpoint, cover the next block, or
refer to empty indexed data, then verify the exact first failure
and read cutoff. Add model and guided fuzz tests, named controls,
race, actual i386, Windows compilation and exact plans.

[Live table extent](DB22zx-go-leveldb-live-table-open.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
