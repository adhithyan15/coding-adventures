# storage-leveldb-held-version-recovery

This package replays one already-open CURRENT-selected manifest through its
captured pointer and extent. It returns the exact pointer together with the
checked scalar, file and compaction-pointer snapshot. Recovery borrows the
manifest and leaves descriptor ownership with the caller on both success and
failure.

`RecoverView` applies the same checked replay to a caller-supplied stable
`io.ReaderAt` extent and returns the final semantic snapshot with the physical
end of the last admitted VersionEdit. It returns that end only after replay
reaches clean EOF and the version state passes `Finish`. A torn final fragment
is treated as EOF, so the end points before it. An invalid edit, source fault,
or semantic refusal returns a zero snapshot and end. The function performs no
open, close, sync, or truncate operation.

Run the package gates with `sh BUILD`. `sh BUILD_windows` runs the corresponding
checks for the Windows target when available.
