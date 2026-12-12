# storage-leveldb-log-read-block

This package opens one physical LevelDB log block from an `io.ReaderAt` and
returns the checked block cursor. It validates the observed signed file size
and aligned block start before issuing one exact positional read. A block at
the aligned observed EOF produces an empty cursor without I/O.

```go
cursor, err := storageleveldblogreadblock.Open(reader, observedFileSize, blockStart)
if err != nil {
    return err
}
for {
    item, ok, err := cursor.Next()
    if err != nil {
        return err
    }
    if !ok {
        break
    }
    consume(item)
}
```

`Open` retains the strict fragment-type and zero-trailer policy. The opt-in
`OpenForReplay` uses the same single checked read and returns a replay cursor
that preserves checksum-qualified raw types and accepts any short trailer at a
complete block. Higher layers can interpret those physical facts.

The caller must keep the selected file view stable for the call. A successful
open copies bytes into the cursor's private observation. Read and physical
format errors retain the lower packages' exact sentinels. This package does
not choose how to replay multiple blocks or handle an incomplete stream tail.

Run `sh BUILD` for native coverage, race, and vet checks. `sh BUILD_windows`
contains the corresponding Windows build-plan commands.
