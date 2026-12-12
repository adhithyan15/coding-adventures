# Storage LevelDB Level Files

This package builds an immutable, sorted snapshot of file metadata from one
LevelDB level. It rejects missing or wrong-level declarations and duplicate
file numbers before checking overlap. Level zero permits overlapping ranges.
Higher levels require strictly disjoint inclusive internal-key ranges.

```go
list, err := storageleveldblevelfiles.New(level, admittedFiles)
if err != nil {
    return err
}
selectedLevel, ok := list.Level()
for index := 0; ok && index < list.Len(); index++ {
    file, _ := list.At(index)
    _ = file.Entry()
}
```

Construction clones the supplied slice and orders files by smallest internal
key, then ascending file number. `File` values are immutable, so a completed
list can be read concurrently. This snapshot does not apply a version edit or
allocate file numbers.
