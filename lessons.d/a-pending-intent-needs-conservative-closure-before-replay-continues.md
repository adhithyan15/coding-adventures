---
category: Testing & coverage
---

# A pending intent needs conservative closure before replay continues

A replay prefix ending after an intent has no matching result. Returning
`Unknown` or `Uncertain` at end of input is safe, but if the transcript still
contains that unmatched intent, rejecting every later intent makes the Store
lifetime impossible to continue. A later result also cannot silently refine
an already advanced ownership model.

Model a distinct conservative finalizer that names the exact pending operation.
It closes only that operation as unresolved, permits the next operation ID,
and makes any late old result stale. Test continuation after finalization and
stale-result refusal after a later intent. Do not treat the finalizer as a
physical result, `NoEffect`, or cleanup permission.
