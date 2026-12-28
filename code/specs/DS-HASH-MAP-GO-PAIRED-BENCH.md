# Paired Go hash-map variant measurement

This item creates a separate Go 1.26 consumer module at
`code/packages/go/hash-map-variants-bench`. It imports the existing adapter,
separate-chaining, open-addressing and DT17 hash modules with explicit local
replacements. It does not change any implementation package. The benchmark
is a teaching measurement, not a speed or cache ranking.

## Common fixture and correctness gate

Fixed seed `0xC0FFEE` generates 16-byte keys for sizes 64 and 1,024. A
four-byte index prefix makes keys unique; the remaining bytes come from a
local seeded generator. Miss keys use disjoint index prefixes. All keys and
misses are computed before the timed benchmark loops. A public-API parity
preflight runs insert, overwrite, successful hit, missing lookup, sorted
Keys/Entries, delete, and final empty-state checks across all three maps.
It runs in both an ordinary unit test and before any timed subbenchmark.

## Timed boundaries

Each size has separate build, hit, miss, overwrite, delete, Keys and Entries
cases for the three implementations. Concrete typed method calls keep wrapper
dispatch out of the timed loop. Every build/delete/hit/miss/overwrite batch
performs exactly N map operations; Keys/Entries perform one sorted snapshot
per iteration and return N keys or entries. Build includes map construction
and N inserts. Hit/miss, overwrite and snapshots use prebuilt maps, with
setup before timing. Delete times N successful removals from a preloaded map;
the map is rebuilt with the timer paused between batches. This setup pattern
may affect cache warmth, so delete results are local to that method.

`go test -benchmem` reports ns/op, B/op and allocs/op. For the five batched
cases, `op` is one N-operation batch; for Keys/Entries it is one snapshot.
Do not compare a batch's ns/op directly to a snapshot's ns/op. Global sinks
consume results. Runs use pinned Go 1.26.1, `GOMAXPROCS=1`, fixed
`-benchtime=100ms`, `-count=3`, and `-cpu=1`; the receipt records OS/CPU,
Go version, raw results and medians. No cache claim is made unless hardware
counters are actually available and permitted. No speed threshold or CI
regression gate is established by this local run.

Existing modules already hold independent state-model and fuzz evidence.
This harness checks parity of these bounded fixtures, not arbitrary keys or
histories. SAT solving is not useful for a local timing experiment.
