# storage-leveldb-held-version-recovery

This package replays one already-open CURRENT-selected manifest through its
captured pointer and extent. It returns the exact pointer together with the
checked scalar, file and compaction-pointer snapshot. Recovery borrows the
manifest and leaves descriptor ownership with the caller on both success and
failure.

Run the package gates with `sh BUILD`. `sh BUILD_windows` runs the corresponding
checks for the Windows target when available.
