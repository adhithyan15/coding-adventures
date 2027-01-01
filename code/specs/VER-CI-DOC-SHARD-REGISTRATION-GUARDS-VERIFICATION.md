# P0 doc-shard registration guards

Issue: https://github.com/adhithyan15/coding-adventures/issues/24451

Base: `main@9119462e0e3f035076b58e817769a7582c0b1221`. At this base,
`doc-shard.test.ts` is blob `908f2cca43d87412ab72f478d442f365578e40e9`,
the Books workflow is blob `8819d4cb236c4ded58aa8257a9a3f80b8db6ef32`,
and the doc-shard registry is blob `bd3370dd2699f9aaea05096c129783c48a50dd46`.

## Contract

The full 1,041-test doc-shard suite fails four registration guards when the
new Elixir graph plan is present: a per-plan minimum shard count and the Books
workflow's append-only shard glob, tracked-monolith path, and shell line
continuation. The six already queued C#, Ruby, Kotlin, C, Dart and OCaml graph
changelog migrations lack the same guards. This prerequisite changes the
guards, not those six reviewed warehouse heads or their changelog content.

Use exact per-path floors under the existing strict
`fromShards.length > floor` assertion: C#, Ruby, Kotlin and Dart graph have
three shards each and floor 2; C and OCaml graph have two each and floor 1;
Elixir graph has one and floor 0. Preserve the global default floor 10 and
all pre-existing entries. Add all seven shard globs and all seven tracked
monolith paths to the Books workflow, preserving the existing append-only
checks and every shell continuation. On current main, the seven migrations
have not all landed: each graph aggregate refusal activates when that graph's
own shard metadata is tracked, so still-monolithic packages can pass before
conversion. Keep earlier non-graph aggregate refusal unconditional. Do not
broaden CI selectors or alter the doc-shard registry in this prerequisite.

## Verification and handoff

The exact Elixir feature tree reproduced four failures in the 1,041-test
Vitest suite (log SHA-256 `2006a58c7eee99c348bc0661fb200fe52346cd433021a2d891a99e54f4a1e4a4`). On the
separate main-rooted guard tree, run the complete doc-shard Vitest suite,
compiled doc-shard checks, CI-S20, sync-boundary and corpus validation. Then
synthetically merge the guard with the six unchanged queued heads and held
Elixir feature, verify each registered plan and exact shard glob/path, and
run the full test suite on that combined tree. Audit validated normal planner
flags, including optional build-tool ports, and bound claims to executed
trees. Independently review staged spec, source, results, security and exact
CI-S19 head before remote push. Use one formal queue request through the
designated parent poster only after exact remote preflight; preserve the
withdrawn warehouse heads for restack after this prerequisite lands.

## Executed local verification

The source commit `81518c5d8c030f543ea08c24ed809f39cfe5f546`
adds only seven per-path floors and the matching seven Books shard globs and
seven tracked-monolith arguments. Independent review passed at tree
`ca6a6a259f3b25299c65e04b4386efd2ff0f0365`. Python YAML parsing and
`bash -n` passed for the Books detection step, with each of the 14 graph paths
occurring exactly once. The guard-only main-rooted tree passed complete
doc-shard Vitest 1,037/1,037 (log SHA-256 `d3964a0706888f02f1050e3486453ea554a5a85d0d3287a851fb86cffdd9b047`),
compiled doc-shard global `--check`, CI-S20 with no new violations plus its
44 policy unit tests, sync-boundary, and corpus validation 210/328. The exact
receipt-tree normal plan (JSON SHA-256 `dc3fe09161e053d96d6ba897fb8574e93b9f4483172b86ea61649a74cf4351fb`)
has eight affected packages, force false, and only human-language-corpus among
33 special flags; all optional build-tool ports are false. The separate Books
workflow path filter also selects its own workflow change. An earlier
staged-source diagnostic plan did not include the committed test delta and is
not evidence for the release head.

A disposable seven-head integration merged the six withdrawn, unchanged graph
warehouse heads and the held Elixir feature with this guard in both orders.
Guard-first commit `2d8ea28598d51ea0e918969369a8f3865303caf4` and
guard-last commit `eab015b4d36855814e2a5baee2ecd2e0717d250d` have the
same conflict-free tree `b698c0c3bdc5bb3d6e0cd0c2fea1a41fb42d64a6`.
It retains all seven registered graph plans and their ranked shard counts
3/3/3/2/3/2/1, matching strict floors 2/2/2/1/2/1/0; every corresponding
Books glob and tracked-monolith argument is present. Complete doc-shard Vitest
passed 1,065/1,065 (log SHA-256 `ce381bad99d2e69b069beaf89956c29371159db0976cb347cadf8cd397f87b4c`);
compiled global `--check`, CI-S20 with no new violations, sync-boundary and
corpus 210/328 also passed. The ancestor-valid guard-last normal plan against
synthetic seven-head base `fba37cc60127a71e8dfd0c73c3389a2d4b6c1ffe`
(JSON SHA-256 `c3b4bad6c143de3437bc979528f3710a116ada60f7056af001f92569fd1e3a80`)
has eight affected packages, only human-language-corpus selected among 33
special flags, and all optional build-tool ports false. These are local
simulations, not hosted CI or a published combined branch. At that simulation
stage, current-main review, CI-S19 preflight and admission were pending.

## Current-main release addendum

Receipt commit `6e62eb4cbc` merged with `main@a1cb8ba0fd2ef7ae33243e82633d3773e083c237`
as `08ef7c194e`; its tree `5412e9a3bd7fffe4e3c87ceaf7daa1606d063bfd`
matches the independently reviewed merge-tree. Main drift affected only Rust
neural, TypeScript grammar and their specs/baseline; the Books workflow, guard
test and this receipt retained their reviewed blobs. On this exact merged
tree, compiled doc-shard global `--check`, CI-S20 with no new violations
(log SHA-256 `de95a738f50b7acbd85e7132ba4ddc9458a760211fbe580f40b877e229873629`),
sync-boundary and corpus 210/328 passed. The validated normal plan against
the merged main parent (JSON SHA-256 `d37ebc0d604095e56f6163d185db54acd9256f17a84f3609a57f96b3116d2218`)
has eight affected packages, human-language-corpus only among 33 specials,
force false and all optional build-tool ports false. Earlier source-bound
Vitest evidence remains applicable to identical test and Books guard blobs.
Exact remote CI-S19 preflight and hosted CI remain pending.

## Current-main graph aggregate restack

The previous guard head `8172615f3524ab6fd6720be6f6ac81aa666c73a5`
conflicted with `main@c1929fc4d83ce06c3659d2fad00028ac75413497` in the
Books workflow and doc-shard test. The merge preserves the seven graph globs
and per-path floors plus main's Go intent-journal and NIB registrations. It
also fixes a release blocker: six graph packages on main still track their
aggregate `CHANGELOG.md`. The graph-specific tracked-aggregate refusal now
activates for each path only when its own `CHANGELOG.d/_meta.md` is tracked.
The existing non-graph refusal remains unconditional. The index check fails
closed on Git errors other than an absent path. A committed Linux replay,
`python3 code/packages/typescript/human-language-data/tests/test_graph_changelog_guard.py -q`, exercises all
seven paths before and after conversion, reintroduced aggregates, cross-path
isolation, and Git failure; its five test methods passed. The existing
line-continuation assertion excludes only these seven conditional paths and
a separate source assertion checks their individual guards.

On the restacked source through `0855da0b6010877f4e36e4b5b0c249a4de6e33e0`,
the compiled doc-shard global `--check` and full Vitest suite passed
1,048/1,048. CI-S20's complete check found no new violations (692 shard
directories, 55 baselined repeated ranks, 5,745 baselined monoliths); its
44 policy unit tests passed. Source registry sync was in sync and the corpus
validated 210 cases/328 files. Ruff passed for the committed replay script.
The normal Go planner against `origin/main@c1929fc4` discovered 6,546
packages, with eight affected, `force=false`, and only `contracts-adj-stdlib`
and `human-language-corpus` selected among special CI jobs; all optional
build-tool port jobs were false. Plan JSON SHA-256 is
`ff8123efc38f509e8cae980486353949dfd11720b09f21f7d37fab00b57e2feb`.
That first plan also selected unrelated `contracts-adj-stdlib` because the
replay initially lived under the gate registry's broad `code/scripts/tests/**`
path. It was moved into the human-language-data package; the final plan is
recorded here. The validated normal Go plan on the moved-test source discovers
6,546 packages, selects eight affected packages with `force=false`, and
selects only `human-language-corpus` among special CI jobs. In particular,
`contracts-adj-stdlib` and all optional build-tool port jobs are false. Its
JSON SHA-256 is
`c9fe088444086f9224f1b9e63d54da9bc87154b110f58dce338754053108888e`.
The moved replay passed five test methods and Ruff again.

A disposable guard-plus-Elixir tree `70c5e69aa147f82279afc1a75e635bd72ad18dde`
passed the compiled global doc-shard check and full Vitest 1,052/1,052.
Elixir's plan addition conflicts with the current-main Go intent-journal plan
at the same source hunk even without this guard; the disposable resolution
retained both. This is synthetic integration evidence for one of the seven
pending graph migrations. The real-index replay covers all seven guard
states, while a combined seven-head integration against this current main
was not run. No native Windows or hosted CI result is claimed. Exact-head
security review, remote warehouse verification, and CI-S19 queue replacement
follow this receipt.
