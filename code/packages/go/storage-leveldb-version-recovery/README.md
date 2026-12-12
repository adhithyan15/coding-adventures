# storage-leveldb-version-recovery

This package composes scalar counters, checked file versions and per-level
compaction pointers while reading a manifest. Each `Apply` is atomic and
returns the original immutable state on refusal. `Finish` checks the required
scalar fields and returns one detached-by-ownership snapshot without consuming
the recovery state.

Run the package gates with `sh BUILD`. `sh BUILD_windows` runs the corresponding
checks for the Windows target when available.
