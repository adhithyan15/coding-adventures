# DB-E199 — Release concurrent Go WAL and B+ history checks

Publish two verification packages that invoke the real Go storage entry
points with overlapping native clients. Both record invocation and response
events, check the single-key register history against its sequential model,
restart from durable media, and reconcile the observed history with the WAL.
Exercise the storage entry points with generated histories and retain the
independent checker corpus and timed HDD cases.
[Ready WAL histories](DB14c3b1-go-ready-wal-concurrent-history.md) ·
[B+ histories](DB14c3b2-go-bplus-concurrent-history.md) ·
[Generated client tests](DB14c3b1a-go-guided-storage-client-histories.md)

| Package | Reviewed base | Checks to repeat |
|---|---|---|
| `storage-wal-concurrent-history` | `303e8748c4f` | Generated memory histories from `0b99e22fc4b`, timed HDD cuts, refused incorrect epoch, cold restart and physical commit order |
| `storage-bplus-concurrent-history` | `b82e4076fe9` | Generated catalog lookup and propagated upsert, exact WAL receipts through two cold opens, timed HDD cuts, and real-time witness replay |

Compose after the checked history packages are available. Validate both
native command lists, race instrumentation, offline module closure,
Linux/386 execution and Windows compilation. Run the two generated storage
corpora and the two checker corpora with 100,000 inputs each. Confirm each
named control and timed HDD case. Confirm the two additions in the repository
graph, run the metadata checks and verify native CI selected both packages.
