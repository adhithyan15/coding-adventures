# DB22zp Apply an atomic mutation batch to the Go memtable

Extend the qualified `storage-lsm-versioned-memtable` with a
reusable batch operation for the later LevelDB WAL adapter.

```go
type Mutation struct {
    UserKey  []byte
    Value    []byte
    Sequence uint64
    Kind     storagelsminternalkey.Kind
}

func (m *Memtable) ApplyBatch(mutations []Mutation) error
```

A nil receiver returns ErrNilMemtable before inspecting the batch.
An empty batch on a nonnil or zero-value owner succeeds without
changing or configuring the index. Preflight each mutation in order
using the existing LSM internal-key encoder and its existing limits.
Return the exact first encoder error and preserve the entire prior
memtable if a record refuses. In particular, a key larger than the
memtable profile limit or a sequence beyond 56 bits may arrive
through the raw WAL decoder. A refusing batch must not publish an
earlier replacement, earlier new record, or configured empty index.

After preflight, own all stored key and Put value bytes. A Delete
stores the same tombstone as an individual Delete and ignores
Value. Install records in input order through the existing index so
duplicate internal keys use the last payload and distinct sequences
or kinds retain their existing ordering. Return values and frozen
runs keep their existing detached ownership. Callers serialize
writes and exclude concurrent readers during publication, as for
individual mutations.

Check equivalence to sequential admitted Put/Delete and exact
atomicity on a late invalid key, kind or sequence. Verify empty and
nil behavior, same-key different sequences, exact duplicate
replacement, frozen-run traces, detached input buffers after
return, read snapshots during external synchronization and bounds.
Use independently computed model histories, guided fuzz, named
controls, native race, actual i386, Windows compilation and exact
affected plans.

[Versioned memtable](DB20b-go-versioned-memtable-point.md)
[Sequence span](DB22zo-go-leveldb-sequence-span.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20841)
