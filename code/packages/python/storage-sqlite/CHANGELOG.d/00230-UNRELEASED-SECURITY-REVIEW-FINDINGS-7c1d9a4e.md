## [Unreleased] — security review findings

### Fixed

- A failed `CREATE TABLE ... UNIQUE` could leave the table behind without its
  unique index, to be persisted by a later commit. The statement now commits
  at most once and any failed DDL statement leaves nothing staged. A failed
  `CREATE UNIQUE INDEX` on duplicate rows no longer rolls back the rest of
  the transaction.
- `OsFileSystem.exists` raises on errors other than not-found, so an
  unreadable directory can no longer make recovery be skipped or a hot
  journal be deleted as orphaned. New databases are created exclusively.
- The journal is never opened through a symbolic link and takes the
  database's permission bits.
- Recovery validates the journal header and length before reading the rest.

### Changed

- The journal is now `<db>-rjournal`. Opening or creating a database beside a
  `<db>-journal` file raises `ForeignJournalError`. A journal left by an
  earlier version of this package is refused the same way.
- `FileSystem.open` takes `exclusive` and `journal_of`.
