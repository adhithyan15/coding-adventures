# DS-HASH-MAP-GO-ITERATOR verification

## Exact source boundary

- Source parent: reviewed warehouse paired benchmark
  `9e55c0d8a428904a99ec3925c868a857e93d15e2`; live main as of this
  check was `ad468c17529515a5e90a13441a560a0c92f3eb51`. No main advance
  overlaps the three map modules, external consumer, profile or backlog.
- The item adds the same `Iterator() *Iterator[V]` and
  `Next() (Entry[V], bool)` contract to the adapter, chaining and open
  addressing packages. It reuses each package's sorted copied `Entries()`
  exactly once at cursor creation, then copies each returned key again.
  Generic values remain shallow copies. A nil/zero map is empty; a nil or
  exhausted cursor returns zero Entry and false. This is not a live view or
  a thread-safety API.

## Bounded verification

- Each implementation package has directed tests for nil/zero/new maps,
  binary-key order, early stop, snapshot stability under later writes and
  Clear, chain/OA resize isolation,
  copied cursor/key ownership, shallow pointer values, and stable
  exhaustion. The copy test duplicates a cursor value and mutates a key
  returned by one copy, then verifies that the replay copy still returns
  original bytes.
- An external Go consumer module imports all three via local replacements.
  Its oracle is a raw-byte association list that updates and snapshots keys
  independently of the implementations. The exhaustive model enumerates
  all `6^5 = 7,776` five-step histories over set/delete for two byte keys,
  cursor capture and cursor advance. It compares each map's state after
  every prefix and checks captured cursors after interleaved mutations.
  A separate seeded run covers 256 histories of 32 actions. The byte fuzz
  driver caps input at 64 bytes and is replayable with the same action map.
  These are finite observations, not proof of arbitrary histories.
- Go 1.26.1 exact package `BUILD` scripts ran vet, race-tested suites and
  build for each of adapter, chaining, open addressing and the external
  consumer. Existing three package native fuzz lanes and the new cursor
  consumer fuzz lane each ran at least 3,000 executions. The consumer race
  gate reports 100.0% of its non-test fixture statements; this does not
  describe implementation package coverage.
- `BUILD_windows` is checked for command order but not run on Windows.
  Repository `sync-boundary --check` confirms source-input metadata is in
  sync. SAT solving is not useful for this snapshot-copy contract.

## Limits and release checks

- No new timing or hardware cache measurement was made. The earlier paired
  benchmark remains a bounded local whole-variant observation, and the
  cache-counter study stays open.
- An independent reviewer inspects the exact staged tree and CI-S19
  unpublished-history/staged additions. The warehouse finishing commit
  records the reviewed tree in its `Security-Review` trailer. No new PR or
  hosted CI run is claimed for this item.
