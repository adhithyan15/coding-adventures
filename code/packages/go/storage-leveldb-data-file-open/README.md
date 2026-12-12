# Storage LevelDB Data File Open

This package validates one selected WAL or table basename, opens that exact
spelling once through a caller-owned `fs.FS`, and holds the resulting regular
file for concurrent `ReadAt` access. It captures the admitted name and size,
and closes the opened file once after any active reads finish.

```go
file, err := storageleveldbdatafileopen.Open(directory, name, kind, number)
if err != nil {
    return err
}
defer file.Close()
```

The caller keeps the selected file contents stable while the handle is in use.
Extent checks and WAL/table decoding belong to their respective upper layers.
Copies of `File` share one underlying owner. A nil or zero `File` has empty
metadata, refuses reads with `fs.ErrClosed`, and closes cleanly.

Run `sh BUILD` and `sh BUILD_windows` for package checks. Guided fuzzing and the
named mutation controls are run with `go test -run=^$ -fuzz=FuzzOpenIdentity
-fuzztime=100000x -parallel=1` and `python3 tools/check_mutations.py`.
