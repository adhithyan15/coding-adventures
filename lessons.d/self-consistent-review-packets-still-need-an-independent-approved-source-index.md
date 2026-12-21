---
category: Security boundaries
---

# Self-consistent review packets still need an independent approved source index

The first clinical-review loader checked an archive's inventory hashes, exact
paragraph-to-article byte mappings and review-to-packet hashes. Security review
correctly found that these checks established internal consistency, not approval
of the claimed source corpus. A packet cannot authenticate its own clinical
source identities or attribution merely by carrying matching hashes.

Freeze a separate installed source index from the approved locked corpus.
Validate original file identities, complete article provenance/canonical hashes,
creator/copyright attribution, cohort order and paragraph maps against that
index on every load, comparison and export. Keep tests' alternate authorities
explicitly injected; expose no production CLI override. The installation itself
remains trusted and authenticated software publication is a separate boundary.

Keep provenance and clinical review distinct. Approved source bytes and two
consistent annotations do not establish medical truth or software-verified
clinical qualifications.
