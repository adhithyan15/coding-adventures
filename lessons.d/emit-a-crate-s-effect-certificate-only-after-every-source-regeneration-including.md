---
category: CI & GitHub Actions
---

# Emit a crate's effect certificate only after every source regeneration, including brick-proofs index

On the brick-kit B1a branch a merge emitted `brick-models/effect_certificate.json` and only then ran
`brick-proofs index`, which re-sorted `src/models/mod.rs`, so the committed `source_digest` no longer
matched the sources. Run every generator that writes source first, emit the certificate last
(`coding_adventures_ca_capability_analyzer -- --dir . --emit-cert effect_certificate.json` in the
crate), and confirm that a second emit produces no diff.
