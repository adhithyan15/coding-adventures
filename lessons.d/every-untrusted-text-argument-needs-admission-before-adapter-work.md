---
category: Rust
---

# Every untrusted text argument needs admission before adapter work

Static review of SafeX's language adapter found that replacement-template
literals and escaped braces were copied before runtime output limits were
checked. A part-count limit did not bound one long literal, and a miss could
still parse and copy the whole template.

Treat template source as another input and check its byte length before scanning
or allocation. Apply the same principle to a module library's root: a total
source budget includes it, so check it before parsing and copying rather than
relying on saturating subtraction when loading imports. Small exact-boundary
fixtures suffice to verify these admission rules.
