# storage-leveldb-table-linux-directory

This Linux adapter implements the durable table writer's directory callback.
It accepts only canonical positive numbered `.ldb` basenames, creates them
exclusively with mode `0600`, and syncs the retained containing directory.
Legacy `.sst` aliases and all other names are refused before filesystem calls.

`Open` borrows the caller's root only while it creates the independent retained
directory owner. Later operations remain attached to that directory identity if
the caller closes its root or renames the directory. The caller owns the
LevelDB directory lease and must serialize table writes with `Close`. Files
returned from `CreateExclusive` transfer to the durable writer.
