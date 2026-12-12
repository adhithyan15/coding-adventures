# storage-leveldb-compaction-pointers

This package applies the ordered compaction-pointer declarations from a
checked LevelDB VersionEdit to an immutable seven-level snapshot. A declaration
must name a valid level and contain a complete LevelDB internal key. Repeated
declarations replace the earlier pointer for that level.

`Pointers.At` returns detached bytes. `Pointers.Apply` returns the original
snapshot on any invalid declaration, including a late refusal.

Run the native checks with `sh BUILD`. `sh BUILD_windows` cross-compiles and
runs the package checks for the Windows target when available.
