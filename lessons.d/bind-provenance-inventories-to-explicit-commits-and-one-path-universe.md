---
category: Testing & coverage
---

# Bind provenance inventories to explicit commits and one path universe

D21 integration review's final counter expected79 preserved owned paths while
comparing dynamic HEAD with an earlier reviewed stack and a narrower path set.
HEAD had advanced by an announced lesson-only commit, and the earlier reviewed
stack also excluded the new integration contract. That script counted77 and
failed after its substantive boundary/derived-source proofs had passed.

The reconciliation used immutable commits: the merge against its spec-first
parent preserved79 paths; the later existing-lesson edit left78 equal to that
parent; comparison with the older reviewed stack additionally excluded the
integration-contract change and left77. Both entire Node trees stayed exact.

Fix commit references and define the same expected path universe before
asserting cardinality or blob/mode equality. Keep intentional reviewed doc
exceptions explicit, rerun the complete blocked proof and preserve the failed
counter as failed validation. A revision/count-premise error is not source drift
or a security finding, and a corrected count alone is not a preservation proof.
