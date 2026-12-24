---
category: Testing & coverage
---

# Persist negative-test output before asserting its diagnostic categories

The D21l preimplementation Go tests correctly failed because production still
tracked only the original two inputs. A wrapper additionally required a later
cache-path diagnostic, but the test's earlier selection assertion had already
stopped that method. The wrapper raised AssertionError and discarded captured
output, obscuring the expected refusal. This was not a production pass.

The repeated run persisted exit/stdout/stderr before checking. It demonstrated
the actual missing selection, missing hash tracking and old two-input graph;
the corrected wrapper matched those observed categories. Keep the failed
wrapper distinct, and retain negative-run diagnostics before asserting them.
Do not infer an unexecuted later assertion from an earlier expected failure.
