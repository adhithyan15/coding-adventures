---
category: Testing & coverage
---

# Scope a code detector only to prefixes containing supported source files

A no-monkey-patching invocation included an inert grammar-data directory as a
separate scope. The policy correctly refused that prefix because it contained
no supported source files. This was an invocation error, not a clean scan of
the grammar and not a reason to change the detector or its ratchet.

Retain the refused invocation, rerun on the actual package source prefix, and
report its file count. Use the grammar consumer's independent regeneration and
projection tests for the data contract. Do not represent a successful package
scan as coverage of a separately unsupported file type.
