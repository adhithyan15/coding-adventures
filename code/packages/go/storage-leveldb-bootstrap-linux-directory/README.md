# storage-leveldb-bootstrap-linux-directory

This Linux adapter owns an independent `os.Root` and an open directory file
descriptor for one caller-provided directory identity. It implements the
generic bootstrap publisher's scoped operations for `CURRENT`,
`MANIFEST-000001`, `000002.log`, and `000001.dbtmp`. It creates files
exclusively, syncs the held directory, and publishes `000001.dbtmp` to
`CURRENT` with `renameat2(RENAME_NOREPLACE)`.

`Open` borrows the supplied root only while it creates the independent root
and directory descriptor. The adapter remains bound to that directory if the
caller closes its root or renames the directory. Callers must provide stable,
exclusive namespace ownership while publishing. Non-Linux platforms fail
closed without filesystem effects.
