# DT00Z Rust Graph iterative cycle current-main restack receipt

## Scope and review state

**Warehouse-only; independent staged-tree review PASS at `1e1c72dc` and
renewed merged-tree receipt review PASS at `becd6363`. Fresh-main merge
`54dcd449` has independent tree review PASS. CI-S19, remote and release
preflight remain pending.**
The branch starts at
`main@6d70e0b51302712dac35dd299bb7c39e1af35771`, with priority commit
`b6991f43`, lineage spec `eaf625a3`, and separately reviewed byte-exact
changelog migration `02eec4fd` (tree `312d1e79`). The complete-tree migration
render has SHA-256 `5b3dd0d6`, equal to its tracked monolith parent; scoped
and global compiled shard checks are empty/PASS and CI-S20 has no new
violations among 666 shard directories (log SHA-256 `7c3cbd2e`).

The source-only package simulation `5e5b0e4f` has tree `ad6188da`.
`algorithms.rs` blob `be242998` and the README, depth-probe and copied-crate
fixtures/scripts are byte-identical to the independently reviewed old branch
`warehouse/rust-graph-iterative-cycle-main@a850fd3b`. The test adds one
reviewed stale-after-edge-addition negative through its existing independent
union-find acceptance predicate. Graph storage, `lib.rs`, BUILD and
BUILD_windows remain at current-main blobs.

The old feature changelog shard blob `ea43da3d` and heading digest `aaa19752`
are unchanged. Its historical rank `00030` collides with unqueued Rust
bipartite; provisional `00080` collides with a concurrent traversal snapshot.
The reviewed inventory of current main, open PR files and relevant warehouse
Rust graph refs found `00090` free, so this branch uses that rank. This is a
filename-only rank change, not a content rewrite.

## Executed local evidence on exact source simulation

- Locked package Cargo tests pass all groups, including 1,024 K5 simple-edge
  masks per representation, 256 × 16 byte histories per representation, direct
  loop/zero/deletion cases, the executed stale negative and 12,000-edge list
  chain. Test-owned union-find does not read production DFS or Graph.edges.
  Test log SHA-256 `8c22e791`; official package BUILD log `450c1b8f` also
  passes. The bounded model is not a SAT proof.
- Strict package Clippy passes (log `0f4e78af`); graph-only rustfmt check is
  empty/PASS. An isolated copied-source offline Cargo consumer passes both
  representations and loop/zero/removal behavior (log `78c8a7eb`).
- With a 256 KiB subprocess stack and exact recursive predecessor blob
  `e9ee4ef3`, old probe exits 134 while iterative blob `be242998` completes
  (exit 0); log `56f8bb18`. This is source/stack-specific depth evidence.
- Compiled scoped/global doc-shard checks are empty/PASS. CI-S20 reports no
  new violations (log `7c3cbd2e`, inherited stale warnings only). Boundary
  suite passes 45/45 (log `b025f4df`), and the actual
  `build_tool_conformance.py sync-boundary --check` passes (log `7f18a34b`).
  The exact-stack human-language corpus
  guard fails 3/4 on inherited `engram-docs` comment-only mention (log
  `a43614cb`); no exact-stack corpus PASS is claimed.
- Preliminary normal Git-diff source-only plans validate 6,539 packages with
  orphan checks OK. Against migration parent `02eec4fd`, 1 package changed,
  992 affected, and 11/33 special jobs are true (log/JSON `4a28be9b`/
  `594c9d76`). Against main `6d70e0b5`, 2 packages changed, 1,056 affected,
  and 12/33 are true (log/JSON `4adad78d`/`9a51af43`), adding the human corpus
  job. The selections include VOS closure. NN49 neural conformance is selected
  through the current registry's broad package clause, even though this
  branch changes no NN49 direct path; the reviewed direct-input selector fix
  remains unmerged. Selection does not show those jobs executed.

The disposable merge of exact source sim `5e5b0e4f` with reviewed corpus fix
`62a4ae10` has tree `e54c51f6`; algorithm blob `be242998` and detector blob
`cc10f62d` equal their reviewed parents. The corpus suite passes 6/6 there
(log `89997a37`), while exact-stack 3/4 failure remains a release hold. The
normal P0 combined plan validates 6,539/2/1,056 and the same 12/33 selected
jobs (log/JSON `89619bbc`/`9a51af43`). This is integration simulation, not a
merged fix or exact-stack corpus pass.

In a separate read-only selector simulation, the reviewed NN49 registry blob
`f062bacad` is placed on the migration parent (sim `d21a4dc0`) and identical
eight package paths are applied on top (sim `800d36a1`, tree `8bda21d1`).
The normal plan against that simulated parent still validates 6,539 packages,
1 changed/992 affected and orphan OK, but NN49 is false and 10/33 special
jobs remain true; log/JSON `911197d8`/`8c948c78`. This proves the current
NN49 selection is the broad package-clause cost for this change; the remaining
VOS and other selections are still real plan outputs. The reviewed selector
fix is unmerged, so this is not the actual branch plan.

A receipt-inclusive precursor simulation `7111f597` has tree `d08c6c53`,
with the same eight reviewed package blobs and no source drift. Its normal
validated feature-only plan against actual migration parent `02eec4fd` finds
6,539 packages, 1 changed/1,053 affected, orphan OK and 11/33 special jobs
true (log/JSON `8ac8c666`/`1ed076dd`). Its combined plan against main
`6d70e0b5` finds 6,539, 2 changed/1,056 affected, orphan OK and 12/33 true,
adding only human-language-corpus (log/JSON `92510f7c`/`9a51af43`). Both use
normal Git-diff mode with no fallback. Compiled global shards remain
empty/PASS and CI-S20 again reports no new violations on the receipt tree.

The separately reviewed late merge `54dcd449` incorporates current
`main@f7627c1b` with exact tree `0fc88ca4`. Incoming main has 56 changed paths
and no overlap with the branch's scoped paths. The Rust graph algorithm, test,
rank-00090 shard, Graph API and package BUILD inputs retain their reviewed
blobs; incoming `Cargo.lock` changes an unrelated stream-reactor dependency.
On this exact merged tree, the official graph BUILD passes (log SHA-256
`bc27bd23`), strict package Clippy passes (`fd36f970`), compiled scoped and
global shard checks are empty/PASS, and CI-S20 reports no new violations
among 671 shard directories (`556f548f`). The actual sync-boundary check
passes (`7f18a34b`). The depth probe, copied-crate consumer, independent model
and P0 corpus integration results above remain source-bound evidence, because
their graph and corpus-detector input blobs did not change in this merge; they
are not presented as newly executed on the merged commit.

The normal Git-diff plan against `main@f7627c1b` on the merged tree validates
6,539 packages, 2 changed/1,056 affected, orphan OK and no fallback
(log/JSON SHA-256 `2b5e5757`/`1305bf66`). Twelve of 33 special jobs are
selected: the prior 11 feature selections plus human-language-corpus. This is
a selection, not evidence that those jobs ran. Fresh read-only merge-tree
checks with queued Rust bridges and corpus heads succeed (trees `2734482b`
and `b0c98c51`). The exact-stack corpus failure and corpus prerequisite
remain as stated above.

A formal queue request must name the corpus prerequisite. The coordinator may
sequence this item after a separately reviewed, queue-ready current-main NN49
selector restack to avoid redundant CI; NN49's false-positive cost alone is not
a failing gate. CI-S19, final remote and hosted checks remain pending.
No native Windows execution, hosted CI, PR, merge, publication or SAT proof is
claimed. Queue dependencies must follow exact-head merge and preflight review.
