# storage-sst-block-handle

This standalone codec reads and writes a LevelDB 1.23 block handle: two consecutive canonical unsigned 64-bit varints containing a file offset and stored payload size. The size excludes the five-byte block trailer. The handle is metadata only and does not read a file or inspect a block.

`Encode` writes the shortest representation for each value. `Decode` returns the handle and exact number of bytes consumed, leaving later bytes for the caller. Both fields may be zero or any value through `2^64-2`. The all-ones value is reserved as unset and is refused. Truncated, overflowing, and nonminimal varints have distinct errors.

```go
encoded, err := storagesstblockhandle.Encode(storagesstblockhandle.Handle{
    Offset: 128,
    Size:   4096,
})
if err != nil {
    return err
}
handle, consumed, err := storagesstblockhandle.Decode(encoded)
if err != nil {
    return err
}
use(handle, consumed)
```

Run `sh BUILD` for native tests, coverage, race checks, and vet. `sh BUILD_windows` provides the Windows recipe.
