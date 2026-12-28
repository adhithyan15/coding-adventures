Linux x86-64 full compacting GC and Twig entries, including the full moving
safepoint branch, now use their trampoline's initialized six-word incoming
register snapshot alongside mapped caller slots, unmapped caller regions,
and registered global roots. The moving
collector's pinning and rewrite behavior is preserved. Minor, incremental,
pacing, and non-Linux routes are unchanged. Bounded direct-entry and safepoint
tests cover an owned released scratch region, an R12-held live allocation, and
synthetic snapshot/caller/global root inputs. These tests are finite Linux
x86-64 evidence, not an all-platform or full-GC qualification claim.
