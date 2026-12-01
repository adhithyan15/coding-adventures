# WAL commit witness

This package encodes a small DBRF record that names an acknowledged WAL commit
by transaction ID and adjacent log ranks. It is optional evidence for a later
recovery policy; it does not change the existing WAL record or slot codecs.

`Encode` accepts a witness only when its LSN and TxID are in the portable
positive integer range and `CommitLSN` is exactly one rank before `LSN`.
`Decode` validates the lower DBRF frame first, then payload size, kind, reserved
bytes and scalar fields. Errors are stable sentinels and every refusal returns
the zero witness or nil frame.

```go
frame, err := storagewalcommitwitness.Encode(storagewalcommitwitness.Witness{
    LSN: 12, TxID: 4, CommitLSN: 11,
})
```

The frame and all slices returned by the lower codec are caller-owned. Existing
`storage-wal-record.Decode` remains unchanged and continues to reject kind 4
with its existing `ErrKind` sentinel.
