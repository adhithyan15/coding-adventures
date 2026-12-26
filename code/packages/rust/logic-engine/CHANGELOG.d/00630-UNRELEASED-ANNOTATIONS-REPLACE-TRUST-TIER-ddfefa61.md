## [Unreleased] - author annotations replace the trust tier

- **Breaking:** `TrustTier` and `Provenance::trust_tier` are removed.
  `Provenance::new` takes a source and a locator; `consensus` and `empirical`
  constructors are removed.
- `Provenance::annotations` (ordered map) and `with_annotation`. The engine
  carries it and never reads it (ADJ-ANNOTATIONS).
