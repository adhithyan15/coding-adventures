---
category: Testing & coverage
---

# Keep LLVM diagnostic streams separate from structured coverage exports

An attribution probe combined llvm-cov export with its diagnostic dump across
all linked dependency sources and decoded the entire output as UTF-8 JSON.
The diagnostic stream contained non-UTF-8 bytes, so the development probe stopped
before producing an attribution artifact. No compiler source or tests changed.

Use source-selected export without a dump for structured JSON. Collect the
separate report/dump invocation as bytes, retain stdout and stderr independently,
and escape undecodable diagnostic bytes for display. Hash original structured
artifacts and never treat a lossy diagnostic rendering as an exact JSON export.
