---
category: Testing & coverage
---

# Discover metadata test filenames before selecting a focused check

A read-only rg query named guessed capability metadata and portability test
files. Both paths were absent, so the query exited two; no tests ran. The actual
repository has independently named taxonomy and TypeScript config-portability
modules, and metadata guards may live at a different script level.

List tracked candidate filenames first, select exact observed paths, then read
their classes and entrypoints before choosing a local lane. Preserve the failed
discovery separately from verification results; a nearby name is not evidence
that a test exists or ran.
