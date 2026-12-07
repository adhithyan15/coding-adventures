# DB21y — Return an exact record from a checked SSTable

Add `Table.Get(key []byte) ([]byte, bool, error)` to the Go
`storage-sst-read-table` package. Use its existing `SeekBlock`
with the same comparator supplied at Open. Pass the admitted block
to `storage-sst-block-lower-bound`, then use comparator equality to
distinguish a record from a successor.

A hit returns the detached record value and true, even when the
value is empty or equivalent comparator keys have different
encodings. An absent separator, empty selected block, exhausted
selected block, or greater candidate returns nil and false. Any
error returns nil and false and preserves the exact lower error.
This includes an unopened Table, a malformed key, malformed block
ordering, a frame failure, and a device read failure. Validate the
whole selected block before exposing an earlier record.

The existing index separates ordered nonoverlapping data blocks.
Each separator is at least the last key of its block and less than
the first key of its next block, under the Open comparator. This is a
precondition for interpreting a miss in the selected block as a file
miss. Checked writer admission of this property is a follow-up.
Get uses one candidate data read at most, and shares the reader
and comparator lifetime/concurrency contract of SeekBlock.

Check ascending and descending order, exact matches, equivalent
encodings, empty values, multiple blocks, gaps, missing keys,
same-block later errors, corrupt frames, injected ReaderAt refusals,
detached results, zero Table, and concurrent calls. Keep existing
Open and SeekBlock behavior. Use both recipes, race, guided inputs,
mutation controls, i386 execution, Windows compile and exact graph.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
