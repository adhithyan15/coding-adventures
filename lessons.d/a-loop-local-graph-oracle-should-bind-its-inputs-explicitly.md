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

VER35ax stream-metadata mutation controls encountered the same B023 rule.
Bind the loop-local `change` value on the test callback before patching the
compiler session, even though the current assertion invokes it immediately.

VER35bp repeated the failure with a provider lambda returning loop-local raw
bytes. Bind `raw=raw` on that callback before exercising provider refusals;
even an immediately invoked fixture should survive later deferred execution.
