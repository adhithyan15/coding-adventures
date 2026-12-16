# Changelog: `brick-models`

## 0.1.0

- New crate (ING05 K3, #21571): the independent models of the brick kit.
- `models::ripple_adder`: `AdderModel`, `Fault` (none, carry-in inverted, carry-out dropped),
  `native(w)`, `FILES`, widths 1..=32.
- Generated `models/mod.rs` index (`merge=union` in `.gitattributes`).
- Depends on `hw-proof` only; effect certificate committed.

## 0.1.1 (K3 review round)

- README says `checked`, not `proved`; documents what the conformance scan binds (the listed model
  text is the file on disk; no hidden imports).
