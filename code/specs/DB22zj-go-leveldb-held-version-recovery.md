# DB22zj Recover from one held LevelDB manifest

Add Go `storage-leveldb-held-version-recovery`. Bind one checked
version recovery to the exact descriptor selected and held by
`storage-leveldb-manifest-open`.

```go
type Limits struct {
    MaxRecordBytes int
    MaxEntries     int
    MaxFieldBytes  uint32
}

type Recovered struct {
    Pointer  storageleveldbcurrentpointer.Pointer
    Snapshot storageleveldbversionrecovery.Snapshot
}

func Recover(manifest *storageleveldbmanifestopen.Manifest, comparatorName string, limits Limits) (Recovered, error)
```

Reject nil or unconfigured manifests with `ErrNoManifest` before
constructing replay. A configured pointer always has a nonempty
Name. The caller owns the held manifest and keeps it open and stable
through Recover. Recover borrows it, never opens a path or closes
the handle, and uses its captured Size. Independent calls have
independent replay and checked state. No result aliases retained
caller input or an open descriptor.

Create the checked manifest replay reader with the exact supplied
limits and a new configured version recovery state. Step through
the accepted records once, applying each checked edit. Return zero
Recovered with the first constructor, replay, or apply error,
preserving the exact underlying error. Do not inspect later records
after an apply refusal. At terminal EOF, call Finish. Return zero
Recovered and its exact error if required counters are missing.
A completed result includes the exact captured CURRENT pointer and
the finished version snapshot. Retain the held identity when the
directory moves, CURRENT changes, or its basename is reused.

A caller-controlled descriptor is a stable file view, so concurrent
writes and closing it during recovery are outside the borrowing
contract. Checks should cover independent repeated and concurrent
calls, byte-exact raw manifest histories, no extra reads after the
first refusing edit, page and record limits, torn records, read faults,
invalid initial or late edits, and checked per-edit overlap refusal.
A failure must leave the handle available for caller cleanup. Verify
named controls, guided fuzz, race, i386, Windows compile and exact
dependency plans.

[Held manifest](DB22y-go-leveldb-manifest-open.md)
[Checked projections](DB22zi-go-leveldb-version-recovery.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
