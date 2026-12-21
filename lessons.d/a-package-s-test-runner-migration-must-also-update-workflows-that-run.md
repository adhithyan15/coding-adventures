---
category: CI & GitHub Actions
---

# A package's test-runner migration must also update workflows that run its steps outside BUILD

Vitest exit wave 40 (#21794) moved `typescript/neural-framework` to `node:test`
plus `@coding-adventures/test-bootstrap` and updated its BUILD. CI still failed
in `neural-framework-conformance / native-training-and-checkpoint-exchange`
with `TS2307: Cannot find module '@coding-adventures/test-bootstrap'`. The
reusable workflow `.github/workflows/neural-framework.yml` runs the package's
install, build and test commands itself instead of running BUILD, so it never
installed test-bootstrap.

Fix: make the workflow step mirror BUILD (install and build test-bootstrap,
build matrix's compiled entry, then build and test).

Do differently: when a migration changes a package's install or test
commands, `grep -rn "<package-path>" .github/workflows/` and update every step
that runs the package outside BUILD in the same change. Better still, have the
workflow run the package's BUILD lines, so there is only one copy to keep in
sync.
