# Storage LevelDB Version Scalars

This package applies decoded LevelDB 1.23 `VersionEdit` records to an immutable
scalar accumulator. It keeps the four raw counters and comparator identity
needed by `VersionSet::Recover`, while file sets and compaction state remain
separate concerns.

```go
state := storageleveldbversionscalars.New("example.Comparator")
state, err := state.Apply(edit)
if err != nil {
    return err
}
counters, err := state.Finish()
```

Each call returns a value, so callers can retain a prior state or fork two
independent replay branches. Presence is distinct from zero. A missing
previous-log field finishes as zero, while next-file, log and last-sequence
fields are required in that error order. A present comparator must exactly
match the name supplied to `New`.
