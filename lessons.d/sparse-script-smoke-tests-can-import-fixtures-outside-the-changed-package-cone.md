---
category: Testing & coverage
---

# Sparse script smoke tests can import fixtures outside the changed package cone

The bounded source-reader extraction's14 controls passed, but broad VER35
discovery imported the existing release-floor fixture module. That module reads
the Rust ct-compare report, shared assumption buckets/catalogue and the
TypeScript ct-compare manifest outside the initial scripts/specs sparse cone.
Materialize those existing fixtures and rerun the full intended51-test suite;
do not report missing sparse paths as source-reader regressions or skip the
release-floor checks. Inspect helper imports and their fixture paths together
before broadening tests, rather than discovering assets one failure at a time.
