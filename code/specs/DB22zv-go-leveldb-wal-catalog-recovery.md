# DB22zv Recover a selected LevelDB WAL catalog through held files

Add Go `storage-leveldb-wal-catalog-recovery`. Replay the complete
selected WAL list through one borrowed directory without publishing
an early file or holding several descriptors at once.

```go
type Stage uint8
const (
    StageOpen Stage = iota + 1
    StageReplay
    StageClose
    StageBudget
)
type FileError struct {
    Log storageleveldbwalcatalog.Log
    Stage Stage
    Err error
}
type Run struct {
    Log storageleveldbwalcatalog.Log
    File storageleveldbwalfilerecovery.Recovered
}
type Recovered struct {
    Runs []Run
    LastSequence uint64
    HasSequence bool
}
type Budget struct {
    MaxSelectedFiles uint64
    MaxFileBytes uint64
    MaxTotalBytes uint64
    MaxOperationsPerFile uint64
    MaxRetainedEntries uint64
}
func Recover(directory fs.FS, logs []storageleveldbwalcatalog.Log,
    limits storageleveldbwalfilerecovery.Limits) (Recovered, error)
func RecoverWithBudget(directory fs.FS, logs []storageleveldbwalcatalog.Log,
    limits storageleveldbwalfilerecovery.Limits, budget Budget) (Recovered, error)
```

`Recover` keeps its existing unbounded-by-catalog-budget behavior.
`RecoverWithBudget` is opt-in; all five budget values are strict and zero is a
valid zero bound. `MaxSelectedFiles` bounds the supplied selection slice and
returns `ErrSelectedFileLimit` without a file identity when exceeded. After
nil-directory admission, the count check precedes order validation, run-slice
allocation, and file I/O. The input slice is already allocated by the caller,
so this does not bound directory listing or catalog selection. `MaxFileBytes`
caps one opened log's observed descriptor
extent. `MaxTotalBytes` caps the sum of extents admitted across selected logs.
`MaxOperationsPerFile` is passed to bounded physical replay and conservatively
charges every decoded WriteBatch operation, including repeated identical
internal keys. `MaxRetainedEntries` caps the exact aggregate of `Run.Len()` for
the successfully closed per-file runs returned by the catalog.

The file-operation budget and aggregate result budget answer different
questions: operations bound a candidate run during replay, while `Run.Len`
counts its exact distinct retained internal keys. The candidate run is built
before its exact length is known, so transient retained memory can exceed the
remaining aggregate entry bound by at most the configured per-file operation
budget. The result does not publish a charged-operation total.

Reject a nil directory with ErrNilDirectory. With a budget, check selected
file count next and return `ErrSelectedFileLimit` on refusal. Then check the
entire input for positive, strictly increasing log numbers,
returning ErrLogOrder on refusal. Refuse invalid ordering before
using the directory. The empty list with a configured directory
returns the zero result with no file operations. Borrow the list
for the call and leave its contents unchanged.

For each log in order, open the exact selected name using the
held data-file opener with Log kind and expected number. Replay
the captured file extent using the physical WAL file adapter.
Close the file exactly once on both success and replay refusal,
before opening another file. Report the replay error first when
both replay and close refuse. Stop immediately on any open,
replay or close error. Return a typed file error identifying the
input log and failing phase, and unwrap the original error.
Return the zero result on refusal.

With a budget, the opened descriptor first passes the existing Open and Stat
admission. Per-file byte and remaining total-byte limits are then checked
before ReadAt. A size refusal closes the held file and returns StageBudget;
the cap error stays primary. Replay uses the lower per-file operation budget,
so physical, WriteBatch, and sequence validation errors retain precedence over
that operation-budget refusal. The file closes before its exact Run.Len is
added to the aggregate. Aggregate-entry refusal is StageBudget after close,
and returns no previously replayed prefix. The admitted byte counter uses
nonnegative `File.Size()` captured by the held data-file opener, with
subtraction checks before additions.

Append a detached Run for each completed file, even when empty.
Retain the selected log identity and full per-file replay result.
Track the maximum present sequence across files, distinguishing
the real sequence zero from the absence of any nonempty write.
Return the final private result only after all selected files close.
The directory owner keeps its listings and selected file contents
stable during recovery. A later coordinator combines this result
with the manifest sequence. Later lookup or compaction decides
what to do with versions found in multiple runs.

Verify exact open/stat/read/close order, an empty file between logs,
same-key entries across histories, leading-zero alias spellings and
late CRC/refusal after earlier complete logs. For budgets, cover zero-budget
empty files and batches, exact and exceeded selected-file counts including
many empty logs, count-versus-order precedence, exact file and aggregate byte boundaries, per-file
operation refusal, exact aggregate Run.Len across runs, repeated identical
internal keys, malformed WriteBatch before the operation cap, raw open/stat/read
errors, and close precedence. A name replacement after Open must not redirect
the already held file read. Compare genuine upstream WAL bytes and frozen
runs. Check no later file opens after refusal, zero published result, exact
root ownership and concurrent recovery of stable files. Maintain fuzz, named
controls, race, actual i386, Windows compilation and exact dependency plans.

Earlier discovery materializes directory entries and detached names. The
selected-file cap bounds per-run metadata allocated by catalog recovery but
does not cap the already allocated input slice or earlier listing allocations.
The public DB open path also opens and decodes its live table set
before WAL catalog replay; these limits do not claim to bound table decoding
or all memory used by a full DB open.

[Held data file](DB22zu-go-leveldb-data-file-open.md)
[Physical WAL recovery](DB22zr-go-leveldb-wal-file-recovery.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
