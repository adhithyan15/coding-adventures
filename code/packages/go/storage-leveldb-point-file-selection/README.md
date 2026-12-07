# storage-leveldb-point-file-selection

This package chooses the manifest files that LevelDB 1.23 checks for a point
read. It returns level-zero files containing the user key in descending file
number order, then at most one candidate from each higher level in level
order. It does not open files or decide whether a value or tombstone is visible
at the requested snapshot.

```go
files, err := storageleveldbpointfileselection.Select(version, userKey, snapshot)
```

The result contains detached file metadata. A configured version with no
candidates returns a nil slice. The zero Version and an out-of-range snapshot
are refused before file traversal.

Run `sh BUILD` for native tests, race detection, coverage, and vet. Run
`sh BUILD_windows` for the Windows command list.
