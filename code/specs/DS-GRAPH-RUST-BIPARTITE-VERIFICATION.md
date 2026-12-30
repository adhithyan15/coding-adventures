# Rust graph bipartite query: bounded verification

Status: independent final correctness/security review passed the exact staged
tree `04b841990f5e7fb505cbf3b975a7049ac4e9d2e6` for warehouse-only
delivery. CI-S19, warehouse upload, hosted CI and merge remain pending.

## Exact source and ancestry

The main-rooted branch `warehouse/rust-graph-bipartite-main` starts at
`main@d81787de0f7f66d2c7795090a70dedd0c86008ef`; ordinary `graph.rs`
`b3165410`, `algorithms.rs` `e9ee4ef3`, and both BUILD recipes `1e0ba23f`
are unchanged. Spec DT00AB was reviewed before source. A separate changelog
migration commit `84bf2a544689cd8051f7d8f1d5e451facd083dbf` preserves the
tracked monolith byte-for-byte: original and ignored rendered SHA-256 are both
`5b3dd0d6c96f67123abed732c2a838ba1c9abccf11cb1078e990904f64d4b8a9`.
Its complete disposable sim `979af64cc940967b1d74cb0b4e8ec35ba0faedc7`
has exact reviewed migration tree `ad5f16157363ff77db5bc2df0f65319c9c1acb6b`.

The seven graph-package feature blobs match complete disposable source sim
`d69113336f2fc42d2978590f691a4b9a553599c5` at tree
`833e7f5b886498f813380ff6e34570b59d8771b3`, whose actual diff-base is
sim migration `979af64c`. The production module, `lib.rs` and independent
model test blobs are `26e9dede`, `38d68834`, `cb94e10c`. The module only
colors graph-supplied labels with an explicit queue; it never changes Graph or
the separately unreleased iterative-cycle `algorithms.rs` source.

## Package evidence

The test-owned model stores its own node/edge set and enumerates every color
assignment, without calling the production traversal. It checks 1,024 simple
K5 edge masks in two registration orders and two representations (4,096
finite cases), 128 seeds × 24 mutation steps per representation, and a
separate 256-byte-seed × 16-step corpus per representation. Seed 91 was replayed
through `GRAPH_BIPARTITE_FUZZ_SEED` (log SHA-256 `493435b0`). The same
acceptance predicate rejects fabricated skipped odd-cycle, stale-after-write,
and extra-cycle outcomes. Direct cases cover empty/isolate/disconnected graphs,
zero-weight edges, self-loop, odd/even cycles and remove/re-add. A 12,000-node
list path exercises nonrecursive depth; the matrix finite checks stay small.
An executed comparison mutant (`==` to `!=`) failed the finite oracle as
expected (exit 101, log SHA-256 `878f7de5`), and the source was restored.

Using checksum-pinned task-local Rust 1.91.0, the package's Linux BUILD
command `cargo test --locked -p graph -- --nocapture` passed 26 tests including
the six new integration tests (log SHA-256
`348b6bafcc056f1959ec37a3b72d16065e6cc2e4ef3f109433e55a4a92deb0bb`).
`cargo fmt --check` passed with empty log. Official
`cargo clippy --locked -p graph --all-targets` passed (log SHA-256
`665004303124e0b666d623b8e9249367d65922464a7adcbc00500530583ec03a`);
an extra `-D warnings` attempt failed on two inherited doctest-style warnings
in `coding_adventures_test_bootstrap`, outside the graph delta. The copied-src
crate and external consumer generated its own lockfile and ran offline with
`--locked` (log SHA-256
`df82895c5dd1741688101ba7dc0496b2091a10cf37b0a1b0a32f1cc0ac6ad8a8`).
No native Windows recipe ran; `BUILD_windows` is unchanged and has the same
Cargo test command.

## Repository and release gates

On the exact source sim, compiled scoped and global doc-shard checks passed
with empty SHA-256 `e3b0c442`; CI-S20 had no new violation (log `434e5fdb`,
with inherited stale-baseline warnings), source-boundary sync passed (log
`7f18a34b`), and the non-execution build-tool corpus validated 210 cases/328
files (log `7f97a48e`). The exact-stack human-language corpus guard failed
1/4 tests on the inherited engram-docs comment-only mention (log SHA-256
`fab933d6cf69945d84d6949d6879724394647ae9d904fcfd880c490322541884`).
This is a release hold. A disposable merge sim
`8bc24dadea119f4a03b6d6560b4933848404f44c` with parents exact feature
sim `d6911333` and independently reviewed remote P0 corpus fix
`62a4ae10442c7fea45c9475d327f90254108954f` had tree `a90eab0d`;
the graph and detector blobs matched their respective parents, and the human
corpus guard passed 6/6 (log SHA-256
`a2306089b999aaf9b625e2ccc0eec70be3048f5d231b33ddbc1f894c4e26f318`).
That is integration evidence, not an exact-stack or merged-main PASS.

The normal validated feature-only plan on source sim `d6911333` against its
actual migration parent found 6,538 packages, one changed/992 affected, and
11/33 special jobs selected (log/JSON SHA-256 `626271d6` / `c35ff7f2`).
Those jobs are Windows OS suites, ADJ stdlib, capability cage, D18F/P/Q/T,
Mosaic grammar, neural conformance, Rust grammar and SafeX Rust. The build
tool reads `rust/graph` through its VOS tool prerequisite closure, explaining
the broad affected set. Neural conformance is a known optional-selector
false positive from `c/iso-harness` prerequisite closure, addressed by the
separate reviewed NN49 selector branch, not by this graph feature. A normal
validated combined plan against fresh `main@0b9b4ebc004fde2dccb41488f350d1212a423179`
found 6,538 packages, two changed/999 affected and the same 11 jobs plus
human-language corpus (12/33), orphan checks OK (log/JSON SHA-256
`fcfe2258` / `f5f39134`). Main drift changed 134 paths with no scoped overlap.
These are planner selections, not executed BUILDs or hosted CI.

The finite two-coloring oracle is not a SAT/SMT run or an unbounded proof; no
solver certificate or all-schedule claim is made. CI-S19 history/security
review passed for exact implementation SHA
`94d351b45c6d5fee3830c7fc16eb626955d61afa`; an independent fresh remote
fetch verified that SHA, reviewed tree `47d538153343373c8bf0ea3941ee209bff48c5ad`
and all package blobs at `warehouse/rust-graph-bipartite-main`. A separate
normal validated docs-only metadata plan on disposable commit
`c3fce3416ec67eece2d6529445d9c3254c8ac03a` (parent implementation
`94d351b45c6d5fee3830c7fc16eb626955d61afa`, tree
`ede7df98a032ec4665db41e7dd2944fc600b9aeb`) discovered 6,538 packages,
found no changed/affected package files, selected none of 33 special jobs and
passed orphan checks (log/JSON SHA-256
`47142979982a3b5e3e64edf241ab0a7240dc9fa1a03e40d9983c9f2c376d2907` /
`7cdadc4ec8335fb26824482fb3785aa8df2d7434546371e87d405a7cc4eff204`).
Independent review passed the exact staged docs-only metadata tree
`6bdd2b114d087ce36fae1ad46e60c8c2c8035cbc`; metadata CI-S19 and final
remote verification remain pending.
PR, hosted CI and merge remain pending. No second queue request is made while
the P0 corpus request remains open.
