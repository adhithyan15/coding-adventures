---
category: Testing & coverage
---

# A GC reset does not clear process-wide root registries

I added a native GC test that reset the shared heap under the test lock, then
started collection without resetting the registered-global-root table. The
heap reset does not own that table: global slots are process-wide and remain
registered across `__gc_reset`. A prior test's slot can therefore keep stale
addresses as conservative roots or leave the collector reading storage whose
owner has already gone away.

For a test that uses the shared heap, take the common heap test lock, reset the
global-root registry before the collection, and declare its `ResetOnDrop`
guard while still holding the lock. The guard clears the registry on both the
normal and panic paths before the test releases the lock. Treat each
process-wide registry as separate state with its own reset and ownership
lifetime; resetting the heap alone is not test isolation.
