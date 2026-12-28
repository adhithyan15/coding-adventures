# TypeScript dynamic-array verification

## Inventory and source pin

This candidate starts from exact live main
`0e2a2ffcb5bbdf3e8ff7cf48fc133fdb903ae2d9` in an isolated `/dev/shm` clone.
The initial package check was too shallow; the corrected baseline TypeScript
inventory contained 528 package manifests before this package was added. It
had no standalone `@coding-adventures/dynamic-array` package. Existing
`hash-map` and `hash-set` packages remain distinct; this change does not modify
the immutable native `@coding-adventures/hash-map` API. The inventory also has
specialized `sir-runtime-array`, `immutable-list-native`, and `network-stack`
packages, none of which supplies this general dynamic-array API.

## Contract and implementation

The new package is `@coding-adventures/dynamic-array`. It keeps runtime-private `#storage`
and provides `length`, `len()`, `capacity`, checked `get`/`set`, `append`,
`pop`, `insert`, `remove`, `clear`, `toArray`, and iteration. Element indexes
are integers in `[0, length)`; insert indexes are in `[0, length]`. Invalid
indexes, empty pop/remove, invalid capacity options, and capacity exhaustion
throw `RangeError`. Initial capacity defaults to zero; max capacity defaults to
the JavaScript array length limit and can be lowered. Growth doubles and clamps
at that limit. A failed capacity check leaves contents and capacity unchanged.
`clear` retains capacity. Iterators snapshot elements when acquired.

## Repository metadata synchronization

The new package root extends the shared TypeScript tsconfig, so
`sync-boundary --check` discovered and synchronized the required canonical
boundary update. The added `code/packages/typescript/dynamic-array` root changes
the boundary digest from `e671510de35cc862bec044c2ee627eab831880c0fcce51cd3ad451370692040d`
to `a2536662a4757e1dd2dac8cea4f28be04108bb49ae08b58c882d7df2d8d9dc45`.
`sync-boundary --check` passes after synchronization. `validate-corpus` passes
all 210 cases and 328 files; it reports 49 boundary entries and 73 repository
source inputs.

The synchronization changes 31 paths: the canonical boundary JSON, its C# and
Swift embedded projections, six Go/.NET/Swift/Python digest pins, and 22 fixture
cases that pin the boundary digest. These are the current shared-contract
projections and assertions; no Go build-tool behavior or language source-input
registry data changed.

PR #23795 head `8868fa450f60fd9f2abf8b1242d8e2b29b31d209` now removes shared
fixture/schema/docs/runner/test paths from optional Java/Kotlin/Dart port
selectors. Its branch tests keep direct port-source changes scoped to that
port and shared inputs on the neutral gate. #23795 is still open and unmerged;
its latest visible check is pending. The candidate stays unpublished until
those selectors land on main and a boundary-only change is shown not to select
optional ports. Semantic shared-input validation remains on the neutral gate.
The `DS-BUILD-TOOL-BOUNDARY-SCOPE` P0 backlog item records this follow-up.

## Verification

- Node 24.22.3: package `BUILD` passed TypeScript build and all 13 tests. The
  coverage gate passed at 98.43% lines, 98.04% branches, and 100% functions.
- Independent native-array model: all `1 + 11 + 11^2 + 11^3 + 11^4 = 16,105`
  operation histories through length four, over an 11-action alphabet. Model
  and implementation state are compared after every action with capacity
  capped at three.
- Seeded histories: 256 replayable cases, each 24–63 actions, from seed
  `0x51a7e`.
- Byte-addressable corpus: 256 replayable histories, 8–47 operation bytes per
  case, from seed `0xd1a62026`. A deliberately faulty insert adapter that
  appends an extra value is rejected by the same model check.
- The package was packed with `npm pack` and installed from that local tarball
  into an independent strict NodeNext consumer (`strict: true`,
  `skipLibCheck: false`). The consumer compiled and ran against the packed
  artifact. Tarball SHA-256:
  `aca00d12441fa64cba51f2fc71f063e940135aca052ac1333798aa95624835c7`.

These are bounded model and consumer checks; no SAT/SMT solver or general proof
is claimed. No benchmark was run. The receipt does not claim registry
publication, hosted CI, independent review, or merge. The backlog update is local and overlaps active backlog edits in #23922,
#23926, #23930 and #23953; it requires restacking/coordination before
publication.
