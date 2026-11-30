---
category: Testing & coverage
---

# Pin public API identity instead of hashing its whole export module

HWEB28's source-linked verifier hashed the entire package `__init__.py` to
pin one public parser alias. A later profile added an unrelated public export
and changed that file's hash, so the HWEB28 check failed even though its
parser and shared semantic dependency were unchanged.

Pin the parser implementation and the source files that define its shared
semantics. Then import the package-level function and the function from the
pinned implementation module and assert object identity. This still detects
an alias redirected to a different implementation, while allowing independent
profiles to extend the package API without invalidating old evidence.
