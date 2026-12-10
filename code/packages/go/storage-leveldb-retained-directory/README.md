# storage-leveldb-retained-directory

This small owner retains an independent `os.Root` and directory descriptor for
one caller-provided directory identity. On Linux it supports exclusive creation
of a single basename, opening existing regular files, unlinking one regular
basename, and syncing that retained directory. It accepts ordinary single
components without imposing a product filename convention; wrappers must
validate their own canonical names first. Empty names, dot components, path
separators and NUL are rejected.

`Open` borrows the root only while acquiring its independent handles. The owner
continues to target the same directory after the caller closes or renames its
root. `CreateExclusive` never replaces an existing entry. Returned file handles
belong to the caller. Calls are serialized with `Close`; the owner attempts both
held-handle closes and retains the first close error. Do not copy a `Directory`
after opening it. Unsupported platforms fail closed.

`OpenRegular` opens an existing regular file through the retained directory
descriptor. `ReadOnly` permits reads; `ReadWrite` permits positional writes.
Both modes reject final symlinks and special files, and neither creates,
truncates, nor appends. The returned descriptor belongs to the caller and stays
open if the `Directory` closes. The owner uses nonblocking opens so a FIFO is
rejected without waiting for a peer.

`UnlinkRegular` validates a single basename, classifies its final entry with
`Lstat`, and unlinks only regular files relative to the retained directory
descriptor. It returns raw missing and syscall errors and never syncs implicitly;
call `Sync` after the full namespace operation. The caller must hold the
cooperating database lease against namespace changes. The method does not
provide an atomic inode comparison against noncooperating replacement between
classification and unlink.
