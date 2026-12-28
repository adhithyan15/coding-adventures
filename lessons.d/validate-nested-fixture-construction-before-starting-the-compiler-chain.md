---
category: Testing & coverage
---

# Validate nested fixture construction before starting the compiler chain

A one-shot fixture-preparation command had an unclosed nested Python container.
The fail-fast command stopped before writing the new ledger or starting Cargo;
the existing fixtures and source remained intact.

Keep nested hand-authored cases legible, validate the preparation script first,
and only then start the compiler/projection step. Never regenerate expected
members or source ranges from the frontend under test to repair such an authoring
error; syntax fixes must preserve the independently specified observations.
