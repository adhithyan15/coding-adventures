---
category: Testing & coverage
---

# Compare regenerated fixture bodies separately from their current boundary pins

Independent D21e review correctly checked exact original TypeScript and Go
tests, then added an overstrong premise that the new neutral corpus case must
also equal its old shelf byte for byte. That proof failed because the case
correctly carries this checkout's regenerated boundary digest. The failed
inspection was not a pass or a source security finding.

Compare the complete case body after accounting for exactly the one intended
boundary_sha256 pin. Require every candidate, expected value, limit and all
other bytes unchanged. Also prove every pre-existing changed case is only a
current-base digest substitution, then repeat the complete provenance proof
rather than promoting the earlier partially completed inspection.
