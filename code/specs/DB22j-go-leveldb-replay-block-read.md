# DB22j — Open one LevelDB block for compatibility replay

Extend Go `storage-leveldb-log-read-block` with
`OpenForReplay(reader io.ReaderAt, fileSize, blockStart int64)
(Cursor, error)`. Reuse the strict opener's preflight ordering,
signed extent calculation, exact ReaderAt adapter and checked
cursor ownership. The replay entry point selects the replay cursor
for a complete or short observation and for empty aligned EOF.

Keep the existing `Open` behavior and returned strict cursor.
Use the same request width and exactly one checked read for nonempty
valid extents in either profile. A nil interface, invalid signed
size or offset, aligned empty end and each lower count/error
combination produce the same I/O behavior. A failed read returns
the zero cursor with the exact lower refusal. On success, any
frame or trailer evidence remains available when the cursor advances.

Check strict and replay cursor results on the same valid unknown
raw frame, following known frames, nonzero full-block trailers and
reserved slots. Cross exact empty, partial and full file observations
with signed range, command count, detached buffers and partial or
failed reads. Include real positional file calls, parallel independent
readers, race and vet, both recipes, guided tests, named controls,
i386 execution, Windows compilation and the affected build plans.
Logical compatibility replay and corruption reporting follow separately.

[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
