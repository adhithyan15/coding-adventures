# storage-leveldb-read-write

This package owns one existing LevelDB directory view for latest point reads and
durable writes. It discovers and eagerly holds live tables, replays the older
WAL prefix, repairs the newest reusable WAL, and publishes the DB only after
all admissions succeed. `CreateLockedRoot` is the opt-in Linux path for
publishing a new minimal database under the kernel LOCK lease. The package
does not rotate logs, compact tables, or replace existing names.

`Get`, `Write`, and `LastSequence` share lifecycle admission; `Close` waits for
them and closes the active WAL, tables, then optional directory lease. Copies
share ownership. `OpenRoot` binds discovery and the writable opener to one
borrowed `os.Root` without acquiring a kernel lock. `OpenLockedRoot` opts into
the kernel-backed `LOCK` lease before discovery and retains it until `Close`.
`CreateLockedRoot` uses the same lease to publish MANIFEST-000001, 000002.log,
and CURRENT with exclusive creation and no-replace publication. The locked
profile is supported on Linux; other platforms fail closed. Under cooperating
owners that honor LOCK, creation also requires the directory to contain no
entries other than LOCK; it refuses orphan WALs, old tables, and unrelated
names before creating bootstrap files.

`RetryLockedRoot` resumes an admitted initial bootstrap projection under the
same LOCK lease, then opens the writable DB and transfers that retained
assessment session into DB ownership. Its `RetryReceipt` keeps both the
bootstrap action report and any later WAL recovery receipt, including a WAL
limit refusal after successful publication. `DB.Close` closes the WAL and
tables before releasing either kind of retained lock owner.

The caller must provide exclusive ownership of the existing database directory
for the lifetime of the DB, including coordination with any same-process or
external engine. For the locked profile, keep the conventional `LOCK` entry
stable while the lease is held: the kernel lock belongs to its opened file
identity. Comparator and limits are fixed; there is no compaction or rotation.
