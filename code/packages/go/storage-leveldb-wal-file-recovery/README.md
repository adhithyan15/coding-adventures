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

`RecoverWithEntryLimit` and `RecoverForAppendWithEntryLimit` add a per-file
budget charged by the number of operations in each fully validated WriteBatch.
This is a conservative upper bound on retained entries because repeated keys
may collapse in the memtable. A zero budget accepts an empty file or empty
batches and refuses the first nonempty batch. The refusal returns no recovered
prefix, and record plus WriteBatch validation errors keep precedence over the
budget check. Existing recovery functions remain unbounded by this new budget.
The result does not expose its charged-operation total. A future aggregate
catalog can count actual retained entries across admitted files, or expose and
propagate charged-operation totals if it promises a stronger cross-file
operation budget.
