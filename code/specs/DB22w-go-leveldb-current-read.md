# DB22w — Read a checked LevelDB CURRENT file view

Add Go `storage-leveldb-current-read` above the qualified
exact ReaderAt primitive and CURRENT pointer codec.
`Read(reader io.ReaderAt, fileSize int64)
(storageleveldbcurrentpointer.Pointer, error)` observes one
stable declared file view at offset zero. The caller provides
the already opened file and its declared size and keeps that
view stable during the call.

Refuse nil reader with the exact-read sentinel, then reject
negative size with `ErrNegativeFileSize`. Use the pointer
codec's ErrTooLarge for a size beyond 64 bytes before any
read. An empty view returns the pointer codec's malformed
error without reading. A nonempty admitted size issues exactly
one checked read of the declared extent. Reuse the exact-read
primitive's count and source-error semantics. Feed only a
successful observation to the pointer decoder. Propagate each
original error and return a zero pointer on failure.

Return the detached descriptor name and exact number after
successful admission. The read package does not choose or open
a filesystem path. Stable descriptor and manifest opening by a
held directory handle follows after checked pointer admission.

Verify refusal order, zero I/O on invalid extents, the exact
read count/offset/destination, all malformed pointer outcomes
and ownership through caller buffer changes. Compare a real
temporary CURRENT file across canonical and bounded alternative
spellings. Inject short and impossible counts, EOF at every
length and exact device error identity. Use both recipes,
race, vet, guided inputs, named controls, actual i386,
Windows compilation and the exact dependency plan.

[CURRENT wire spec](DB22v-go-leveldb-current-pointer.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
