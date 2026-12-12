# LSM Ordered Run

This package supplies a small checksummed transport for intermediate ordered
LSM runs. It consumes and produces the repository's versioned memtable
`Entry` representation, validates canonical internal-key order, and bounds
each field, entry count, and total extent. It works only through caller-owned
`io.Writer` and stable `io.ReaderAt` values; it does not name, close, sync,
register, or remove a run.

```go
writer, err := storagelsmorderedrun.NewWriter(destination, limits)
if err != nil {
    return err
}
for {
    entry, ok, err := source.Next()
    if err != nil {
        return err
    }
    if !ok {
        break
    }
    if err := writer.Append(entry); err != nil {
        return err
    }
}
receipt, err := writer.Finish()
```

The v1 stream uses this fixed layout:

| Part | Bytes | Contents |
| --- | ---: | --- |
| Header | 16 | `LSMRUN01`, zero uint32 flags, CRC32C of the first 12 bytes |
| Entry | 16 + key + value | uint32 key length, uint64 value length, key, value, CRC32C of lengths and payload |
| Footer | 24 | `LSMEND01`, uint64 entry count, uint32 CRC32C of header and all entry frames, CRC32C of the first 20 footer bytes |

All integers are little-endian. Lengths and offsets are checked before
allocation or I/O. A writer preflight or sink failure is sticky; an incomplete
stream has no receipt and is not readable as a completed run. Successful
`Finish` is idempotent and does not close the sink.

`Open` validates the extent and fixed header/footer. `Reader.Next` validates
records and the aggregate checksum; callers must read through successful EOF
before `Reader.Verified` returns its receipt. Returned entries own detached
key/value bytes. Reader errors and writer sink errors remain sticky, preserve
non-synthetic lower error identity, and cause no further I/O. A full read
accompanied by `io.EOF` is accepted; incomplete EOF inside the declared extent
is a structural truncation. The exact-read helper's invalid byte-count error
takes precedence over a simultaneously returned lower error; non-EOF lower
errors are otherwise preserved exactly.
