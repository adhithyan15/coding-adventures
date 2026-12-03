---
category: Testing & coverage
---

# Check whether a report renderer returns a string before joining its result

A new script-pace test called `.join()` on `renderCurriculumGapReport`, which
already returns a complete string. The assertion failed before reaching the
real-corpus check. Inspect the renderer's return type and existing callers;
several neighboring renderers return arrays, so their names alone do not tell
you which interface you are using. Keep the full report assertion, fixing the
test rather than changing the production renderer's established return type.
