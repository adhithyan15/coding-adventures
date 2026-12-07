# storage-leveldb-writable-wal-open

This package opens one exact, caller-selected LevelDB `.log` basename for
read/write positional I/O. It validates the basename and requested positive
WAL number before invoking the opener, performs one admission `Stat`, captures
the regular-file size, and retains the one descriptor for `ReadAt`, `WriteAt`,
`Truncate`, `Sync`, and `Close`.

`OpenFileFunc` must return an existing read/write descriptor without
`O_APPEND`; the function shape cannot prove those flags. The package never
creates, replaces, reopens, or normalizes the selected name. `OpenRoot` uses
`os.Root.OpenFile` with `O_RDWR` only. `Size` is the admission snapshot and is
not changed by later writes or truncation. Copies of a `File` share one close
owner, and concurrent close calls close the descriptor exactly once after
in-flight operations drain.

Run `sh BUILD` for native coverage, race, and vet checks. `sh BUILD_windows`
contains the Windows cross-build plan.
