# DB-E172 — Publish Go B+ root construction and WAL-backed edits

Release the root write planner and its Ready-epoch transaction
wrapper. This slice seeds a vacant catalog, changes a fitting root
leaf and publishes the first root split with one WAL commit.
[Root write plan](DB13c6a-go-bplus-root-write-plan.md) · [Root transaction](DB13c6b-go-bplus-root-transaction.md) · [Ready checkpoint](DB12d4-go-wal-ready-commit.md)

Carry the exact root planner from `ee8c506e36b` and the exact
transaction from `62eba6298cb`. The lower page edits, read path
and storage contracts already have their own release slices.
Introduce each contract before its implementation.

Check the split images in left leaf, right leaf, internal root and
catalog order. The left image retains the original leaf page ID.
Confirm typed refusal for occupied destinations, a vacant or malformed
catalog, a refused allocation read and an unready log. After a
write or barrier interruption, reopen and compare the complete
tree, ordered leaf scan and persisted frame boundaries.

Run both command lists, race, vet, tidy, guided inputs, clean
mutation controls and the repository metadata suite on the exact
release closure. Verify the native CI builds and gates before
automatic merge, then compare every reviewed path on fetched main.
