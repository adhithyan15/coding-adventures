# Six-way Go hash-map descriptive benchmark

This item extends the separate `hash-map-variants-bench` consumer without
changing any map implementation module. It compares the built-in adapter,
concurrent adapter, separate chaining, open addressing, concurrent chaining
and concurrent OA on identical deterministic byte-key operations. A
six-way public-API preflight runs before timing and checks insert,
overwrite, hit, miss, sorted Keys/Entries, delete and final empty state.

Seed `0xC0FFEE` generates unique 16-byte keys and disjoint misses for
N=64 and N=1,024. All fixtures are computed before timers start. Direct
typed calls are used in the timed loops. Each size/variant has separate
build, hit, miss, overwrite, delete, Keys and Entries cases. Build includes
construction and N inserts. Hit/miss/overwrite/delete time batches of N
operations per benchmark iteration; Keys/Entries time one sorted snapshot
per iteration. Delete reconstructs a full map with the timer paused before
each N-delete batch and validates every removal. OA and concurrent OA Set
errors abort measurement. Preflight and other setup run outside timers.

Pinned Go 1.26.1 runs `GOMAXPROCS=1`, `-cpu=1`, `-benchtime=100ms`,
`-count=3`, and `-benchmem`. Thus the result describes single-goroutine,
uncontended whole-variant costs; it is not a concurrent throughput or
scaling test. The built-in adapter has runtime-controlled capacity, while
chaining/OA and their wrappers default to 16 buckets/slots and preserve
their own growth policies. Those differences remain part of measured
whole-variant behavior. Batch ns/op and one-snapshot ns/op have different
units and must not be directly compared.

Raw output and three-repeat medians for ns/op, B/op and allocs/op are
recorded with the host OS/CPU, Go version, seed, key size and exact command.
These observations are descriptive, with no speed threshold or CI
performance gate. Hardware cache counters are only reported if actually
available and permitted. No RunParallel case is included: plain maps are
not thread-safe, and contention would need a separate workload with a
different interpretation. Existing independent models and fuzz receipts
remain the correctness evidence; this preflight is bounded fixture parity.
SAT solving is not useful for a local timing run.
