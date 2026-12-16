## Unreleased (proposal only)

### Added
- `ingot4-ids.proposed.json`: three more **proposed**, unsigned ids named by ING05 (the ingot brick
  kit, slice K1b): `cut.rom.function-of-address`, `cut.sram.contract` and
  `gate.cdc.async-input-synchronised`. Same status as the other nine: assumed or floor, never
  discharged, reported by `ca-assurance-report --check-hw-claims` as open and unsigned.
  The `cut` family prefix is not in VER13's family list (`FAMILIES` in `catalogue.rs`), so signing
  `cut.rom.function-of-address` and `cut.sram.contract` needs the owner to add the family or rename
  them; the proposal reader accepts them as they are because it checks only the id grammar.

### Unchanged
- `catalogue-v1.json`, `buckets-v1.json`, `evidence-kinds.json` and `non-claims.json` are byte-identical.
  No report's catalogue pin changes. No `evidence-kinds.json` row was added: receipt row ids
  (`gate/brick/<name>/<slug>/<obligation>`) are read by `ca-assurance-report --check-hw-claims`
  as plain tokens, never matched against an evidence-kind pattern, so a row would pin nothing and
  would change the digest every committed `assurance_report.json` carries.
