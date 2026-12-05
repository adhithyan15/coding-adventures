---
category: Testing & coverage
---

# Mock artifact references resolve within their owning language directory

A new extra-form fixture resolved an assessment contract's `mocks/a1/...`
reference against the corpus root, where the file does not exist. Production
resolves that reference against the owning language directory. Use the same
base for fixture reads and writes; a fixture helper taking corpus-relative
paths needs the language prefix explicitly. Keep this distinct from the
contract's intentionally track-relative path.
