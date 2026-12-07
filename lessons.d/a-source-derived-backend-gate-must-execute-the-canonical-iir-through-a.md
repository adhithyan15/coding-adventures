---
category: Testing & coverage
---

# A source-derived backend gate must execute the canonical IIR through a base-available runner

A copied gate referenced selected-run hooks that existed only on a later feature
branch, then expected the normal BEAM runner to preserve output/status files it
does not produce. The first failure was a test compilation error, and a follow-up
runner version compiled but evaluated the wrong branch, so neither was semantic
evidence.

Before adding a source-to-backend gate on a fresh base, inspect the exact base
runner API. Compile the source once, pass that same canonical IIR directly into
the backend, and make the narrow runner return the actual process status,
stdout, and stderr. If artifacts are required, write the emitted backend module
and real process outputs from that same invocation. Do not synthesize status
files or import helper names from a branch that is not part of the base.

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
