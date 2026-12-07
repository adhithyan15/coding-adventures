# Storage LevelDB File Range

This package validates one LevelDB `VersionEdit` file declaration and keeps its
inclusive internal-key boundaries detached. It provides the ordering and range
intersection primitives needed by later file-set and version-builder logic.
It does not check file existence, size policy, file-number allocation, or
level-specific overlap rules.

```go
file, err := storageleveldbfilerange.New(newFile)
if err != nil {
    return err
}
copy := file.Entry() // both boundary byte slices are detached
```

`Metadata` returns level, file number and size by value without copying keys.
`Entry` continues to return detached boundary bytes. `CompareSmallest` orders by
the LevelDB internal-key comparator, then ascending file number. `Overlaps`
treats each range boundary as inclusive. The zero `File` is intentionally
unconfigured and returns `ErrUnconfigured` from every comparison method.
`CompareUserBounds` compares bytewise user-key portions without considering
sequence or kind, while `CompareLargestKey` compares a complete probe with the
largest internal-key boundary. Both methods borrow probe bytes for the call
and allocate no memory.
