# Changelog

## Unreleased

- Add `RecoverForAppend` with the exclusive end of the last physically complete
  and semantically admitted WriteBatch.
- Add bounded physical WAL recovery into a private frozen memtable run.
- Add per-file WriteBatch operation budgets while preserving existing
  unbounded recovery entry points.
