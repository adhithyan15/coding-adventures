---
category: CI & GitHub Actions
---

# Shared model job guards must scope failure dispatch to their own named payloads

NN62's original propagation oracle counted every Node command in the shared
compiler job. A valid fifth independent model step therefore made the guard
fail before it could test any owned failure. Private valid workflow edits also
showed that substring checks admitted renamed, suffixed and masked owned
payloads, extra helper environment, and a masked dependency install.

Commit the contract amendment and actual failing regressions before repair.
Select unique owned step names in workflow order, check their exact command
and helper environment, and inject failures only into those required payloads.
Let unrelated steps coexist. Keep the independent Torch guard and actual
registration/bootstrap controls. A grammar compatibility fixture does not
establish execution or implementation of another model, and a bounded profile
is not a proof of arbitrary YAML or shell behavior.
