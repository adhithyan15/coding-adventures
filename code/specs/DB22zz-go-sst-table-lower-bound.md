# DB22zz Seek a table-wide lower bound across an SST separator gap

Extend Go `storage-sst-read-table` with a checked table-wide
lower bound. Reuse the already qualified separator search,
data-block reader and block-level lower bound.

```go
func (table Table) LowerBound(key []byte) (storagesstrestartblock.Entry, bool, error)
```

The backing table view must remain stable and have checked
separator coverage as specified by DB22zy. An unopened table
returns ErrUnopenedTable. Find the first separator at least
equal to key using the configured comparator. A query beyond
the final separator performs no data read and returns no entry.

Read the candidate block and run its full checked LowerBound.
Preserve its first read, format, ordering or comparison error.
Return the detached record if there is a lower bound in that
block. Otherwise the target fell in the gap between the final
key and its separator. If a following block exists, read it
once and run the checked lower bound there. Coverage guarantees
that this block's first key is strictly above the preceding
separator. Return its first admitted record, or preserve its
refusal. The final gap returns no entry. Do not read a third
block. Preserve the existing semantics of SeekBlock and Get
for existing callers.

Check empty tables, same-user and different-user key boundaries,
ascending and descending comparator order, skipped earlier data
blocks, exact hits and deliberate separator gaps. Original LevelDB
table iterators provide a differential oracle for the generalized
seek. Verify detached ownership and no partial result on read
or checked block errors. Maintain fuzz, named controls, race,
actual i386, Windows compilation and exact dependency plans.

[Separator coverage](DB22zy-go-sst-index-coverage.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
