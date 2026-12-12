# storage-leveldb-wal-prepare

This package composes a rotation candidate internally, creates its canonical
successor WAL name exclusively, syncs the empty file, and then syncs the
containing directory. It returns the new file handle held open only after both
syncs succeed. It does not swap a live writer or publish an SSTable.

On a refusal after allocation, `Receipt.NextCursor` remains advanced and must
be adopted so an existing or possibly created name is not reused. The receipt
records the last acknowledged stage, whether create was attempted, whether the
entry may exist, and any cleanup close error. The exact first operation error
is returned separately. Any file handle acquired on an error is closed once;
a close error cannot replace the first error. This callback contract cannot
prove both absence of effects and continued name availability, so no rollback
is attempted here.

```go
prepared, err := storageleveldbwalprepare.Prepare(state, cursor, directory)
if err != nil {
    // Adopt prepared.Receipt.NextCursor if the receipt has a selected WAL name.
    return err
}
// prepared.File is held and belongs to the caller for subsequent writer setup.
```
