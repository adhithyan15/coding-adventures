# storage-leveldb-wal-linux-directory

This Linux-only adapter implements WAL preparation, directory sync, and exact
observed-WAL removal for one held directory identity. `Open` clones a borrowed
`os.Root` and retains a separate directory handle, so borrower close or path
rename does not redirect later operations.

`CreateExclusive` accepts only the canonical basename emitted by the LevelDB
file-name codec and atomically creates it with `os.Root.OpenFile` and
`O_CREATE|O_EXCL`. Returned handles have dynamic type `*os.File`; successful
handles transfer to the caller, while `storage-leveldb-wal-prepare` closes any
handle returned with an error. The adapter does not close successful WAL files.

`RemoveWAL` accepts any exact observed spelling that the filename parser
recognizes as a positive WAL, including noncanonical aliases. It forwards the
name unchanged to the retained directory's regular-file unlink, and returns
lower missing or effect errors unchanged. It does not sync; the caller must
perform one directory barrier after the complete removal pass.

The caller must hold the database's exclusive lease for the adapter lifetime
and serialize preparation or removal against `Close`. Non-Linux builds fail
closed with `ErrUnsupported`. Creation remains canonical and removal is limited
to exact observed positive `.log` basenames.
