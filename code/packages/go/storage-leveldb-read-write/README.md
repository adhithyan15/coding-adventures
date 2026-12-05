# storage-leveldb-read-write

This package owns one existing LevelDB directory view for latest point reads and
durable writes. It discovers and eagerly holds live tables, replays the older
WAL prefix, repairs the newest reusable WAL, and publishes the DB only after
all admissions succeed. It does not create blank databases, rotate logs,
compact tables, or change namespaces.

`Get`, `Write`, and `LastSequence` share lifecycle admission; `Close` waits for
them and closes the active WAL, tables, then optional directory lease. Copies
share ownership. `OpenRoot` binds discovery and the writable opener to one
borrowed `os.Root` without acquiring a kernel lock. `OpenLockedRoot` opts into
the kernel-backed `LOCK` lease before discovery and retains it until `Close`.
The locked profile is supported on Linux; other platforms fail closed.

The caller must provide exclusive ownership of the existing database directory
for the lifetime of the DB, including coordination with any same-process or
external engine. For the locked profile, keep the conventional `LOCK` entry
stable while the lease is held: the kernel lock belongs to its opened file
identity. Comparator and limits are fixed by this first slice; there is no
creation, compaction, rotation, or namespace option.
