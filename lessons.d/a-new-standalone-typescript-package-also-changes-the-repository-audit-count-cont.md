---
category: Workspace & package metadata
---

# A new standalone TypeScript package also changes the repository audit count controls

The snapshot catalog package deliberately owns its compiler configuration instead
of extending a workspace config. The full portability audit passed, but its
repository contract test still expected 546 projects and failed on the actual
547. Self-contained configuration removes the shared-input dependency, not the
need to account for the new project in repository-wide audit controls.

Read every current assertion and the real audit summary. Update only the counts
whose defined classification changed by this package; retain all invariant zero
issues and other exact expectations. Record and rerun the complete audit test,
not just the script that had already passed. Do not weaken the assertion or
change the auditor to hide the package.
