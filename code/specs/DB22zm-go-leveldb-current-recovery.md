# DB22zm Recover and release the CURRENT-selected LevelDB manifest

Add Go `storage-leveldb-current-recovery` as the owning orchestration
of checked CURRENT selection and held-file version recovery.

```go
func Recover(directory fs.FS, comparatorName string,
    limits storageleveldbheldversionrecovery.Limits) (
    storageleveldbheldversionrecovery.Recovered, error)
```

Borrow the caller's directory. Call the qualified manifest Open
once. Return its exact first error and zero Recovered on refusal.
On successful Open, call the held recovery package once with that
descriptor and exact configuration. Always close that descriptor
exactly once after recovery. A recovery refusal returns its exact
error and zero Recovered, even when cleanup fails. If recovery
succeeds and the descriptor close fails, return that close error
and zero Recovered. Only successful recovery and cleanup pass
the complete detached snapshot and captured pointer to the caller.

Do not reopen paths after selection. The directory is caller-owned
and remains available to reuse. A launched recovery retains only
the selected manifest file through admission. The caller supplies a
stable selected file view during replay. Concurrent independent
requests can open and close their own handles.

Check transcript order, successful cleanup, every open/read/close
refusal combination, late semantic refusal, nil/malformed CURRENT,
and actual directory replacement. Verify physical LevelDB replay,
detached state after close, concurrent readers, fuzz, named
controls, race, emulated i386, Windows compilation and exact
dependency plans.

[Held replay](DB22zj-go-leveldb-held-version-recovery.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
