---
category: Python
---

# A loop-local graph oracle should bind its inputs explicitly

Ruff's B023 check caught a helper function defined inside a graph-enumeration
loop. It closed over `adjacency` and `costs`, so a future call after the next
iteration could silently use a different graph's state. Move the oracle to a
module-level helper and pass its adjacency explicitly; an iterative stack also
avoids a recursive closure. Run Ruff after building the bounded oracle, not
only after the production algorithm changes.

The VER35f source-object mutation tests hit the same B023 check with lambdas
capturing loop-local response objects. Bind those fixture values as default
arguments even when the current call is immediate; later deferred use must not
silently pick up the next mutation. Its first lint run also caught nested
context managers: combine independent contexts while preserving their entry
and exit order, especially when an assertion must surround transport cleanup.
The NN58 state-preflight regression repeated this exact mistake in an
immediately invoked rejection lambda: Ruff reported B023 for the candidate,
sequence and cursor loop variables. Bind all three as lambda defaults, retain
the failing lint output, and rerun the final changed-file check after the edit.
