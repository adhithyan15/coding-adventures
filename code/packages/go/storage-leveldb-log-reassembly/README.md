# storage-leveldb-log-reassembly

This package assembles validated LevelDB physical fragments into bounded
logical records. `FIRST` begins a pending record, `MIDDLE` extends it, and
`LAST` publishes it. A `FULL` fragment publishes immediately. Sequence and
size refusals leave any pending bytes unchanged.

```go
assembler, err := storageleveldblogreassembly.New(maxRecordBytes)
if err != nil {
    return err
}
record, complete, err := assembler.Accept(fragment)
if err != nil {
    return err
}
if complete {
    consume(record)
}
```

The zero value has a zero-byte limit and can assemble empty records. An empty
`FIRST` still opens a pending chain, and empty `MIDDLE` fragments are valid
within that chain. `Reset` abandons a pending chain while preserving the
configured limit. Keep one assembler per serialized stream and do not copy it
after first use. This package does not read physical blocks, recover stream
continuity, or decide what to do with an incomplete file tail.

Run `sh BUILD` for native coverage, race, and vet checks. `sh BUILD_windows`
contains the corresponding Windows build-plan commands.
