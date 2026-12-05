# storage-leveldb-read-write

This package owns one existing LevelDB directory view for snapshot reads and
durable writes. It discovers and eagerly holds live tables, replays the older
WAL prefix, repairs the newest reusable WAL, and publishes the DB only after
all admissions succeed. It does not create blank databases, rotate logs,
compact tables, or change namespaces.

`Get`, `Write`, and `LastSequence` share lifecycle admission; `Close` waits for
them and closes the active WAL before tables. Copies share ownership. `OpenRoot`
binds read-only discovery and the writable opener to one borrowed `os.Root`.

The caller must provide exclusive ownership of the existing database directory
for the lifetime of the DB, including coordination with any same-process or
external engine. Interoperable LOCK ownership is a follow-up requirement before
general multi-process use. Comparator and limits are fixed by this first slice;
there is no creation, compaction, rotation, or namespace option.
