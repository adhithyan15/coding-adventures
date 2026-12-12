---
category: Python
---

# Remove local aliases when replacing qualified fixture helpers with direct imports

Cleaning up a nested test-helper reference replaced a qualified resolution
constructor with a direct import but left a local alias assignment in place.
The resulting `resolution = resolution` shadowed the import and raised
UnboundLocalError before any inert fixture could be constructed. Remove the
obsolete assignment together with the qualification change. Run Ruff and the
focused fixture suite before starting dependent verification; this test-only
change did not affect the separately running pinned native capture.
