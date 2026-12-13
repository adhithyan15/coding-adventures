---
category: Python
---

# Run ruff immediately after adding a Python module so unused design-stage imports do not survive into review

The first lint run found an unused `Iterable` import left over from the report
tool's design sketch even though the final signatures used only `Sequence`.
The unit tests could not expose a dead import, but the repository requires all
Python to pass ruff. Run focused ruff alongside the first focused test run, and
remove imports as soon as the corresponding design path is dropped.

The pinned-input fixtures nested context managers around refusal assertions.
Focused Ruff required SIM117 combined contexts; its safe auto-fix did not
rewrite them. Combine the contexts explicitly while preserving assertion and
descriptor-owner exit order, then rerun the refusal/closure tests.

The archive's borrowed BinaryIO adapter repeated SIM117 with two nested
resource contexts. Combine them while keeping pinned-owner entry first and
wrapper exit first, so descriptor lifetime stays unchanged. The lint guard
must pass before any subsequent archive/gate checks are counted as run.
