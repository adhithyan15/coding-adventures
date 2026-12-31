### Scope Mosaic capability checks to changed crates

- Source, documentation, and per-crate data changes check the affected
  crates. Missing data inherited from `main` stays with the affected crate
  and is still reported by full reconciliation.
- Changes that can alter the crate set continue to check drift across it.
