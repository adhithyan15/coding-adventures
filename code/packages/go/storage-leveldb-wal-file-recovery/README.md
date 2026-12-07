# storage-leveldb-wal-file-recovery

This package replays one caller-owned physical LevelDB WAL view through
checksum-qualified log fragments, bounded logical records, WriteBatch decoding,
sequence-span admission and atomic memtable updates. It keeps all accumulated
state private and returns a frozen run only after qualified EOF. Physical or
logical corruption returns a typed error carrying the exact lower report.

A successful nonempty batch advances the recovered high-water mark to its
inclusive final sequence. Empty batches do not advance it, and `HasSequence`
distinguishes sequence zero from a file with no operations. The caller retains
ownership of `io.ReaderAt` and must keep its view stable during recovery.

`RecoverForAppend` uses the same traversal and returns the exclusive physical
end after the last complete batch that passed semantic admission. That end can
precede the declared file size when replay quietly stops at a torn tail. Empty
valid batches count as complete physical records but do not advance the
sequence high-water. Any error returns a zero `Recovered` and zero end; this
read-only API does not truncate or sync the source.
