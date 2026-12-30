# Rust graph bridges: bounded verification

Status: independent final correctness/security review passed exact staged
tree `6d894db2dabe5cb396a6efb0feeedd5d0fcad09e` for warehouse-only
delivery. Implementation CI-S19 and independent warehouse remote verification
passed; metadata CI-S19/final remote, PR, hosted CI and merge remain pending.

## Exact source and ancestry

The main-rooted branch `warehouse/rust-graph-bridges-main` starts at
`main@cd25f1c959038d253d99e8a5962073ce7cfae4cd`. Ordinary `graph.rs`
`b3165410`, `algorithms.rs` `e9ee4ef3`, and BUILD recipes `1e0ba23f` are
unchanged. Spec DT00AH was reviewed before source, then the conservative
complexity correction was reviewed and committed separately. The migration
commit `fdd1bde6f9f2cdca50129bbd601db83bf213ca7b` rendered the tracked
monolith byte-for-byte: both SHA-256
`5b3dd0d6c96f67123abed732c2a838ba1c9abccf11cb1078e990904f64d4b8a9`.
The complete source simulation commit `020e26711135e16d17ce2a4b011578d51740df1b`
has tree `d3e864ab7fc0a4b11936092eaf62cb0dad4e9d2d`, equal to the staged
package tree before this receipt. The isolated `bridges.rs` and `lib.rs` export
do not change Graph storage or the held iterative-cycle `algorithms.rs`.

## Package evidence

The test-owned model stores independent node and canonical edge sets, builds
its own adjacency during component counting, and classifies a bridge by the
increase after deleting each edge. It never calls the production low-link
walker or Graph neighbors. It checks 1,024 K5 masks in two node and edge
registration orders and both representations (4,096 finite cases), 128 seeds
× 24 persistent mutations per representation, and 256 byte seeds × 16
persistent actions per representation. Seed 91 replay passed (log SHA-256
`ae229601bd923882d9c1e400988399ef8b98d6eb897aab7104c3ed15e12be9a9`).
The same `accepts` predicate rejects fabricated skipped, extra and stale
after-mutation results. Direct cases cover empty, isolated, disconnected,
zero-weight, self-loop, deletion/re-add and a 12,000-node list chain. Matrix
cases stay finite and small. An executed low-link `>` to `>=` mutant failed
the finite oracle at mask 19 (exit 101, log SHA-256
`9d39a9719d9a9af46b0e6f90c2408fe69e9fbc43bac79a011204593df9c2fcc9`);
the original source was restored.

With checksum-pinned task-local Rust 1.101.0, the package BUILD command
`cargo test --locked -p graph -- --nocapture` passed 26 tests (log SHA-256
`48354f0b302418f5d8120d3e565940f610053fad63c38da2746d6d2638a9fe9b`).
Package `cargo fmt --check` passed with empty log; official
`cargo clippy --locked -p graph --all-targets` passed (log SHA-256
`8fdd2fc4e8f2f7aeb2be704ec36eb6038b986b9389b6dc5909091dcf038604cd`).
The copied-source crate and external consumer generated their own lockfile,
then built and ran offline with `--locked` (log SHA-256
`7be49c5dffa6217c3ddfdf22c06cd4e373fb15d688116cd71a565c2ea16a0730`).
No native Windows execution ran; `BUILD_windows` is unchanged and specifies
the same Cargo test command.

## Repository and release gates

On the exact source sim, compiled scoped and global doc-shard checks passed
with empty SHA-256 `e3b0c442`; CI-S20 had no new violation (log SHA-256
`dacbc68a29739f3adf9c5381d13d7ea3853b0ec54f5099f2ad5ee39b5f643f47`,
with inherited baseline warnings). Source-boundary sync passed (log
`7f18a34b`), and the build-tool corpus validated 210 cases/328 files (log
`7f97a48e`). The exact-stack human-language corpus guard failed 1/4 tests on
the inherited engram-docs comment-only mention (log SHA-256
`cd2a0cf0781f8022e6a1c317c80650ee4ff8b398bf8d008eb06d61258a50f3c0`).
This is a release hold. A disposable clean merge tree `eddd18a4` with parents
the source sim and independently reviewed remote P0 corpus fix
`62a4ae10442c7fea45c9475d327f90254108954f` produced integration
commit `37c483eda4cd40828f088443e7f27d517f9c5c63`; the detector and graph
blobs match their respective parents. Its human corpus guard passed 6/6
(log SHA-256 `143fc247dfc7cbb4d454da87154158e2496eab074e42759d5c447b44e666e2d7`).
This is integration evidence, not an exact-stack or merged-main pass.

The normal validated feature-only plan on the source sim against its actual
spec-correction parent discovered 6,538 packages, one changed/992 affected,
and 11/33 special jobs selected (log/JSON SHA-256 `c1ff5626` / `32707312`).
Those jobs are Windows OS suites, ADJ stdlib, capability cage, D18F/P/Q/T,
Mosaic grammar, neural conformance, Rust grammar and SafeX Rust. The build
tool reads `rust/graph` through its VOS tool prerequisite closure, explaining
the broad affected set. Neural conformance is a known optional-selector false
positive via the `c/iso-harness` prerequisite, addressed by a separate
reviewed NN49 selector branch, not this feature. A normal validated combined
plan against fresh `main@cd25f1c959038d253d99e8a5962073ce7cfae4cd`
found 6,538 packages, two changed/999 affected and the same 11 plus human
corpus (12/33), orphan checks OK (log/JSON SHA-256 `28590edb` / `a11073c8`).
These are planner selections, not executed BUILDs or hosted CI. The
receipt-inclusive disposable sim `0eb3e953557102d49c952e21f73ccd992737d36b`
(parent source sim `020e2671`, tree `04615deead51557769c5c080208483339fd752c6`)
produced the same 6,538/1/992 and 11-job feature account (log/JSON SHA-256
`6dde03f3` / `32707312`) and 6,538/2/999 and 12-job combined account
(log/JSON SHA-256 `9769f6c6` / `a11073c8`), with orphan checks OK and no
fallback. Independent review checked the exact staged tree above.
Implementation CI-S19/security passed for `4720b409694f6b6195990677199ea11e9f758cfd`:
five Codex-identity commits, correct main-parent and exact-tree trailers, clean
scope/diff and scan log SHA-256 `88cd9cbf` with only ten generated Codex mail
hits. Independent fresh ls-remote/fetch verified the same warehouse SHA, tree
`019d59b7`, package blobs and trailers. A separate normal validated docs-only metadata plan on disposable commit
`56eb0e274390d486aaca5fb63c8b7228df43f881` (parent implementation
`4720b409694f6b6195990677199ea11e9f758cfd`, tree `e83049bc749b21b0a6ca51b1c595c8004585b2a6`)
discovered 6,538 packages, found no changed/affected package files, selected
none of 33 special jobs and passed orphan checks (log/JSON SHA-256
`1ce5c292` / `cac51d8a`). Independent docs-only metadata review passed
exact staged tree `3c10423217745096e51904ef0b70705b41a959da`.
Metadata CI-S19/final remote remain pending.

A finite edge-deletion oracle is not a SAT/SMT run or an unbounded proof; no
solver certificate or all-schedule claim is made. PR, hosted CI and merge
remain pending. No second queue request is made while the P0 corpus request
remains open.
