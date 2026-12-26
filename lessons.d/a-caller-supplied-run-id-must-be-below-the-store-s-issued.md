---
category: Security boundaries
---

# A caller-supplied run ID must be below the Store's issued high-water mark

A multi-pass executor can issue new temporary run IDs while it is still
processing caller inputs. If an input list contains an unknown future ID, a
new output can acquire that same ID and later be mistaken for the caller's
original run. Before opening or creating anything, compare every supplied ID
to the Store's pre-operation issued-attempt high-water mark. This prevents a
new temporary output from aliasing an original and keeps cleanup authority
scoped to outputs created by this invocation.
