# MED10 — Attempt-scoped final evidence transactions

The final evaluator needs a durable claim before exposing heldout input and
immutable complete evidence bodies after it. This slice publishes the bounded
provider-neutral transaction controller, not an OS adapter or model result.

A consumer supplies one already-attenuated attempt store with `claim(bytes)` and
`stage(Part)` capabilities. Claim and commit return the exact Part receipt; a
mismatch is failure, never permission to retry. A staged writer accepts bounded
byte chunks, then atomically commits a complete object if absent. Its context
must preserve failed evidence and release resources on every exit. No provider
may turn deleted/corrupt/partial evidence into a fresh attempt.

The controller validates closed evidence names, byte budgets and SHA256 receipts.
It marks the attempt blocked BEFORE each effect, becoming active only after an
exact complete receipt. Exceptions, bad receipts and interruptions keep it
blocked. Any second claim or duplicate body is rejected before calling providers.
There is no reset, retry, overwrite, fallback backend, model selection or upload.

The package contains no filesystem, network, process, clock, randomness or SDK
operations. Its capability profile covers core code only. Real stores must
separately declare and obtain their own nonempty host/transitive grants. This
manual narrow Protocol is a generation gap; no generated enforcement, runtime
sandbox, authenticity or hostile-provider atomicity is claimed. Memory and
remote-like recording controls qualify the contract, not real cloud durability.

Source provenance: frozen private F3 epoch d773ce317722b72d7541e5a30c32a96f38ab9b2c2c2df540048bfa4e4e76d8d6,
DiskOutput source aedfee98711fefbcd34b74260a796b5521a9c492d8a922f0d67c798ad2373d7d.
Its actual POSIX interruption/no-overwrite controls remain separate application
proof, with fsync/link/flock/platform authority and signed approval required.
This extraction preserves no-retry/one-shot semantics without changing frozen
F3, any active trainer, heldout, published model or acceptance gate.

A provider context may suppress a write/commit/validation/cancellation exception.
Therefore normal context exit alone is insufficient: record successful commit
only after exact receipt validation inside the context, and require that witness
after exit before reactivation or return. Otherwise remain blocked and raise.
