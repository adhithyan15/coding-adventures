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
  operations. One local Node 24.22.3 sample measured front pushes at 1.088 ms
  for the ring buffer and 0.278 ms for native arrays; back pushes at 0.169 ms
  and 0.118 ms, respectively. This single sample does not support portable
  performance claims.
- The package was packed and installed into an independent strict NodeNext
  consumer (`strict: true`, `skipLibCheck: false`). It compiled and ran the
  shared public API including an `undefined` element. Tarball SHA-256:
  `16826e5a07faf38beceb8266f0efb8c5a77bc4b7a8428710d39b661b958f4856`.

These finite cases and histories are bounded checks, not an SAT/SMT proof or a
general correctness proof.

## Boundary metadata and publication

The metadata-complete sparse checkout included repository programs, scripts, packages, grammars, specs and `.github`. Running current-stack `sync-boundary` changed 31 canonical boundary/projection/digest fixture paths for only the new deque package root.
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

This restack is based on durable reviewed linked-list branch `warehouse/typescript-linked-list-latest-stack@610d5706f2d064e157f6898a0ca2c8a79f14758b`, which includes the optional-port selector fix `672ebd9760e71a243b7311ac0d14b1dbbf498623`. The package-only source from reviewed feature `ac59bc33991e24bb823d596f4f9cd4698adeb6de` was transplanted; current-stack shared metadata was regenerated, not copied from old ancestry. No PR or merge is claimed. No SAT/SMT proof or portable timing claim is made.

The Go 1.26.1 selector unit test passed. A disposable 109,706-file full-tree plan of the exact staged diff against durable linked-list parent `610d5706f2d064e157f6898a0ca2c8a79f14758b` selected neutral build-tool conformance and left Java/Kotlin/Dart optional conformance off; it reported 14 directly changed and 50 affected packages. The plan disabled unrelated current-main stale orphan-crate validation with `-validate-build-files=false`; CI gate selection completed. This is local plan evidence, not hosted CI or proof that optional ports build the repository. Independent Luna correctness/security review passed at exact staged tree `f47c03ce688126a13ba30c19fde25f6a9c33f644`; this receipt-only status transition received narrow re-review.
