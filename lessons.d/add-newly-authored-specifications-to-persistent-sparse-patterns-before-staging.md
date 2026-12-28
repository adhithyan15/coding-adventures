---
category: Workspace & package metadata
---

# Add newly authored specifications to persistent sparse patterns before staging

A new spec file was authored beside the one selected by a sparse checkout,
but staging refused it because the persistent sparse definition selected only
the old spec. No source or index content was lost.

Before staging a new specification, add its exact repository-relative path
to the persistent sparse patterns. Keep the original working file and verify
its bytes; do not force checkout, discard it, or bypass sparse checks as a
substitute for fixing the intended materialization scope.
