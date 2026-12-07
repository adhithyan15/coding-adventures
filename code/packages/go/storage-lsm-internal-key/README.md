# storage-lsm-internal-key

`storage-lsm-internal-key` encodes an opaque user key with an eight-byte
little-endian sequence-and-kind tag. The reference profile accepts encoded
keys up to 65,536 bytes, including the tag. `Compare` sorts user bytes in
ascending unsigned byte order, then places the larger numeric tag first.

The package supports deletion kind 0 and value kind 1, sequence zero, and an
empty user key. `Encode` and `Decode` return detached bytes. `Compare` borrows
its inputs only for the duration of the call and returns -1, 0, or 1.

```go
key, err := storagelsminternalkey.Encode([]byte("account/7"), 42, storagelsminternalkey.KindValue)
if err != nil {
    return err
}
order, err := storagelsminternalkey.Compare(newerKey, key)
```

Run `sh BUILD` to execute unit tests, coverage, race checks, and vet.
