## [Unreleased] — durable commits on a failing disk

### Fixed

- Disk full (or any I/O error) in the middle of a commit could permanently
  half-apply a transaction. The file is now restored before the error is
  raised, or the pager refuses further work and keeps the journal.
- One flipped bit in the rollback journal silently corrupted a row. The
  journal header and every record now carry a CRC-32 and the whole journal
  is verified before recovery writes anything.
- A crash while appending pages, or while creating a database, no longer
  leaves it unopenable. Journal creation and removal are directory-synced.
- A `CREATE INDEX` / `DROP INDEX` whose commit fails is no longer applied by
  the next commit.

### Changed

- Journal format version 2. A journal left by an earlier version is refused.
- `Pager` and `SqliteFileBackend` accept an injected `FileSystem`.

Other language ports are frozen; only Python is fixed.
