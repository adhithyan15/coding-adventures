# DB-E192–E199 — Release the Go banked frontier and concurrency foundations

Publish each storage contract with the evidence for its supported
claims. Keep the banked frontier available to later engine work
and the concurrency fixtures available to native CI.

| Release | Scope |
|---|---|
| DB-E192 | Frontier record, three-copy selection evidence, and two-bank selection |
| DB-E193 | Four-copy physical capture and reconciliation, including the earlier three-copy entry points |
| DB-E194 | Two-bank publication and the bounded physical WAL prefix reader |
| DB-E195 | Positioned redo planning and Ready frontier admission |
| DB-E196 | Suffix clearing, captured redo application and Ready frontier reopen |
| DB-E197 | Worker state, bounded replay, scheduled workers and parallel workers |
| DB-E198 | Exclusive device intervals and completed register history checking |
| DB-E199 | Ready WAL and B+ histories exercised on memory and timed HDD |

Keep the documented three-copy publication counterexample in
the first scope. The two-bank release carries the ordinary
physical-cut guarantee. Preserve existing redo and capture
entry points wherever a scope adds an API.

Before each release, verify its exact dependency and fixture graph
on fetched main. Run the affected Go command lists, independent
oracles, race, vet, guided inputs, negative controls and 386 checks.
For physical changes, compare the exact durable images, failure
positions and retry receipts. For worker changes, check actual
overlap, callback joining and real-time history constraints.
Qualify native CI selection and confirm the exact merged scope
before publishing the next dependency.
