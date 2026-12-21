---
category: Testing & coverage
---

# Synthetic training adapters must freeze loaded code before generation and recheck immediately before publication

The first assistant-synthetic adapter read current code hashes only after a
long generation operation. A software edit could therefore attribute behavior
of old loaded functions to newer on-disk bytes. Training checked before final
evaluation, leaving a second long operation before publication. Independent
security review found the gap before publication. The first training attempt
was interrupted deliberately; its logs and source snapshot are retained.

Freeze the relevant source identities at import, check before generation,
training and inference, and recheck immediately before publishing outputs.
Record that captured identity in producers. Use the declared dataset context
rather than selecting the architecture from held-out note lengths. Generation
can hash selected numeric source files without importing NumPy/JAX.

Check update refusal in an isolated copied application. Do not mutate the
repository's running modules or alter a real model's source pins to make an
old run appear current.
