## Unreleased — #22846 — running out of memory during a collection is a typed error

- **Every collection-time allocation is fallible.** Mark, sweep, compact, minor, incremental and write-barrier paths grow only through `try_reserve`, and report the new closed `GcError` (which structure, which `GcPhase`, how much) instead of aborting the process.
- **An `Err` means nothing observable changed.** Each phase reserves its worst case before it mutates. The mobility classifier marks on push (a header bit), so its worklists are bounded by the block count, and several temporary lists are gone.
- **Two paths need no error.** The incremental grey list keeps room for every block (`alloc` fails to null if it cannot). A write barrier that cannot grow the remembered set flags it incomplete (`remembered_overflowed`), and minor cycles scan every old object until a full collection rebuilds it.
- **Breaking:** `collect*`, `incremental_start`, `incremental_finish`, `classify_mobility` and `frame_root_slots` return `Result`.
- **New:** `set_reservation_budget` (per-heap fault-injection seam, no limit by default), `reserve_roots`, `AdaptivePolicy::recommended_algorithm` (the pacing checks no longer format a `String`).
- **Fixed, incremental cycles:** an object born during a stepped sweep kept its mark bit, so the next collection skipped its children and could free them; the barrier could re-mark swept survivors; abandoning after a partial sweep left freed addresses in the remembered set and `live_bytes` unchanged.
- Review follow-ups: tests for a store during a stepped sweep and for abandoning after a promotion; `gc_core.h` declares `__gc_collect_incremental_start` as returning `int64_t`; the backends note why they ignore that status.

