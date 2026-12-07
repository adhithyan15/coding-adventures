# storage-leveldb-wal-linux-directory

This Linux-only adapter implements the generic WAL preparation directory
callback for one held directory identity. `Open` clones a borrowed `os.Root`
and retains a separate directory handle for sync, so borrower close or path
rename does not redirect later operations. `CreateExclusive` accepts only the
canonical basename emitted by the LevelDB file-name codec and atomically
creates it with `os.Root.OpenFile` and `O_CREATE|O_EXCL`.

The caller must hold the database's existing exclusive lock for the adapter's
lifetime and serialize preparation against `Close`. Returned handles have
dynamic type `*os.File`; successful handles transfer to the caller, while
`storage-leveldb-wal-prepare` closes any handle returned with an error. The
adapter closes only its held root and directory handles and never closes a
successfully returned WAL file.

Non-Linux builds fail closed with `ErrUnsupported`. This package creates only
canonical numbered `.log` files; it does not create, rename, or delete any
other database entries.
