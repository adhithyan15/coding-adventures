# DB22f — Open a checked LevelDB log block through ReaderAt

Add Go `storage-leveldb-log-read-block` above the checked block
cursor and exact ReaderAt primitive. Use `Open(reader io.ReaderAt,
fileSize, blockStart int64) (Cursor, error)`. The caller supplies the
observed signed file size and holds the selected file view stable
through the operation.

Validate the nil reader interface first, then a negative file size,
then the cursor's nonnegative aligned block start. Reject a block start
beyond the given file size. Return the lower exact reader nil error,
`ErrNegativeFileSize`, the lower cursor's start error, or
`ErrBlockPastEOF` respectively. A typed nil reader is governed by its
method, as in the lower package. A block starting exactly at the
aligned file end, including an empty file, yields an empty cursor at
that position with no device call.

Compute the requested length as the lesser of 32,768 and the
remaining observed file bytes, using checked signed arithmetic.
Issue exactly one ReaderAt call for a nonempty selection through
the lower exact read. A full read with the exact EOF sentinel is
admitted. Propagate every other lower exact-read refusal unchanged and
return a zero cursor. A failed device may have placed bytes in the
private read buffer, which never reaches the caller. After a checked
read, give the observed bytes to the block cursor. Format errors
remain available at cursor traversal with the actual offending offset.

Independently check full, empty and partial files, exact aligned EOF,
signed limit, preflight priority and every count/error outcome for
a one-byte, full-size and late short block. Exercise real files
positionally, including data written by the checked append package,
with concurrent independent opens over a stable file view and retained
cursor ownership. Use both build recipes, race, vet, guided tests,
named mutation controls, i386 execution, Windows compilation and
the exact adaptive plan. Keep logical stream replay as a separate
consumer of the checked opener and reassembler.

[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
