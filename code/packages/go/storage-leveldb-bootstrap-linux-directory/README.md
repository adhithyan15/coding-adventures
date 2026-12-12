# storage-leveldb-bootstrap-linux-directory

This Linux adapter owns an independent `os.Root` and an open directory file
descriptor for one caller-provided directory identity. It implements the
generic bootstrap publisher's scoped operations for `CURRENT`,
`MANIFEST-000001`, `000002.log`, and `000001.dbtmp`. It creates files
exclusively, syncs the held directory, and publishes `000001.dbtmp` to
`CURRENT` with `renameat2(RENAME_NOREPLACE)`.

`OpenExisting` opens only one of those known names, refuses symlinks and other
non-regular entries, and checks the opened descriptor's device/inode against
the directory entry around acquisition. The returned `*os.File` stays bound
to that object if its basename is later replaced. `OpenExclusive` provides a
read-write descriptor for a permitted new basename; the publisher-facing
`CreateExclusive` method remains available.

`Open` borrows the supplied root only while it creates the independent root
and directory descriptor. The adapter remains bound to that directory if the
caller closes its root or renames the directory. Callers must provide stable,
exclusive namespace ownership while opening or publishing files. The adapter
value owns locked handles and must not be copied after first use. Non-Linux
platforms fail closed without filesystem effects.
