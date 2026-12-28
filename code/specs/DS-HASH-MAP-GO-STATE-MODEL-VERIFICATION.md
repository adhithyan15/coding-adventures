# Go HashMap observable state-model verification

## Source and scope

The branch starts from live main
`466d81d8cd033a57afad711bd3c98a837e942e37`. At the later as-of check,
main had advanced to `3dd129094c8df40cff778d2dddd640af9d76e2e2`; its diff from the
base touched none of this item's Go hash-map package, backlog, spec or receipt
paths. The package uses Go's built-in `map[string]Entry[V]`; this pass does not
claim implementation of DT18's separate chaining or open addressing. It
changes tests, package docs and BUILD gates, not `hash_map.go` behavior.

## Independent bounded evidence

- A raw-byte association-list oracle uses `bytes.Equal` and independently
  sorts expected keys. It does not use the package's string-key conversion,
  backing map, `Keys` or `Entries`. Exhaustive **mutation** histories use
  eight actions: five Set variants (nil, empty, ASCII value 1/2, binary),
  Delete empty, Delete ASCII, and Clear. Lengths 0–5 contain
  `sum(8^L, L=0..5) = 37,449` histories and 181,896 non-empty prefixes.
  Every prefix checks Get/Has/Size and sorted Keys/Entries, including nil and
  empty aliases, embedded NUL and 0xFF, overwrites and deletes.
- Fixed seed `0x18A5E` drives 512 replayable 64-command histories: 32,768
  command prefixes. The byte driver also exercises binary-key deletion,
  Clone mutation/clear independence, Get, and mutation of returned key slices.
- Directed tests mutate caller key bytes after Set, returned Keys/Entries key
  bytes, and clone membership/values; they check non-nil zero-value use and
  legacy nil-receiver query/Clone results versus Set/Clear panics. A pointer
  value case pins shallow generic-value copying rather than deep ownership.
- `FuzzHashMapStateModel` replays arbitrary byte histories of length at most
  64, mapping each byte to a bounded command/key/value. Longer inputs return
  without an assertion. Its corpus can replay any failing history.
- A separate Go module imports the public package using local `replace` and
  checks byte identity, input/return key isolation, sorting, Clone/Clear and
  zero/nil behavior under `go test -race`.

These are observational checks of the current adapter, not proof of its
underlying hash algorithm, all generic-value types, thread safety, arbitrary
history lengths, hosted CI or registry publication. SAT does not add useful
evidence for this wrapper state contract; no solver is claimed.

## Local gates

Official Go 1.26.1 was provisioned task-locally in `/dev/shm`. Focused
exhaustive/seeded/ownership tests and the external race-enabled consumer
passed. `BUILD` and `BUILD_windows` have identical ordered commands: normal
test/coverage, vet, race test/coverage, build, then a count-bounded native fuzz
pass. The exact full `BUILD` passed with 98.0% statement coverage on both
normal and race-enabled tests and 3,016 fuzz executions against its 3,000
execution budget. `cmp BUILD BUILD_windows` confirmed command-order parity.
The repository `sync-boundary --check` passed after widening the task clone's
sparse checkout to include all package/program BUILD inputs; its initial
partial-checkout attempts could not read required generated registry files.
Independent exact-tree correctness and CI-S19 security review are recorded by
the finishing commit trailer after review.
