# LevelDB cold WAL cleanup plan

This package classifies observed WAL basenames after a successful
`storage-leveldb-directory-recovery.DiscoverWithFileNames` call. It performs no
filesystem operations and grants no removal authority.

`Compose` applies LevelDB 1.23's obsolete-log predicate: retain a parsed log
when its number is at least the manifest `LogNumber`, or equals
`PrevLogNumber`. This includes every higher-numbered observed log and the
previous log even below the threshold. A parsed `0.log` is retained whenever
the previous counter is zero, even though the WAL recovery catalog excludes
number zero.

Selected positive aliases use the existing WAL catalog's ambiguity refusal.
Distinct aliases below the selection boundary remain separate exact names in
`Obsolete`, since upstream cleanup considers each basename. Exact repeated
strings are deduplicated. Callers must use the same successful discovery
snapshot for names and counters; active/pending writer checks and any later
unlink operation belong to a locked owner layer.
