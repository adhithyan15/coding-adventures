---
category: Security boundaries
---

# Separate repository data origins from language-lane source origins in boundary rows

D21l initially appended TypeScript package source files to a repository-origin
row used for shared schema/catalog data. sync-boundary rejected the first file
with REPOSITORY_SOURCE_ROLE_INVALID and exit2 before writing projections.
The unchanged model intentionally reserves repository origin for non-lane data;
implementation source must use its registered language origin. Node fixture
tests independently passed, but that did not validate the failed boundary.

Preserve the repository catalog row exactly and declare a separate finite
TypeScript-origin cross-package row for the same consumer. Refine the spec
before the correction, retain all other rows and schema rules, then run the
unchanged synchronizer and all affected checks on the corrected document.
Do not weaken origin validation, add a wildcard or retroactively call the
rejected synchronization successful.

The next attempt used the descriptive source-first inventory as the new row's
input order. It also safely refused before writing: inputs require UTF-8 path
order. Refine that explicit contract, sort the exact finite inventory without
changing membership, and keep Go fallback/graph expectations canonical as well;
the graph exporter already sorts its input union.
