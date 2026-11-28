# DB-E175 — Publish Go B+ routed key deletion

Release the leaf editor, captured-path delete planner and its
Ready WAL transaction. A successful deletion changes one leaf
page. A valid miss preserves the tree and WAL.
[Leaf editor](DB13e1-go-bplus-leaf-delete.md) · [Routed plan](DB13e2-go-bplus-path-delete-plan.md) · [Delete transaction](DB13e3-go-bplus-delete-transaction.md)

Carry the exact products from `b5603d0868b`, `de66eada371` and
`10c0c47b7da`. Introduce each contract before its implementation.

Check exact found and missing keys, detached leaf images, range
admission, selected path and WAL image order. Inject each distinct
write and barrier refusal, reopen the durable image and compare
fully recovered tree bytes, point lookup and ordered scans.
Verify the strict refusal for a damaged WAL tail before data replay.

Run both command lists, race, vet, tidy, guided inputs, mutation
controls and the repository metadata suite on the exact release.
Confirm both required gates and the native builds at the reviewed
head, then verify the merged paths on fetched main.
