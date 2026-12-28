# Scoped one-expert paging

Add an immutable closed expert registry, explicit verified artifact streams,
one-resident cache with release-before-replacement ordering, bounded source
selection, raw per-expert results and load/hit/eviction/verified-byte counters.
Unknown/swapped registries, corruption and callback failures fail without retry or
fallback. Seven independent control tests cover the complete core. Backend
release, real inference, RSS/latency and clinical quality remain application proofs.

A release interrupted by any BaseException also closes the cache before rethrow,
preventing another model load while physical release state is unknown (#23925).
