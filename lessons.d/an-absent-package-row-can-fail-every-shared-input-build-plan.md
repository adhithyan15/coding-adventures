---
category: BUILD files & dependency management
---

# An absent package row can fail every shared-input build plan

A branch can carry a repository-input row before the corresponding package appears in its discovered tree, especially when two related pull requests are being combined. The detector correctly refuses to emit a partial plan when a matched consumer is absent from discovery, so a row copied across branches can break unrelated edits across the whole lane.

Before reconciling registry rows across branches, compare each exact package identity with the merged package tree. Test actual discovery and build-plan selection for a shared input, and keep a separate regression proving that a genuinely missing registered consumer still fails closed.
