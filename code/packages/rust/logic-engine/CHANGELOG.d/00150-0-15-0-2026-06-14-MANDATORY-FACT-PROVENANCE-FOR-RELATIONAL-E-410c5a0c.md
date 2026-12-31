## [0.15.0] - 2026-06-14 — mandatory `Fact::provenance` for relational edges (MYCIN-2026 REL-2)

### Added / Changed (breaking)

- **`Fact::provenance: Provenance`** (mandatory — every fact is accountable) +
  the `Fact::with_provenance(p)` builder. A ground relational edge (adj-lang's
  `relate` clause) lowers to a `Fact` that carries its citation, so a binding
  query's answer (`? deficient_in(tay_sachs, $E)` → `hexosaminidase_a`) is
  returned WITH a proof — the byte-provenanced source that justifies the edge.
  Ordinary `observe`d facts carry `Provenance::unattributed()` — the explicit
  "no source" value, not a silent `None`. **Breaking:** the field is `Provenance`,
  not `Option<Provenance>`; the two `Fact` builders default it to
  `Provenance::unattributed()`, so all existing construction sites compile
  unchanged, but any code matching `fact.provenance` as an `Option` must adapt.
  `add_fact` preserves it.

