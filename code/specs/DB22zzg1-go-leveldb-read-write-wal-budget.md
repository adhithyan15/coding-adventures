# DB22zzg1 Go LevelDB read-write bounded WAL open

Add explicit bounded WAL recovery entry points to
`storage-leveldb-read-write`. Existing `Open`, `OpenRoot`,
`OpenLockedRoot`, `CreateLockedRoot`, and `RetryLockedRoot` retain their
current behavior and signatures.

The new entry points are `OpenWithWALBudget`, `OpenRootWithWALBudget`, and
`OpenLockedRootWithWALBudget`. They accept the existing
`storage-leveldb-wal-catalog-recovery.Budget`; the budget applies only to the
selected WAL catalog and its writable newest file. Directory listing, manifest
recovery, and SSTable decoding have their existing limits and behavior.

Each bounded call performs the same single `DiscoverWithFileNames` pass and
uses its detached exact selected WAL identities. The engine continues to open
and fully verify referenced SSTables before writable WAL recovery, so an SST
admission failure remains earlier than any active-WAL repair. The bounded
recovery call receives the original discovery result and never repeats the
listing or opens a selected name through a second path.

The lower bounded writable recovery enforces the selected-file cap before WAL
prefix I/O, validates ordering, replays each prefix file read-only once, and
reports exact descriptor bytes and retained Run.Len usage. It opens and stats
the exact newest basename once. Per-file and aggregate byte limits are checked
before active reads; remaining retained-entry and per-file decoded-operation
limits are passed to held-writer restore before truncate or sync. A refusal
returns no DB or recovered prefix. Table handles already admitted by the
engine are closed on refusal, and locked wrappers also close temporary
adapters and release the lease while preserving the original refusal.

`OpenLockedRootWithWALBudget` acquires the same kernel lease before discovery
and transfers that exact lease to the successful DB. It does not reacquire or
retain the caller's root solely for WAL recovery. A failed open leaves no DB
and releases the acquired lease. Existing ordinary/root APIs remain opt-in
unbounded paths. Fresh create and bootstrap retry remain separate.

Maintained Go tests compare exact-budget bounded results with legacy recovery
and exercise synthetic single-active and prefix-plus-active fixtures. A
separate pinned native LevelDB fixture independently verifies a durable SST
and selected active WAL. The tests check strict zero and one-below
limits, pre-active prefix refusal, active single-Stat byte refusal without
active read/truncate/sync, active operation/entry refusal without truncate or
sync, table-open-before-WAL precedence, exact error identity and cleanup,
locked lease release on refusal, lock retention after success, and successful
write followed by original LevelDB cold reopen. Bounded generated cases assert
zero output on refusal and the same point results at admitted limits.
