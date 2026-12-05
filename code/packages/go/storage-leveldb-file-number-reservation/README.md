# storage-leveldb-file-number-reservation

This package provides pure cursor arithmetic for the file numbers used by
LevelDB. It separates a persisted manifest's `NextFile` value from a live
cursor: `Recover` starts at the checked successor of the persisted value, while
`NewLive` accepts an already-current next number. Both constructors advance
past every named file number.

`Cursor.Reserve` returns a number and a new cursor without changing the
original. The maximum `uint64` value is reserved as the exhausted cursor, so it
is never allocated and incrementing never wraps. The zero value is invalid. `Valid` means initialized; it remains true for the
exhausted cursor at MaxUint64.
The package performs no IO or synchronization; a live owner must serialize
cursor replacement and persist it at the appropriate durability boundary.

```go
cursor, err := storageleveldbfilenumberreservation.Recover(6, []uint64{5, 6})
if err != nil {
    return err
}
number, next, err := cursor.Reserve() // number is 7, next.Next() is 8
```
