# DS-HASH-MAP-GO-SIX-VARIANT-BENCH verification

## Source and correctness boundary

- Source parent: durable concurrent backend variants
  `eb80874dd8923bf6b8764a28b8ffcec5d0b9edf2`. Selection and as-of
  main were `5972d850c8682fc2ceee4c4686f9458d217b8d13`; scoped
  package/profile/backlog paths have no main advance. This item changes
  only the existing external benchmark consumer and its spec, artifacts and
  backlog metadata. No map implementation source is changed.
- `TestSixWayParity` and every benchmark run preflight the same six maps on
  64 and 1,024 fixed keys: insert, hit, miss, overwrite, sorted Keys and
  Entries, successful delete, and final empty state. It checks public API
  output parity on these fixtures, not arbitrary histories or a general
  algorithm proof. Independent model/fuzz evidence for the six packages
  remains in their prior receipts; it is not duplicated by this timing item.
- Pinned Go 1.26.1 exact consumer `bash -e ./BUILD` passed vet,
  race-tested tests and build (100.0% of the consumer's non-test fixture
  statements), followed by 3,014 executions in its existing cursor fuzz
  lane. `BUILD_windows` command order and repository
  `sync-boundary --check` are checked without claiming Windows execution.

## Local measurement

Exact command from `code/packages/go/hash-map-variants-bench`:

```sh
GOMAXPROCS=1 go test -run '^$' -bench '^BenchmarkSixMapVariants' \
  -benchmem -benchtime=100ms -count=3 -cpu=1
```

- Host: Linux 6.18.64 x86_64, AMD EPYC 9V74 80-Core Processor, five
  visible vCPUs. Reported caches: L1d 96 KiB (3 instances), L2 3 MiB
  (3 instances), L3 32 MiB (1 instance). Runtime: Go 1.26.1,
  `GOMAXPROCS=1`, `-cpu=1`.
- Fixture: seed `0xC0FFEE`, unique precomputed 16-byte present keys and
  disjoint misses, N=64 and 1,024. Seven workloads × six variants × two
  sizes produced 84 cases, each repeated three times: 252 measured lines.
  Full Go output (trailing header whitespace normalized):
  [RAW](DS-HASH-MAP-GO-SIX-VARIANT-BENCH-RAW.txt). Medians of the three
  trials for ns/op, B/op and allocs/op:
  [CSV](DS-HASH-MAP-GO-SIX-VARIANT-BENCH-MEDIANS.csv).
- Build includes constructor and N inserts. Hit, miss, overwrite and delete
  each time an N-operation batch; Keys and Entries time one sorted snapshot.
  Delete rebuilds a full map with the timer paused before **each** timed
  N-delete batch and checks every removal. OA and concurrent OA Set errors
  abort rather than silently counting failed operations. Fixture generation
  and parity preflight are outside timers. Batch ns/op and snapshot ns/op
  have different units and must not be compared directly.
- The adapter and concurrent adapter use Go's runtime-managed map capacity;
  chaining/OA and their wrappers start at 16 buckets/slots and keep their
  own growth policies. The result measures whole-variant behavior with
  those policies, allocation choices and wrapper locks included. With one
  goroutine, it describes **uncontended** calls, not parallel throughput,
  contention or scaling. No RunParallel case was performed on the plain
  maps. The host has no `perf` command, so no hardware cache-reference or
  miss counts were recorded. The three-trial medians are descriptive only:
  no speed threshold, general ranking, cache-effect or CI performance gate
  is established. SAT solving is not useful for this timing run.

## Release checks

- Independent correctness and CI-S19 security review apply to the exact
  staged tree. Its finishing commit records the reviewed tree in a
  `Security-Review` trailer. No new PR or hosted CI run is claimed.
