---
category: Testing & coverage
---

# Replay bindings live in immutable case manifests rather than convenience summaries

The first rulebook-correction integration assertion looked for an interpretation
hash in `create_case`'s convenience return value. That summary exposes the case
identity and verification state, while the immutable `record.json` owns the
per-file bindings. The underlying CPU correction passed; the assertion used the
wrong interface. Its initial binary lookup also counted parents from a directory
as though it were counting from the test file.

Read a documented binding from the case manifest or compare the retained
interpretation bytes directly. Anchor repository-relative binary paths to the
test file consistently with neighboring tests. Do not weaken replay checks or
invent extra summary fields to accommodate a mistaken test assumption.
