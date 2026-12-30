# Rust graph articulation points: bounded verification

Status: independent final correctness/security review passed exact staged
tree `4cb1f8825cc1073f1c4b320b9f30da403290d956` for warehouse-only
delivery. Implementation `df4b3f2076a9f5653bbfd18965b46f3cbb6a2e15`
passed CI-S19 exact-history/security review and independent fresh remote
verification. Its exact scan SHA-256 is
`1a0a211caa5e869910ae6757460ef608a1a0775397b4eccaa2c6770e9ce49530`;
eight generated Codex author/committer mail hits were the only output.
Metadata pin review passed exact staged tree `6eca979ed58e38c10b7a906438c424ca59a78fb0`; metadata CI-S19/upload and final remote verification remain pending. Hosted CI and merge are unrun.

## Exact source and ancestry

The main-rooted `warehouse/rust-graph-articulation-main` starts at
`main@cd25f1c959038d253d99e8a5962073ce7cfae4cd`. Ordinary `graph.rs`
`b3165410`, `algorithms.rs` `e9ee4ef3`, and both BUILD recipes `1e0ba23f`
are unchanged. Spec DT00AI was reviewed and committed before source. The
separate migration commit `5731f2163fd1b2b66768dcdc66b3cfd1e4dd68bb`
rendered the original tracked monolith byte-for-byte: both SHA-256
`5b3dd0d6c96f67123abed732c2a838ba1c9abccf11cb1078e990904f64d4b8a9`.
The complete disposable source sim `844096b4f9b3c7ef255988847f299f1befc41be1`
(parent migration `5731f216`, tree `f0e530b4cc8c0f52abcca2df4e8f84e6f68b0ecf`)
has the seven graph-package blobs under review. The isolated module and lib
export do not edit held cycle `algorithms.rs` or Graph storage. Its lib export
and changelog will require a later restack with the separately held Rust
bipartite and bridges branches.

## Package evidence

The test-owned model stores independent node and canonical edge sets, builds
its own adjacency and counts components before and after each candidate
vertex deletion. It does not call production low-link or Graph neighbors to
compute expected cut vertices. It checks 1,024 K5 masks in two node and edge
registration orders and both representations (4,096 finite cases), 128 seeds
× 24 persistent mutations per representation, and 256 byte seeds × 16
persistent actions per representation. Seed 91 replay passed through both
explicit selectors (log SHA-256
`c5d27e775ea74bcef44df6d8a285db3bc0ec043c7372d2fa23b5ecebb81c8929`).
The same `accepts` predicate rejects
fabricated skipped, extra and stale-after-mutation results. Direct cases cover
empty, isolates, disconnected components, zero-weight edges, self-loops,
removal/re-add and a 12,000-node list chain. Matrix cases remain finite and
small. An executed root-rule `children > 1` to `children > 0` mutant failed the
finite model at mask 1 (exit 101, log SHA-256
`351e09d7af8133611c3ffde066485783c63031b251a9abb50b7c27dbe752d91b`);
source was restored.

With checksum-pinned task-local Rust 1.101.0, the package's Linux BUILD command
`cargo test --locked -p graph -- --nocapture` passed 26 tests including six new
integration tests (log SHA-256
`1539e0aede53d5db4bcee10071c94aafa1097438c2db60db656f59ad505a0270`).
Package rustfmt check passed with empty log; official
`cargo clippy --locked -p graph --all-targets` passed (log SHA-256
`ae977de8cab984dcb816a69ce7aff783defd38e0392e9bfb4b7166551f24fcbf`).
The copied-source crate and external consumer generated their own lockfile,
then built and ran offline with `--locked` (log SHA-256
`134aac1dac4587ef233a3aa97933423fe85e62786225da995716be38990968de`).
No native Windows execution ran; `BUILD_windows` is unchanged and specifies
the same Cargo test command.

## Repository and release gates

On the exact source sim, compiled scoped and global doc-shard checks passed
with empty SHA-256 `e3b0c442`; CI-S20 had no new violations (log SHA-256
`dacbc68a29739f3adf9c5381d13d7ea3853b0ec54f5099f2ad5ee39b5f643f47`,
with inherited baseline warnings). Source-boundary sync passed (log
`7f18a34b`); the build-tool corpus validated 210 cases/328 files (log
`7f97a48e`). The exact-stack human-language corpus guard failed 1/4 tests on
the inherited engram-docs comment-only mention (log SHA-256
`dad9a68874bd5ca4839a02c04abc013939530b9d0f815615d76dfc0787661535`).
This is a release hold. A clean disposable P0 merge tree `7f21898d` with
parents source sim `844096b4` and independently reviewed remote corpus fix
`62a4ae10442c7fea45c9475d327f90254108954f` has integration commit
`0d58c8bfd9333b97afb2d5546d7cfe8c25ceb0b0`; the articulation and
detector blobs match their respective parents. Its human corpus guard passed
6/6 (log SHA-256
`a5fd069c7eef93d209a6c4d3fbf0da10372e9abbb87f0651ff57e71aaecc057f`).
This is integration evidence, not an exact-stack or merged-main pass.

The normal validated feature-only plan on source sim `844096b4` against its
actual migration parent found 6,538 packages, one changed/992 affected and
11/33 special jobs selected (log/JSON SHA-256 `8f382eff` / `6470529f`).
Those jobs are Windows OS suites, ADJ stdlib, capability cage, D18F/P/Q/T,
Mosaic grammar, neural conformance, Rust grammar and SafeX Rust. The build
tool reads `rust/graph` through its VOS tool prerequisite closure, explaining
the broad affected set. Neural conformance is a known optional-selector false
positive through the `c/iso-harness` prerequisite, addressed by a separate
reviewed NN49 selector branch, not by this feature. A normal validated
combined plan against fresh `main@cd25f1c959038d253d99e8a5962073ce7cfae4cd`
found 6,538 packages, two changed/999 affected and those 11 jobs plus human
corpus (12/33), orphan checks OK (log/JSON SHA-256 `f7c163de` / `a11073c8`).
These are planner selections, not executed BUILDs or hosted CI. The
receipt-inclusive disposable sim `b7a2863def287bbb5295f375cdcb9fc376b06157`
(parent source sim `844096b4`, tree `f98509f8eb8340584fd8c9eb02ea9c5ab04b998b`)
produced the same 6,538/1/992 and 11-job feature account (log/JSON SHA-256
`ba8470aa` / `6470529f`) and 6,538/2/999 and 12-job combined account
(log/JSON SHA-256 `4f8eafcb` / `a11073c8`), with orphan checks OK and no
fallback. Independent review checked the exact staged tree above. A read-only
merge-tree with queued Rust bridges `b50e3f25` confirms a `lib.rs` conflict;
this branch needs a separately reviewed restack after bridges merges.

The docs-only durable-pin sim `7e18ae336c87baf8ca84626d2426652ef877242f`
has exact implementation parent `df4b3f2076a9f5653bbfd18965b46f3cbb6a2e15`
and staged metadata tree `ff66225f3927ec7a1f424771cb42af3543c8f855`.
Its normal validated plan found 6,538 packages, no changed or affected
package files, all 33 special jobs false, and orphan checks OK (log/JSON
SHA-256 `2aec2578` / `883f2829`). This is planner selection only; metadata
CI-S19, upload and final remote verification remain pending.

Finite vertex deletion is not a SAT/SMT run or unbounded proof; no solver
certificate or all-schedule claim is made. This Rust articulation queue
request, PR, hosted CI and merge remain pending until the reviewed bridges
restack and corpus prerequisite.
