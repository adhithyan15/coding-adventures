---
category: Python
---

# Run ruff immediately after adding a Python module so unused design-stage imports do not survive into review

The first lint run found an unused `Iterable` import left over from the report
tool's design sketch even though the final signatures used only `Sequence`.
The unit tests could not expose a dead import, but the repository requires all
Python to pass ruff. Run focused ruff alongside the first focused test run, and
remove imports as soon as the corresponding design path is dropped.

The extern-projection controls repeated this with an unused json import copied
from a neighboring fixture. Focused Ruff stopped before the broader suite;
remove the leftover import and rerun focused lint/tests before measuring
coverage or requesting review.

The native callee transport addition also needed Ruff's multiline import
format for the new fixed-refusal helper. Run the installed lint immediately
and apply its import formatting before the next validation stage.

The42-peer capture fixture copied imports from a neighboring test before
adding its callee helpers. Ruff caught their ordering immediately; apply the
import sort before running the new fixture suite and measuring coverage.

Renaming the copied native measurement module from resolver to callee also
changes import ordering relative to the LLVM probe. Run the same import sort
before focused tests; renamed aliases do not preserve the old sorted block.

The same-context compiler control added another long two-name refusal import;
focused Ruff again required the multiline import form before fixture tests.

The pinned-input fixtures nested context managers around refusal assertions.
Focused Ruff required SIM117 combined contexts; its safe auto-fix did not
rewrite them. Combine the contexts explicitly while preserving assertion and
descriptor-owner exit order, then rerun the refusal/closure tests.

The fixed source-snapshot fixture reused its directory-label argument as the
member-role loop variable and captured a loop-specific refusal entry in a
context-manager closure. Focused Ruff caught both. Give directory labels and
member roles distinct names and bind each closure's loop value explicitly;
do not rely on today's immediate execution to preserve a future delayed test.

The installed statement tests copied a base64 import while their final drift
checks changed only recorded hashes. Focused lint caught that stale dependency;
remove it before broader validation instead of adding an artificial use.

The instrumented-statement source-before-tools test repeated SIM117 by nesting
an exception assertion under the mocked owner. Combine those contexts before
running the first tests; keep lint as the first guard in the validation bundle.

The new bundled-coverage fixture also required Ruff's import-block layout
around its literal protocol examples. Apply the focused import fix before
running coverage; do not mistake an unexecuted guarded test command for a pass.

The archive's borrowed BinaryIO adapter repeated SIM117 with two nested
resource contexts. Combine them while keeping pinned-owner entry first and
wrapper exit first, so descriptor lifetime stays unchanged. The lint guard
must pass before any subsequent archive/gate checks are counted as run.

The JSON/LCOV correspondence fixture copied a `copy` import but constructed
fresh literal objects for every mutation. Focused Ruff caught the unused
import before any tests ran. Remove copied imports that the actual fixture
strategy does not use; do not add artificial deep copies merely to satisfy lint.

The owned JSON export's staged-catalog fault callback closed over its loop's
stage index. Focused Ruff caught B023 before execution. Bind that index as a
keyword-only default on each callback, even when today's test calls it before
the loop advances, so later deferred execution cannot change the injected fault.
