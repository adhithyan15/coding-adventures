# storage-leveldb-log-record-write

This package appends one logical record using LevelDB 1.23's physical log
fragment format. It checks the whole signed extent before writing, then emits
zero trailer padding and each encoded fragment through the exact `WriterAt`
helper. An empty record still writes one FULL fragment header.

```go
end, err := storageleveldblogrecordwrite.Append(writer, appendOffset, record)
if err != nil {
    // A failed exact write may have persisted a prefix. Recover the extent
    // before attempting to append again.
    return err
}
useExclusiveEnd(end)
```

The caller supplies an exclusive append position and must keep the payload
stable during the call. The writer may retain a partial prefix on refusal.
This package stops at the first error. It does not read, retry, roll back,
truncate, sync, or publish the log.

Run `sh BUILD` for native coverage, race, and vet checks. `sh BUILD_windows`
contains the corresponding Windows build-plan commands.
