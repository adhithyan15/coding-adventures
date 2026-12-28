# TypeScript ring-buffer deque verification

## Source and contract

This candidate is based on the independently reviewed linked-list branch
`680d501add4c5f51bdeb39e435ae95eabb5a6d93`. It adds a separate
`@coding-adventures/ring-buffer-deque` package with own circular-array storage.
The public `RingBufferDeque<T>` supports `pushFront`, `pushBack`, `popFront`,
`popBack`, `peekFront`, `peekBack`, `len`, `isEmpty`, `clear`, and shallow
snapshot iteration. `length` and `capacity` are also available as getters.

Empty pops and peeks throw `RangeError` without mutation. Capacity options are
nonnegative safe integers no larger than the JS Array capacity limit; initial
capacity must not exceed max capacity. Default capacity is zero. Growth is
geometric and capped, and a rejected push leaves the deque unchanged. Occupancy
uses a separate length field, so `undefined` is an ordinary storable value.
`clear` releases occupied references but retains capacity.

## Bounded evidence

- Node 24.22.3: `BUILD` passed 9 tests with coverage at 98.57% lines, 98.21%
  branches, and 100% functions.
- Independent native-array model: all `1 + 10 + 10^2 + 10^3 + 10^4 = 11,111`
  action histories through four operations. The action alphabet includes both
  pushes with distinct values, both pops, both peeks, clear, and a length query.
  Result, exception behavior, length, emptiness, contents, and endpoint peeks
  are checked after each operation.
- Seeded histories: 256 replayable histories of 24–63 operations using seed
  `0xdec0de31`.
- Byte-addressable histories: 256 replayable histories of 12–47 operation
  bytes using seed `0xdec0b17e`.
- A faulty subclass that duplicates each `pushBack` is rejected by the same
  model checker.
- The opt-in native-array benchmark passed correctness preflight and final
  state checks. Each timed workload began with 512 values and applied 1,024
  operations. One local Node 24.22.3 sample measured front pushes at 0.558 ms
  for the ring buffer and 0.168 ms for native arrays; back pushes at 0.103 ms
  and 0.135 ms, respectively. This single sample does not support portable
  performance claims.
- The package was packed and installed into an independent strict NodeNext
  consumer (`strict: true`, `skipLibCheck: false`). It compiled and ran the
  shared public API including an `undefined` element. Tarball SHA-256:
  `16826e5a07faf38beceb8266f0efb8c5a77bc4b7a8428710d39b661b958f4856`.

These finite cases and histories are bounded checks, not an SAT/SMT proof or a
general correctness proof.

## Boundary metadata and publication

The full repository scan roots were materialized in the isolated clone using
sparse patterns for `/code/programs/`, `/code/scripts/`, `/.github/`,
`code/specs/fixtures/build-tool-v1/`, and
`/code/packages/**/cabal.project`. The last pattern is needed because Haskell
boundary discovery excludes package roots with a local `cabal.project`; the
full checkout has 203 such files. The first complete scan without those
metadata files falsely added 201 Haskell roots. After correcting the sparse
checkout, exact `sync-boundary` updated 31 files with only the new deque root.
`sync-boundary --check` passes, and `validate-corpus` passes all 210 cases and
328 files. The final boundary digest is
`3e467725151566d9ab072d011f2cce18162940894d845549959a67c04e88e15d`; it has 49
boundary entries, 521 root strings and 73 repository source inputs.

The canonical language-registry file SHA256 is identical on parent and main:
`77b1c7618c01466f37302c92c227640edabcd1db5a8cbdebb46dab498754e30e`. The
parent boundary had 520 roots, including the dynamic-array and linked-list
roots; current main had 518 roots. The audited complete discovery adds only
`code/packages/typescript/ring-buffer-deque`. No source registry or language
build-tool behavior changed.

The candidate is based on linked-list commit
`680d501add4c5f51bdeb39e435ae95eabb5a6d93`; no PR is open. Publication remains
held pending parent-stack readiness and #23795. No SAT/SMT proof or portable
timing claim is made.
