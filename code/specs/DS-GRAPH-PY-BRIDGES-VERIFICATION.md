# Python ordinary Graph bridges: bounded verification

## Source and contract

Main source parent is `d7f6ebaa7dda51e9192b52fa1bb5d7011213bdae`.
Priority commit `4da4c374cd52c1573f640f7be3285e7fa9109dec` and
spec-first commit `30b734cce7d1a7d952e88525905b6fb545e2310a` preceded source.
The separate changelog migration `407adf03a0885a68eb53581d52b9292ddaf9ab77`
was independently reviewed at tree `73818e0143f36ebdef4a1de87fcd630c30daee23`.
Its scoped and full compiled doc-shard checks passed; the ignored rendered
monolith SHA-256 `e4b23ba2` equals the tracked parent monolith. CI-S20 on the
exact full migration tree found no new violation (log SHA-256 `434e5fdb`).

`bridges(graph)` is opt-in. It returns immutable unordered endpoint sets; it
does not use `repr()` or `Graph.edges()` orientation as edge identity. The
iterative low-link walk reads only public nodes/neighbors, treats a root by
absence from its parent map (so `None` is a valid node), excludes self-loops,
and counts zero-weight edges by presence. Ordinary Graph storage and existing
algorithm behavior were not edited. The result has no promised iteration order.

## Executed package evidence

The official Linux `BUILD` ran TAP 174/174, including the new direct, finite,
replay and deep-chain tests (log SHA-256 `9521f3b1`). An independent test-side
edge set derives component counts before and after each deletion, without
calling Graph traversal or low-link state. It checks all 64 four-node simple
edge masks in both representations and 128 seeded 24-action add/remove/weight
histories per representation. The same predicate rejects fabricated skipped
and stale answers. Direct cases include an empty graph, isolated nodes,
`None` label, zero-weight edge, self-loop, deletion/re-add, and distinct labels
with equal `repr()`. A 12,000-edge list chain executes the nonrecursive path;
no quadratic matrix depth claim is made.

A task-local low-link comparison mutant (`>` changed to `>=`, SHA-256
`093f0437`) failed the finite and replay tests in both representations as
expected (log SHA-256 `2b1d877e`). The production source was restored and
unchanged. Ruff check/format and strict MyPy passed (log SHA-256
`19adf8da`/`040149d2`/`21eddf44`). Coverage of the package source was 96%
(log SHA-256 `cc916a58`); this is the executed local line report, not a
branch-coverage claim. BUILD_windows remains a recipe only; no native Windows
execution is claimed.

A freshly built wheel SHA-256 `37e02b25` was installed noneditably into an
isolated Python 3.13 environment with offline package resolution. The consumer
asserted the import came from site-packages and checked both representations,
zero/self-loop, equal-`repr()` distinct labels, deletion/re-add, and
immutable unordered endpoint results.
Fixture/script/output SHA-256: `23562a52`/`5b69e0bf`/`3015a441`.

## Remaining gates and release boundary

A disposable complete-tree feature simulation `d5973b43fda09ba5059c5050ca89c997d9417e82`
on actual migration parent `407adf03a0885a68eb53581d52b9292ddaf9ab77`
has tree `9ed1e113487e0d8b3aabba8128b927788bbc0bf9`, matching the
pre-evidence staged source. Scoped/global compiled doc-shard checks both
passed with empty logs (`e3b0c442`); CI-S20 reported no new violations
(`434e5fdb`), and boundary sync passed (`7f18a34b`). The actual exact-stack
corpus suite still FAILS on the inherited engram-docs comment-only mention
(`62f742cc`). It is not a Python graph package failure or a passing global
gate. A clean disposable merge of feature sim and independently reviewed P0
corpus warehouse `62a4ae10442c7fea45c9475d327f90254108954f` produced
simulation `16c802617d99e56affb6adf0ff970fb5d4cbdc56`, tree
`30f717d67794001ba1e4f50c991d45a856b5dc69`; Python graph blobs were
unchanged and its corpus suite passed 6/6 (`15147c9d`). This is integration
evidence only, not a merged or release-ready tree.

The normal validated feature-only plan on `d5973b43` against its actual
migration parent discovered 6,538 packages, one changed/206 affected, all
33 special jobs false, orphan OK (log/JSON SHA-256 `6551451a`/`b1b5573f`).
Fresh main advanced to `3ee79f7912e175d8e3188b230866d6c76af9e185`
without scoped Python graph, migration or DS backlog overlap; a disposable
merge-tree with the exact feature sim was clean (tree `35174cba`). The normal
combined plan against that refreshed main discovered 6,538 packages, two
changed/214 affected, only human-language-corpus true among 33 special jobs,
orphan OK (log/JSON SHA-256 `79aacd4f`/`bd70cdbc`). Planner
selection does not assert that a corpus job executed or passed. The receipt
evidence paragraphs differ from the source-simulation tree; package source/test blobs are unchanged.

Independent final correctness/security review passed at exact staged tree
`7f5486618896fef77a5609813c2e9dfee31e738a`; the refreshed-main
receipt-only correction passed at `67be17fdaadb3f8b5a457a5b1942fe7e86f9c0ea`.
CI-S19 passed for implementation `ec1a285fa64bb0058746e1282a30a0c2cb571611`
(scan log SHA-256 `1a0a211c`, generated Codex mail hits only). An independent
fresh remote fetch matched its reviewed tree
`53598a6e947b5f9f8f8dd722a0fcd03092d2de29` byte-for-byte. Disposable
metadata-only simulation `6a2d83a705e59f84418c29914a703be3ed7d58db` on
actual implementation parent `ec1a285fa64bb0058746e1282a30a0c2cb571611`
has pre-plan docs tree `30fb1270bbd2c2bb8d57a6b46bf7fc1c4deb75b8`.
Its normal validated plan discovered 6,538 packages, no package files changed
or affected, all 33 special jobs false, orphan OK (log/JSON SHA-256
`9d302235`/`9d772c28`); no package BUILD was executed by that plan. Main
subsequently advanced to `93c0da19644d1ab6e2aac18d2c34ccf708b070b8`
with no scoped source/metadata overlap and a clean disposable merge-tree
(`2124d1f9`); release restack remains future work. Independent final metadata
review passed at exact staged tree `8e53b5a92e0eaf1c8cb3a6d650eae0fb9bcf07d0`.
Metadata CI-S19 and remote verification remain pending. No SAT encoding was
executed; the finite oracle and seeded histories are bounded tests, not a
proof over all graphs.
Hosted CI, PR, merge, native Windows execution, and publication remain
pending. The inherited corpus gate and Java edge queue require separate
resolution before a release claim.
