---
category: Cross-platform & Windows BUILD_windows
---

# A cross-drive containment failure must not preempt an exact path pin

D174's Cargo runner policy checks whether each added search entry is inside the
build target tree, then separately allows an exact pinned runtime directory. On
Windows, `os.path.commonpath(target, candidate)` raises `ValueError` when the
paths use different drive roots. Because that comparison ran before the exact
runtime check, the guard refused before it could evaluate the pin.

Use a drive-aware containment predicate such as `resolved.is_relative_to(target)`
on already checked, canonical paths. A different drive or UNC root means “not in
the target tree”; continue to the independent exact-pin check. An unrelated
cross-volume path must still be refused. Keep the symlink/reparse checks,
canonical identity check, and exact equality to the pin. Test Windows path
semantics with `PureWindowsPath` on every host and exercise a real distinct-drive
case on Windows when the runner provides both volumes.

The CI log did not record which entry triggered the failure, so do not infer that
it was the pinned runtime or that this comparison was the only blocker. Keep
independent process-tree/accounting refusals unchanged.
