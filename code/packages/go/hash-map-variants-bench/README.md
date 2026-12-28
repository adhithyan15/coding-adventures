# Go hash-map variant benchmark

This separate consumer module compares the existing Go map adapter, separate
chaining, and linear probing implementations under identical deterministic
byte-key operations. It checks public API parity before timing. The maps keep
their own default capacities and growth policies, so results measure whole
variants, not just collision strategies.

`BenchmarkSixMapVariants` additionally pairs those three maps with their
opt-in concurrent wrappers under the same fixed keys and operation batches.
It measures single-goroutine, uncontended calls only. Build, hit, miss,
overwrite and delete report per N-operation batch; Keys/Entries report per
sorted snapshot. Delete rebuilds outside the timer, and every removal is
checked. The wrapper results are descriptive whole-variant observations,
not concurrent throughput, cache misses or a general ranking.

Its race tests separately consume the opt-in concurrent chaining and OA
wrappers with parallel readers/writers. The six-way timed benchmark uses
one goroutine, while the original `BenchmarkMapVariants` remains a
three-map comparison.

It also validates each variant's sorted snapshot cursor against an
independent byte-key association-list model. The finite history test covers
all 6⁵ five-step histories over two keys, mutations, cursor capture and
advancement; a seeded history test and bounded-byte fuzz driver replay longer
traces. Cursor values are shallow copies, while returned key bytes are
detached.

The test suite also imports the concurrent built-in-map adapter through a
local module replacement. Race-enabled readers and writers check sorted
snapshots and compare final state with the adapter; these tests are separate
from the timed cases.

Run `./BUILD` for vet, race-tested parity, and build. With Go 1.26.1, run:

```sh
GOMAXPROCS=1 go test -run '^$' -bench '^BenchmarkMapVariants' \
  -benchmem -benchtime=100ms -count=3 -cpu=1
GOMAXPROCS=1 go test -run '^$' -bench '^BenchmarkSixMapVariants' \
  -benchmem -benchtime=100ms -count=3 -cpu=1
```

The fixed seed is `0xC0FFEE`; 64 and 1,024 unique 16-byte keys are generated
before timing. Build, hit, miss, overwrite, and delete report time and
allocations per N-operation batch. Keys and Entries report per sorted
snapshot. Successful delete batches rebuild with the timer stopped. The
open-addressing and concurrent open-addressing Set return values are checked
in each benchmark iteration; a failure aborts the run rather than producing
a misleading measurement.

These are local runtime and allocation observations. Cache behavior requires
hardware counters, and small timing differences need repeat measurements on
the intended host.
