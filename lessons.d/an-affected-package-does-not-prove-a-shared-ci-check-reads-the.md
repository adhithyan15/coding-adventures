---
category: CI & GitHub Actions
---

# An affected package does not prove a shared CI check reads the changed source

An OCaml graph edit legitimately affects the OCaml build-tool package through
its dependency graph. The `contracts-build-tool-conformance` job, however,
runs Python schema, corpus, and boundary checks; those checks do not read the
graph implementation. Matching the shared job on the affected package made
graph PRs pay for an unrelated contract suite. Removing package selection
does not remove the OCaml package's own BUILD.

Before pushing a CI selector change, read the exact workflow commands and
their imported modules and data inputs. Check the normal Go build plan for
a near but unrelated change and for actual direct inputs. Keep direct source,
fixture, schema, and test edits selected; preserve registry/workflow and force
fail-open behavior. Pin both selected and skipped outcomes in a test so a
future package dependency cannot silently restore unrelated fanout. Treat a
shallow clone's hash-all fallback as an invalid selection measurement.
