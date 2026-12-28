---
category: Testing & coverage
---

# Paired scores must preserve each source gold denominator before resampling

Independent security review of the unpublished grouped-bootstrap candidate found
that bounded TP/FP/FN values alone do not establish a paired evaluation. A parent
(1,0,1) and candidate (1,0,0) silently remove one gold frame and can report an
invalid gain. Issue #23972 logged this before correction or public release.

Require parentTP+FN == candidateTP+FN per source row before any resampling call.
Test both decreased and increased gold with an observing provider and assert zero
calls. Keep source IDs, annotation masks and semantic/dependency grouping bound at
the application layer too: matching count shapes do not prove matching labels or
clinical truth. Preserve the rejected source epoch and re-review the corrected
exact tree. This changes no model, dataset, TEST result or promotion gate.
