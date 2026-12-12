---
category: CI & GitHub Actions
---

# Ordinary Go CI needs the same namespace prerequisites as the strict sandbox lane

PR #20824's ordinary Ubuntu build failed its actual static-tool native fixture
with `RESIDUE`, while the same source passed all eighty required sandbox tests
on both dedicated Ubuntu images. The dedicated lanes explicitly enabled
unprivileged user namespaces; the ordinary Go lane only inherited that setup
when an unrelated Forme suite happened to be selected.

Prepare the host prerequisites before ordinary Go package tests as well as
strict sandbox tests. Gate the setup on Linux and selected Go packages, so a
dependency-triggered Kiln build is covered without relying on a Kiln path gate.
Keep setup failures fatal and retain all runtime assertions and fail-closed
residue behavior. The discarded helper stderr did not identify an errno in
this failure: record the observed provisioning mismatch and verify the repair
with the actual generic build instead of claiming a proven syscall cause.
