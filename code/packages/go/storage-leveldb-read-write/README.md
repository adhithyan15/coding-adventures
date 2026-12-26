# storage-leveldb-read-write

This package owns one existing LevelDB directory view for latest point reads and
durable writes. It discovers and eagerly holds live tables, replays the older
WAL prefix, repairs the newest reusable WAL, and publishes the DB only after
all admissions succeed. `CreateLockedRoot` is the opt-in Linux path for
publishing a new minimal database under the kernel LOCK lease. WAL rotation,
flush, and obsolete-WAL cleanup are explicit operations; the package does not
run automatic compaction or overwrite existing names.

`Get`, `Write`, and `LastSequence` share lifecycle admission; `Close` waits for
those calls and any registered flush or cleanup before closing WALs, tables,
the selected MANIFEST descriptor and retained directory resources, then the
optional lease. Copies share ownership. `OpenRoot` binds discovery and the writable opener to one
borrowed `os.Root` without acquiring a kernel lock. `OpenLockedRoot` opts into
the kernel-backed `LOCK` lease before discovery and retains it until `Close`.
`CreateLockedRoot` uses the same lease to publish MANIFEST-000001, 000002.log,
and CURRENT with exclusive creation and no-replace publication. The locked
profile is supported on Linux; other platforms fail closed. Under cooperating
owners that honor LOCK, creation also requires the directory to contain no
entries other than LOCK; it refuses orphan WALs, old tables, and unrelated
names before creating bootstrap files.

`CreateLockedRootWithReceipt` adds observations for the lower directory-lock
acquisition, bootstrap publication, `OpenRoot` recovery attempt, and resource
Close/transfer calls made by the create helper. A failed `OpenRoot` recovery
receipt is available here while the legacy `CreateReceipt.Recovery` remains
zero on failure. The lower acquisition receipt describes raw-handle admission
and transfer to the helper; the separate lease observation describes helper
cleanup or transfer to the returned DB. A nil Close error records the method's
acknowledgement only and does not prove physical release. The receipt adds no
retry, delete, or cleanup authority, and does not report internal errors hidden
inside adapter Close methods.

`CreateLockedRootWithDirectoryBudgetReceipt` bounds only the fresh-create
inventory. Its entry limit includes LOCK, which is acquired before the
directory stream is opened, and counts raw entries including duplicates. It
uses the shared bounded directory collector, which reads at most one entry
past the cap and returns sorted names only after clean EOF and successful
Close. Over-cap refusal happens before name validation; a within-cap foreign
name keeps the existing typed error. A refusal prevents bootstrap adapter
open, publication, rotation open, and `OpenRoot`; existing files are never
removed. The limit bounds entry count, not component-name bytes. The original
create methods retain their existing unbounded freshness check. The budget
does not apply to the later shared `OpenRoot` recovery discovery snapshot,
which remains unchanged and unbounded by this cap.

`OpenLockedRootWithRecoveryBudget` opts into a maximum number of directory
entries for recovery while retaining the existing selected-WAL and active-WAL
budget. It acquires LOCK first, then discovers catalogs from one sorted
directory snapshot. LOCK counts toward the entry maximum, including when a
zero maximum refuses the open. The same snapshot seeds the file-number cursor
and selects WALs, so recognized orphan `.dbtmp` entries still reserve their
numbers. Referenced tables are admitted before selected WAL recovery begins.
On success, the returned DB owns the lease and keeps the same rotation, flush,
and close behavior as the other locked opens.

`OpenLockedRootWithRecoveryBudgetReceipt` returns the same WAL recovery receipt
plus separate observations for the helper's rotation-adapter and directory
lease closes when discovery or recovery refuses. Each observation reports
whether the helper acquired and transferred that resource, whether it called
`Close`, and the exact error returned by that call. A nil close error records
the API acknowledgement only; it does not establish native descriptor state.
Cleanup errors remain separate from the original open error, and the legacy
`OpenLockedRootWithRecoveryBudget` signature and error behavior stay intact.
The receipt covers only helper-owned pre-return cleanup, not lower adapter or
lease acquisition cleanup and not later `DB.Close` results.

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
identity. Comparator and open limits are fixed; compaction remains separate.

## WAL rotation

`RotateWAL` is available only on DB owners created by `OpenLockedRoot`,
`CreateLockedRoot`, or `RetryLockedRoot` when the same held directory can also
be retained for Linux WAL creation. It rejects an immutable run that is still
pending and checks that the current writer is healthy before creating anything.

A successful call creates and syncs the next canonical WAL, restores a writer
on that same descriptor, and only then installs it as active. The old writer
remains as one immutable read layer so existing values and tombstones stay
visible. This slice does not publish an SST or a manifest edit, so another
rotation is refused until a later flush drains that immutable layer.
The file-number cursor is seeded from the manifest counter and every numeric
basename in the one admitted directory listing; exhausted numbering does not
prevent ordinary Open or Write calls, but rotation reports the refusal.

## WAL flush

`Flush` is available only to locked-root owners and requires one pending WAL
from `RotateWAL`. `FlushLimits` bounds the assembled table. The owner freezes
the pending WAL together with every older recovered WAL, including empty
physical log identities, then builds the table while active WAL reads and writes
continue. A nonempty flush publishes a new canonical `.ldb` with exclusive
creation, exact positioned writes, file sync, close, and directory sync. It
then verifies and holds that exact table file before appending the VersionEdit
to the selected MANIFEST. The held table is installed into point reads only
after MANIFEST sync is acknowledged. Empty sealed input commits the WAL and
sequence metadata without creating an SST. The receipt separates assembly
counts, table publication progress, MANIFEST append progress, and in-memory
installation; it does not return table bytes.

After installation, Flush closes the sealed WAL and attempts to remove the
captured older WAL names that the committed MANIFEST no longer selects, then
syncs the directory. A retirement failure does not undo the installed table
or turn Flush into a primary failure: inspect `FlushReceipt.Retirement` and
`RetirementError` separately. When an unlink or directory sync is uncertain,
the receipt carries an opaque `RetirementTicket` for `DB.RetryRetirement`.
Copied tickets share completion, and only an acknowledged retry sync consumes
them. Retry is caller initiated; no owner-side retry queue is maintained.

An uncertain MANIFEST write or sync keeps the old in-memory view and pending
WAL, marks further flushes as requiring reopen, and leaves the completed SST in
place. Cold recovery decides whether the new edit was durable. Unlocked `Open`
and `OpenRoot` owners return `ErrFlushUnavailable`.

## Obsolete WAL cleanup

`CleanupObsoleteWALs` is an explicit operation for locked owners returned by
`OpenLockedRoot`, `CreateLockedRoot`, or `RetryLockedRoot`. Each call rereads
CURRENT and its selected manifest, obtains one fresh directory listing, and
requires the recovered pointer and complete manifest snapshot to match the
owner's installed view. It applies LevelDB's cold-open WAL retention rule and
removes only exact observed obsolete WAL names. It does not run automatically
during open, bootstrap, or flush.

The cleanup worker shares the flush lifecycle barrier. `Close` waits for it,
while ordinary `Get` and `Write` calls remain available during unlink and
directory sync callbacks. Rotations may continue; newly allocated WAL names
are above the names from which cleanup targets were selected. On an uncertain
remove or sync, one exact target set stays with that DB for a same-owner retry.
Each retry rediscovers and validates the current manifest and live WALs, never
adds names to the old target set, and syncs after retrying even when every
target is already absent. A fresh DB owner starts with fresh discovery evidence.
Unlocked owners, stale views, and poisoned MANIFEST state are refused before
unlink or sync effects.


## Bounded WAL open

`OpenWithWALBudget`, `OpenRootWithWALBudget`, and
`OpenLockedRootWithWALBudget` opt into the shared selected-WAL budget. The
same one-pass directory discovery supplies the table bindings, selected exact
WAL names, and file-number cursor. Referenced SSTables are still fully admitted
before the WAL recovery call, so table errors precede active-WAL repair.

The budget counts selected WALs and bounds each opened WAL's observed
file-descriptor size, their aggregate bytes, decoded operations per WAL, and
exact retained entries. Prefix WALs are opened/replayed/closed once and their
usage is carried forward. The active exact basename is opened and statted once;
its size checks happen before active reads. Remaining retained entries and the
operation cap reach held-writer restore before truncate or sync. A budget
refusal returns no DB or recovered prefix. Previously admitted tables close on
refusal. The locked variant acquires LOCK before discovery and releases it on
refusal, or retains the same lease until DB.Close after success.

These explicit budgets cover the selected WAL catalog only. They do not bound
the directory listing, manifest decoding, or SSTable verification. Existing
Open, OpenRoot, OpenLockedRoot, CreateLockedRoot and RetryLockedRoot remain
unchanged opt-in/unbounded paths.
