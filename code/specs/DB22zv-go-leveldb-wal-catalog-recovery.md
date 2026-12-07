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
func Recover(directory fs.FS, logs []storageleveldbwalcatalog.Log,
    limits storageleveldbwalfilerecovery.Limits) (Recovered, error)
```

Reject a nil directory with ErrNilDirectory. Then check the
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
late CRC/refusal after earlier complete logs. Compare genuine
upstream WAL bytes and frozen runs. Check no later file opens
after refusal, zero published result, exact root ownership and
concurrent recovery of stable files. Maintain fuzz, named controls,
race, actual i386, Windows compilation and exact dependency plans.

[Held data file](DB22zu-go-leveldb-data-file-open.md)
[Physical WAL recovery](DB22zr-go-leveldb-wal-file-recovery.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
