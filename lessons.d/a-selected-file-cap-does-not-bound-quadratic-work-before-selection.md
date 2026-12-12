---
category: Security boundaries
---

# A selected-file cap does not bound quadratic work before selection

Security review of PR #20824 found that native planning compared every selected
candidate against every nested BUILD directory before enforcing the 4,096-file
execution-input cap. A wide tree could spend quadratic CPU time on nested
package exclusion even when very few files survived selection. The bounded
inventory entry count did not make that earlier computation inexpensive.

Use the existing boundary map to check each candidate and its slash-delimited
ancestors. Apply the same predicate to regular and special entries, preserving
exact path-component semantics and near-prefix controls. Review the work
before an admission cap, not just the eventual retained set. Semantic/parity
tests and the depth-bounded loop establish this repair without a timing gate
or a synthetic performance claim.
