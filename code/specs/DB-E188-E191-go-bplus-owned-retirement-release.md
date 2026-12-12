# DB-E188 through DB-E191 — Release durable B+ page retirement and reuse

Release the Go page retirement path in dependency order. Preserve the
old page generation until clearing and reusable ownership satisfy their
durability boundaries.
[Database backlog](DB00-database-backlog.md) · [Routed deletion release](DB-E175-go-bplus-routed-delete-release.md) · [Witnessed WAL releases](DB-E184-E187-go-witnessed-wal-release.md)

| Item | Scope | Exact source |
|---|---|---|
| DB-E188 | Empty-right-leaf planning, capture and legacy publication, plus whole-tree page reference inspection with admitted layout bounds | `19c375b92a6`, `6eb88dd3d87`, `9a63a2cbe0c` and `5ae3002e035` |
| DB-E189 | Page generation reducer, ownership cell framing and placement, capture at the exact admitted width, and prepared retirement image | `13d2b13f30c`, `261a2f971f1`, `66f57f39a5e`, `a6912958f36` and `df8f0607cb4` |
| DB-E190 | Ready WAL view, atomic three-image retirement plan and publisher | `63f344212a4`, `d0207b0b71b` and `a35fcaca807` |
| DB-E191 | Reuse checkpoint admission, active WAL and tree fences, ordered clearing and reusable ownership publication | `5dd00840253`, `cb8b39d10c4` and `aeef1a30adc` |

Compose from fetched main when the preceding scope has merged.
Include the matching specs and packages and admit the exact declared
module and test closure. Keep the build graph and recipes scoped to
these packages. Repeat both lists, race, vet, tidy, portable 386,
guided inputs, named controls and metadata on each release.

For retirement, verify the actual five-record commit rank and the
left sibling, parent and ownership images. For reuse, verify that
every protected tree reference or active WAL image blocks its page, the clear
acknowledges before the three ownership WAL records, and recovery
keeps older ownership through incomplete commits. Retain the physical
cut receipts and the legacy damaged-tail refusal. Reader lifetimes for
concurrent reuse have their own backlog item.
