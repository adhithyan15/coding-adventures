# Changelog

## Unreleased

- Add `CreateLockedRootWithDirectoryBudgetReceipt` to bound the locked-create
  freshness inventory before any bootstrap publication; the cap includes
  LOCK and preserves legacy unbounded create APIs.
- Add `CreateLockedRootWithReceipt` to expose lower directory-lock acquisition,
  bootstrap publication, failed OpenRoot recovery, and helper-owned resource
  Close/transfer observations while preserving legacy error and receipt
  behavior.
- Add `OpenLockedRootWithRecoveryBudgetReceipt` to report helper-owned
  adapter and lease close attempts separately from the legacy WAL receipt
  and exact primary open error.
- Add `OpenLockedRootWithRecoveryBudget` to combine the existing locked
  owner and selected-WAL budget with one sorted, count-bounded recovery
  snapshot; the created LOCK entry counts toward the cap.
- Add a public owner composing existing directory discovery, held tables, and
  writable WAL recovery for read/write access to an existing LevelDB.
- Document exclusive directory ownership and opt-in Linux LOCK handling.
- Add opt-in locked creation of a minimal LevelDB namespace with no-replace
  CURRENT publication.
- Refuse locked creation in directories containing unrelated files, including
  orphan WALs, before any bootstrap files are created.
- Verify unsupported locked operations preserve a pre-existing CURRENT file.
- Add opt-in locked retry of recognized bootstrap projections and transfer the
  retained assessment session to the writable DB owner.

- Add locked-owner WAL rotation that durably prepares and attaches a successor
  before switching the active writer, preserving one pending old WAL for reads.

- Add locked `DB.Flush` to merge the pending and recovered WAL runs into a
  bounded SST, append its checked MANIFEST edit, and install the held table
  only after durable acknowledgement. After installation, attempt retirement
  of captured WAL names made unselected by that edit; report retirement
  failures separately from successful data installation. Add caller-held
  opaque tickets for same-owner retry after uncertain WAL retirement.

- Add explicit locked-owner cold WAL cleanup using fresh CURRENT, manifest,
  and directory discovery, with bounded same-owner retries after uncertain
  removal or directory-sync acknowledgements.

- Add opt-in ordinary, root-bound, and locked entry points for bounded selected-WAL recovery, preserving the existing SST-before-WAL admission order and one discovery snapshot.
