# storage-wal-frontier-epoch-advance

`Advance` composes the durable steps for moving a banked WAL from one epoch to
the next. It completes admitted redo before publishing Resetting, clears the
old log, installs all four zero-rank frontier copies, and publishes Ready only
after every bank barrier acknowledges. A selected Resetting checkpoint resumes
the already-authorized clear and skips old frontier and WAL parsing.

The caller holds one stable, exclusive device interval through the transition
and does not interleave unrelated pending writes. After an interrupted write
or barrier, reopen the durable device before retrying the same target.
