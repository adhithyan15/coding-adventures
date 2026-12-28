# DS-HASH-MAP-GO-PAIRED-BENCH verification

## Source and scope

- Source parent: reviewed warehouse open-addressing branch
  `d11b9bc0158237e6db2291ff2673786cdaefc97d`. Selection main was
  `b8e7afb3ad80a6f518ae0f425c821331034708bf`; as of
  `ad468c17529515a5e90a13441a560a0c92f3eb51`, the main advance has
  no changes in the four dependency package roots, this consumer root, the
  paired profile or the data-structures backlog.
- This item adds only a separate Go consumer/benchmark module and its
  specification, receipt and backlog metadata. It does not alter the three
  map implementations. Their independent model/fuzz evidence remains in
  their earlier receipts; this consumer establishes only bounded three-way
  public API parity for its fixed fixture.
- No SAT check applies to a local runtime measurement. This is bounded
  evidence, not a proof or a hosted CI/performance gate.

## Correctness and build gates

- Pinned Go `go1.26.1 linux/amd64`: each of hash-functions, hash-map,
  separate-chaining-hash-map, open-addressing-hash-map and the new consumer
  passed its exact `bash -e ./BUILD` (vet, race-tested tests and build where
  specified). The consumer's fixture/parity test covers 64 and 1,024 keys,
  including insert, hit, miss, overwrite, sorted Keys/Entries, successful
  delete, and empty final state. Its race test reports 100.0% of non-test
  fixture statements; that percentage is not a coverage claim for the
  implementation modules.
- Existing adapter/chaining/open-addressing BUILD lanes each replayed at
  least 3,000 native fuzz executions. The new consumer has no separate fuzz
  driver; it reuses the prior modules' model/fuzz evidence instead of
  duplicating it.
- `python3 -B code/scripts/build_tool_conformance.py sync-boundary --check`
  passed: repository source-input boundary and language registry are in sync.
  `BUILD_windows` was checked for command order only; no Windows execution is
  claimed.

## Reproducible local measurement

Command from the new consumer root:

```sh
GOMAXPROCS=1 go test -run '^$' -bench '^BenchmarkMapVariants' \
  -benchmem -benchtime=100ms -count=3 -cpu=1
```

- Host: Linux 6.18.64 x86_64, AMD EPYC 9V74 80-Core Processor, five visible
  vCPUs. Reported caches: L1d 96 KiB (3 instances), L2 3 MiB (3 instances),
  L3 32 MiB (1 instance). Pinned runtime: Go 1.26.1, `GOMAXPROCS=1`.
- Workload: seed `0xC0FFEE`, unique precomputed 16-byte keys and disjoint
  misses, N=64 and 1,024. Each of seven workloads ran three trials for each
  of three variants: 42 cases, 126 measured lines. Preflight passed before
  timing. Raw Go output: [RAW](DS-HASH-MAP-GO-PAIRED-BENCH-RAW.txt); medians of
  three trials for ns/op, B/op and allocs/op:
  [CSV](DS-HASH-MAP-GO-PAIRED-BENCH-MEDIANS.csv).
- Build, hit, miss, overwrite and delete report per N-operation batch;
  Keys/Entries report per sorted snapshot. Delete rebuilds outside the timer
  between batches, and every removal must succeed. OA Set errors abort the
  benchmark. Fixture setup and correctness preflight are outside timing.
- The maps have different documented default capacities and growth rules.
  These are whole-variant observations, not isolated probe-strategy costs.
  Timer-paused delete rebuilding can affect cache warmth. `benchmem` measures
  allocations, not cache events; `perf` is unavailable here, so no hardware
  cache-reference or miss counters were recorded. No general speed ranking
  or cache-effect conclusion is drawn from this host and run.

## Release checks

- The independent reviewer inspects the exact staged tree, including the
  CI-S19 staged/unpublished-history scan and clean diff check. The finishing
  commit records that reviewed tree in its `Security-Review` trailer.
- No PR or hosted CI run for this warehouse item.
