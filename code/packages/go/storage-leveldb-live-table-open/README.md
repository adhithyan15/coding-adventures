# Storage LevelDB Live Table Open

This package binds a live table catalog entry to one exact held regular file.
It delegates basename, file-kind, number, type, reader, and nonnegative size
checks to the shared data-file opener, then compares the observed signed size
with the manifest's unsigned declared extent. It reads no table bytes.

```go
file, err := storageleveldblivetableopen.Open(directory, table)
if err != nil {
    return err
}
defer file.Close()
```

On a size mismatch, the package closes the opened file and returns
`ErrDeclaredSizeMismatch`. On success the caller owns the held file and must
close it. The borrowed directory stays caller-owned. A zero extent is valid at
this layer; SST framing checks belong to the table reader.

Run `sh BUILD` and `sh BUILD_windows`. The guided fuzz and named mutation
controls are:

```sh
go test -run=^$ -fuzz=FuzzDeclaredExtent -fuzztime=100000x -parallel=1
python3 tools/check_mutations.py
```
