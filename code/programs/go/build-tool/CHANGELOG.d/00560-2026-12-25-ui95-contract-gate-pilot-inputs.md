# 2026-12-25: select the Mosaic contract gate for its pilot inputs

`rust/mosaic-warrant-gate` (UI95 W1) is now selected when a pilot contract or a
piloted toolkit component changes. It selects that one package, in place of a
repository-wide check.

A test also pins the `ci.yml` step "Reconcile component contracts" (UI95 7.2),
which runs on full builds of `main`.

Selection is by prefix, so new themes and pilot directories are seen. A change
to `ci.yml` also selects `go/programs/build-tool`, so the pin test runs.
