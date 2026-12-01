# DB-E184 through DB-E187 — Publish the opt-in Go witnessed WAL

Deliver the verified witness format, publication, recovery and
checkpoint advance in dependency order. Preserve the existing
legacy record encodings, append and restart behavior.
[Witness design](DB12d6b-go-wal-commit-witness.md) · [Legacy checkpoint release](DB-E163-go-wal-checkpoint-restart-release.md)

| Item | Scope | Admission |
|---|---|---|
| DB-E184 | Commit witness, fixed witness page, mixed entry decoder and mixed physical rank scanner | Publish `bae777ed852`, `3ca10ea5967`, `7f413ef0ebc` and `715f4f5f419`. Preserve legacy dispatch and every earlier scanner boundary. |
| DB-E185 | Pure witnessed preparation and raw capture in the legacy reservation | Publish `a8cc7395a14` and `cd645af8b79`. Reserve the whole transaction before any effects and preserve legacy capture and all four controls. |
| DB-E186 | Witness publication and Ready data gate | Publish `8d6e1c4ccb9` and `3297a6933e8`. Verify exact slot barriers and application only after a successful witness acknowledgement. |
| DB-E187 | Recovery plan, reopen and witnessed epoch advance | Publish `d9d1846041d`, `f89aaf386af` and `e3142db85b4`. Verify the complete stable recovery and reset transition through every published rank. |

Compose each item from fetched main after its dependencies merge.
Carry the exact specifications before source and verify the approved
module closure, changes to the build graph and emitted native recipes.
Repeat both Go lists, race, vet, tidy, the recorded fuzz targets,
named controls, 386 and repository metadata checks on each release
tree. Confirm exact native package results and both required gates.

The witnessed release preserves the original WAL bytes during Ready
replay. Advancing the checkpoint qualifies full redo before publishing
the authorization to clear the reservation. Durable-frontier suffix
truncation has its own backlog item and evidence model.
