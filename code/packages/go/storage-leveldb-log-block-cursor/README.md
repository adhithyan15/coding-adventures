# storage-leveldb-log-block-cursor

This package walks the physical fragments in one observed LevelDB 1.23 log
block. `New` checks an aligned absolute block start and copies the observation.
`Next` decodes and returns one fragment at a time, preserving the absolute
frame offset and the lower codec's exact typed errors.

```go
cursor, err := storageleveldblogblockcursor.New(blockStart, blockBytes)
replayCursor, err := storageleveldblogblockcursor.NewForReplay(blockStart, blockBytes)
if err != nil {
    return err
}
for {
    item, ok, err := cursor.Next()
    if err != nil {
        return err // Cursor.Offset() identifies the offending physical bytes.
    }
    if !ok {
        break
    }
    consume(item.Offset, item.Fragment)
}
```

`New` uses the strict physical-fragment policy. `NewForReplay` keeps every
CRC-qualified raw type byte and consumes any short trailer at the end of a full
block, as required by LevelDB compatibility replay. Both constructors own a
detached observation. A cursor value can be copied to fork independent positions over its immutable
owned observation. Each decoded fragment owns its payload. The cursor treats a
zero-type, zero-length header as a preallocated slot and only consumes a short
zero trailer at the end of a complete block. It does not read files, reassemble
logical records, or choose a recovery policy for incomplete records.

Run `sh BUILD` for native coverage, race, and vet checks. `sh BUILD_windows`
contains the corresponding Windows build-plan commands.
