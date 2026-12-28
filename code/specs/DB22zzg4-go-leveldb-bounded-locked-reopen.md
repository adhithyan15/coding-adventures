# DB22zzg4 Reopen a LevelDB owner with bounded locked discovery

Add `OpenLockedRootWithRecoveryBudget(root *os.Root, limits
storageleveldbdirectoryrecovery.Limits, maxDirectoryEntries uint64, budget
storageleveldbwalcatalogrecovery.Budget)` to the Go
`storage-leveldb-read-write` package. It combines the existing kernel-backed
directory lease and WAL recovery budget with `DiscoverBounded`'s one sorted,
count-bounded directory snapshot.

Reject a nil root before acquiring a lease. On supported systems acquire the
existing `LOCK` lease before opening a listing stream or reading database data;
unsupported systems retain the existing lock package error precedence and
must not create `LOCK`. The caller borrows the root for this call. The returned
DB owns the lease and the existing rotation and flush adapters, and retains the
same close behavior as `OpenLockedRootWithWALBudget`.

Count every directory entry, including the `LOCK` entry created by lease
acquisition. A zero maximum therefore refuses after locking and releases the
lease. Pass the supplied cap to bounded discovery unchanged. Use one sorted
snapshot for all catalog binding, recovered file-number cursor seeding, and
WAL selection. In particular, recognized orphan temporary database files
continue to affect the next file number. Admit referenced SSTables before any
selected WAL is opened or its budget is evaluated.

Refactor the locked-open path around one private callback-based helper that
acquires the lease, opens the existing rotation adapter, invokes a discovery
and recovery callback, and attaches lease/adapter/flush-root ownership only
after complete success. Existing `OpenLockedRoot` and
`OpenLockedRootWithWALBudget` keep their prior discovery behavior and error
precedence. Failure closes temporary adapters and the lease while preserving
the exact original error and WAL recovery receipt. Share the post-discovery
table admission, cursor, and writable-WAL recovery path; do not list twice.

The bounded root callback supplies `rootDirectory{root}` as the manifest file
view and `root.Open(".")` as the owned listing stream. `*os.Root` itself is
not an `fs.FS`. The stream collector owns and closes acquired streams. Root
remains borrowed; successful flush ownership is established using the same
retained root attachment as existing locked opens.

Tests cover exact cap and one-over refusal, the created `LOCK` counting toward
the cap, single-snapshot order for file cursor and catalogs, a recognized
orphan `.dbtmp`, table-before-WAL refusal, raw listing errors and stream close,
lease release on failure and lease retention on success, plus unsupported
platform behavior. Keep required capability grants unchanged except document
that listing authority is also exercised by the explicit directory entry cap;
no broader filesystem target is introduced.
