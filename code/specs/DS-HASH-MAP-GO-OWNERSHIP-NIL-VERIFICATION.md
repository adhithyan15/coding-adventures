# DS-HASH-MAP-GO-OWNERSHIP-NIL verification

## Source and finding

- Source parent: durable concurrent wrapper
  `99dbbf81345891809b920109db84cdd30e3d3d27`; live main as of the
  audit was `2b3bf1bdb36293076a3d40f22691b62b893263a6`, with no
  candidate-path advance from selection main. This item changes no map
  implementation source or public API.
- Direct source inspection found nil `Set`/`Clear` panic in the built-in
  adapter, chaining and concurrent wrapper; OA nil `Set` returns ErrNilMap
  and nil `Clear` is a no-op. Nil reads/Delete/Clone/Iterator are empty
  across all four. A non-nil zero map initializes on Set/Clear, with
  chaining/OA default capacity allocated on mutation.
- Byte-key identity treats nil and empty slices as equal, but enumeration
  does not promise a specific nil/non-nil empty slice shape. Adapter
  overwrites replace stored key allocation; chaining/OA overwrite V while
  retaining their stored key. All four detach key bytes at Set,
  Keys/Entries, Iterator Next and Clone; V values are shallow. The
  concurrent wrapper protects internal map methods, not referent V, caller
  input slices, or simultaneous Next on one cursor.

## Bounded checks

- Focused package tests in each of the four variants assert nil receiver
  results (including OA ErrNilMap), zero-value behavior, nil/empty key
  equivalence, mutation of input and returned key slices, Clone state/key
  independence, sorted snapshots, cursor behavior and pointer-valued shallow
  copying through Get, Entries, Iterator Next and Clone. They deliberately
  compare key bytes rather than asserting a nil/non-nil returned slice
  representation.
- The existing separate external consumer imports all four modules and
  checks a deterministic shared public-API trace with mutated insert and
  overwrite input keys, mutated returned keys, nil/empty equivalence and
  sorted snapshots under `-race`.
  Existing package suites retain their earlier independent byte-list model,
  seeded and replayable fuzz coverage; the audit adds no new algorithm or
  arbitrary-history claim, so no duplicate model/fuzz driver was added.
- Pinned Go 1.26.1 exact BUILD scripts for adapter, chaining, OA, concurrent
  wrapper and external consumer run vet, race-tested suites, build and their
  existing bounded native fuzz lanes where present. All five passed, with
  at least 3,000 native fuzz executions per package. Race-covered statement
  rates were 100.0%, 100.0%, 96.9%, 96.9% and 100.0% respectively; these
  percentages are bounded to each package's own statements. `BUILD_windows` is a
  command-order check only; no Windows execution is claimed. Repository
  `sync-boundary --check` must pass for source-input metadata.
- SAT solving is not useful for a compatibility matrix of existing APIs.
  These are bounded tests, not a proof of all pointer aliases, operations,
  histories or concurrent schedules. No performance claim is made.

## Release checks

- Independent correctness and CI-S19 security review apply to the exact
  staged tree. The finishing commit records that tree in its
  `Security-Review` trailer. No PR or hosted CI run is claimed.
