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

The LANG100 source gate initially copied private selected-run helper names from a
later feature branch. A compile failure exposed the dependency, but a second
attempt still called the ordinary runner, which recompiled the program and did
not expose its process status. The corrected gate added a small test-local seam
that accepts the already compiled IIR, invokes BEAM once, and returns the actual
`Output` while saving the BEAM file and process streams. Its four source cases
then observed the exact `Trap.DivZero` marker and wrapper status; separate
valid-IIR controls confirmed that either non-integer operand still produces
Erlang's `badarith`.

For future backend gates, inspect the APIs on the intended base before copying
test infrastructure. Keep the source compile and backend execution connected
through the same IIR value, and capture observations at the real process
boundary instead of fabricating status files. Treat compile/setup failures as
excluded attempts, not semantic results.
