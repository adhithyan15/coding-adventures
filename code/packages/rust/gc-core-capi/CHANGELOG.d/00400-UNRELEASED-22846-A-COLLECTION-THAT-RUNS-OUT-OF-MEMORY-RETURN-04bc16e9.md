## Unreleased — #22846 — a collection that runs out of memory returns a negative code

- Functions that return "objects freed" return `-GcError::code()` when the collector cannot get working memory; nothing observable changes.
- `__gc_collect_incremental_start` (and its `__twig_gc_` alias) now returns a status. A failed incremental finish abandons the cycle.
- Root gathering (global slots, the frame-pointer walk, spilled registers) is fallible, and the stack-map lookup no longer clones records during a collection.
- The work behind each stack-scanning entry runs one frame down, so the frame that captures `sp` stays small and holds no stale words to pin dead objects.

