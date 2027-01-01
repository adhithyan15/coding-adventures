---
category: Testing & coverage
---

# A public API RED needs portable setup and valid collaborators

A regression can fail at the intended stub and still be unusable as acceptance
coverage if it depends on one developer's private receipt path or passes inert
objects where the public API requires working collaborators. Once the stub is
replaced, that test fails for setup reasons instead of checking the feature.

Keep audited-data integration checks in an external caller harness that injects
bytes. Package tests should use owned rows and valid local collaborators. For
public API REDs, wire the same valid adapters the green implementation must
support; keep setup/import failures distinct from the intended missing-feature
failure.
