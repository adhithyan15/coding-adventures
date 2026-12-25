## Unreleased — #22846 — a collection that runs out of memory is `VMError::Collection`

- New `VMError::Collection(GcError)`: `gc_collect`, `safepoint` and the automatic safepoint propagate it instead of the process aborting. The VM's heap stays valid.
- The root list is sized, then reserved through the heap, before it is filled.
- New `VMCore::set_gc_reservation_budget` for fault injection.

