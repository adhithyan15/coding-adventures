---
category: Testing & coverage
---

# Import guards must accept the built-in optional fromlist value without weakening module checks

The first CAS file-like-provider regression guard iterated `fromlist` directly.
Python's normal `import re` passed None, so the guard failed before it tested
any CAS resource boundary. Normalize that optional argument to an empty tuple
for inspecting requested names, while forwarding the original value to the
real import function. Keep the module-name deny check active regardless of
whether a fromlist is present. A harness argument mismatch is not evidence
that reusable code attempted a resource access.
