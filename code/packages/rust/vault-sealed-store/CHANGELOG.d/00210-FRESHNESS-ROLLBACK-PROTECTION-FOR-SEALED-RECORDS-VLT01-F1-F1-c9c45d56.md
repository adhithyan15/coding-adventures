- **Freshness: rollback protection for sealed records** (VLT01 F1-F10,
  #13980 P1.20). Before this, someone who could write the storage directory
  could put back an older ciphertext file and it would still verify. That
  undid a rotated secret, a narrowed policy or a delete.
  - Each namespace now has a sealed index at
    `__vault__/freshness/<namespace>`, holding key, generation,
    live/tombstone/legacy state and the live record's AEAD tag. The tag
    means a generation names exactly one record, even if a put ever reuses
    the number.
  - Records are written in format 2, which carries a `generation` bound
    into the body AAD.
  - On `get`, a record older than the index, a resurrected delete, a v1
    file over a migrated record, and a missing index all read as `Tamper`.
  - Writes are crash-safe. `put` writes the record first, and a record
    ahead of its index is accepted. `delete` writes the tombstone first.
  - Every write first reconciles: it absorbs any authentic record that is
    ahead of the index. A stale index, whether from a crashed put or an old
    copy put back, therefore never becomes the floor the write seals. A
    running store also refuses an index older than one it has already seen
    (the epoch floor). Both came from the security review, which showed a
    generation-reuse attack and an index-laundering attack against the first
    draft.
  - `delete` tombstones at one past the reconciled generation, including for
    keys the index has never seen. An uncommitted record hidden during the
    delete therefore cannot come back. The tombstone is never taken from
    plaintext metadata. Generations are bounded to `i64::MAX`.
  - Migration skips a v1 record that does not parse or decrypt, so one bad
    file cannot block writes to its namespace. A record still under a
    retired KEK stops the migration with an error instead, because resuming
    `rotate_kek` recovers it.
  - A namespace written by the previous release migrates on its first
    write, crash-safe at every step. Migration refuses to adopt format-2
    records it finds without an index, because adopting them would launder
    a rollback.
  - `rotate_kek` re-wraps the indexes.
  - What remains (F10): a consistent snapshot of a namespace's records
    *and* its index is still accepted.

### Changed

