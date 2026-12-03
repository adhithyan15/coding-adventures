# storage-exact-write-at

This standard-library package validates and issues one exact `io.WriterAt`
operation. It rejects invalid signed ranges before dispatch, makes empty writes
without calling the writer, and preserves the exact error for every valid
reported count.

```go
if err := storageexactwriteat.Write(writer, framedBytes, offset); err != nil {
    return err
}
```

The source slice is borrowed for the duration of the single call and is not
retained. A writer can persist a prefix before reporting a device error. Retry
and publication decisions belong to the caller.

Run `sh BUILD` for native tests, race detection, coverage, and vet. Run
`sh BUILD_windows` for the Windows command list.
