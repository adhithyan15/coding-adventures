# storage-leveldb-file-number-reservation

This package provides pure cursor arithmetic for the file numbers used by
LevelDB. It separates a persisted manifest's `NextFile` value from a live
cursor: `Recover` starts at the checked successor of the persisted value,
because VersionSet marks that number used before reserving a new MANIFEST.
`NewLive` accepts an already-current next number. Both constructors advance
past every named file number.

`Cursor.Reserve` returns a number and a new cursor without changing the
original. The maximum `uint64` value is reserved as the exhausted cursor, so it
is never allocated and incrementing never wraps. The zero value is invalid.
`Valid` means initialized and remains true for the exhausted cursor.

For a reservation that may need rollback, `ReserveTicket` returns a ticket tied
to that exact allocation. Only the latest ticket can release a number, and
`Release` accepts it only when the caller confirms that no filesystem effect
occurred. An uncertain or completed outcome consumes the ticket while leaving
the cursor unchanged. Copies share the ticket's one-shot disposition, so a
stale same-number ticket cannot release a later allocation.

The package performs no IO or synchronization of cursor replacement. A live
owner must serialize updates and persist the cursor at the appropriate
durability boundary.

```go
cursor, err := storageleveldbfilenumberreservation.Recover(6, []uint64{5, 6})
if err != nil {
    return err
}
number, next, err := cursor.Reserve() // number is 7, next.Next() is 8
```
