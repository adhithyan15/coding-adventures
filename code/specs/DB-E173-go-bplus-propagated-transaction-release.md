# DB-E173 — Publish Go B+ insertion through deeper roots

Release the bottom-up insert and split plan and its Ready WAL
transaction. A leaf split can propagate through more than one
internal level. The transaction publishes every changed page and
an updated catalog together when it grows the root.
[Write propagation](DB13c7c2-go-bplus-write-propagation.md) · [Propagated transaction](DB13c7d-go-bplus-propagated-transaction.md)

Carry the verified planner from `5f5f0026baf` and the transaction
from `4691bb62ef1`. Keep the captured path and exact allocation
admission in the dependency closure. Introduce each contract
before the implementation.

Compare a fitting edit, a split absorbed by an ancestor and
a cascade that grows the root. Preserve exact image order,
vacant destination and Ready admission, lookup and scan parity,
and detached images. Recover the complete pre- or post-transaction
tree around every write or barrier interruption.

Run both command lists, race, vet, tidy, guided inputs, clean
mutation controls and the repository metadata suite on the exact
release closure. Verify native CI and both gates, then match
every reviewed path to fetched main after merge.
