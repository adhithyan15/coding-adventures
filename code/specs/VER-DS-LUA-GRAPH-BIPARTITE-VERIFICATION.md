# Lua graph bipartite verification receipt

Issue: [#24459](https://github.com/adhithyan15/coding-adventures/issues/24459).
Release prerequisites: doc-shard registration guard
`warehouse/doc-shard-registration-guards-main-9119@8172615f` (#24451), the
comment-only corpus guard `warehouse/corpus-comment-only-main@62a4ae10`, and
the ADJ direct-input selector `warehouse/adj-contract-direct-inputs-main-30d5@d9e64c69`.
These are separate queued branches; they are not merged into this release branch.

## Source and bounds

The original base was `main@fbbdceb276c9dcff99cdbaf4def23f58ad13914c`.
It preceded the sanitized, independently reviewed spec `85090c5b97`, byte-exact changelog
migration `1cb117ef88` (tree `9f60a2e2f3`), and feature `cfb421101c`
(tree `6d53170342ac9343084aaeb9528c24065b4f58bc`). Current-main merge
`04ef222932` merged `main@55be222c5aac4c3d18286be45d292f74ed72a3221`
after the feature and has tree `2668e5d5d71880295c1f5d8909985dd0ca05ec00`;
its only change from the feature commit is the unrelated
`code/specs/LANG110-target-manifests.md`. Lua graph source, tests, changelog,
doc-shard registry, CI-S20 policy and baseline, and build-tool registry blobs
are unchanged. The finite-source checks below are evidence for those exact
blobs, not a claim about all future revisions.

The 176-byte historical changelog rendered byte-for-byte from the rank10 and
rank20 migration shards at tree `9f60a2e2f3`; its SHA-256 is
`2373bea6cba8b77c9333e348088a5a1c36e26e774f2ec6d7df64346521332515`.
The feature adds a free rank30 shard, so the current rendered changelog
intentionally differs from that historical hash. The compiled doc-shard
`--check` accepted the current render and all 221 registered plans.

## Package and finite-model evidence

Task-owned Lua 5.4.8 and LuaRocks 3.12.2 ran both package entrypoints, `bash
BUILD` and `bash BUILD_windows`, on the disposable integration tree below.
Both passed the existing graph suite and 3,242 bipartite checks. The new
tests compare both adjacency representations with an independent edge-pair,
color-assignment oracle over every undirected edge subset through four nodes,
including loops (1,099 subsets per representation). A seeded 500-step
add/remove replay per representation carries separate model edges and reports
the seed and operation history on failure. Explicit cases cover empty and
disconnected graphs, `false`/`0`/empty-string labels, zero-weight edges,
odd/even cycles, self-loops, removal/re-addition, deep paths, read-only
snapshots, and neighbor error propagation. A fabricated wrong Boolean is
rejected by the same acceptance predicate.

The installed LuaRocks module has the same SHA-256 as the reviewed source
module (`3f6f86e95a19026ee47b5ce9818ccf114339c9a3da6ad74e4e651bad46651fee`).
An outside-source consumer loaded that installed module and checked a
zero-weight path and odd cycle. LuaCov measured 415 hit and 61 missed source
lines (87.18%); the new query's executable lines were hit, including its
neighbor-error path. This is line coverage, not branch completeness.

Task-owned Z3 4.15.4 ran `tests/check_finite_sat.py` with its Python bindings:
all 1,099 edge subsets through four nodes, including loops, agreed with a
separate brute-force color assignment model. This proves equivalence of the
two finite model encodings only. It does not prove the Lua implementation or
unbounded graph sizes.

## Repository gates and release prerequisites

The exact feature tree was wrapped in local virtual commit `74ef688acf` for
the Git-backed CI-S20 `--rev` check. It passed with no new violations: 688
`CHANGELOG.d` directories, 55 baselined repeated-rank directories and 5,745
baselined monoliths; stale baseline entries emitted warnings. Log SHA-256:
`f054b5b9738a0cb246fa3e627c8b0ee8c1f351419f5d6f525e3f2295fa659cb7`.
The combined integration tree below changes no changelog or CI-S20 policy
input; the current-main merge adds only LANG110. The full 20-minute Git-tree
scan was therefore not duplicated for those trees. CI-S20 policy unit tests
passed 44/44 on the combined tree.

`python3 code/scripts/build_tool_conformance.py sync-boundary --check` passed
on both feature and combined trees. `validate-corpus` passed with 210 cases
and 328 validated files on both. The feature tree's focused corpus-consumer
test exposed the known comment-only Engram mention on the current main line;
the separate P0 corpus prerequisite fixes that test, rather than changing the
Lua branch. The ancestor-valid combined tree passed all six focused corpus
consumer tests.

An initial feature-tree normal plan discovered 6,539 packages and selected
2 changed / 9 affected, but its sparse checkout lacked `code/sites` and three
site packages. That plan is a diagnostic, not release evidence. The
complete-input current Lua release tree `2668e5d5` normal Go plan evaluated
77 Starlark BUILD files, discovered 6,542 packages, passed orphan checks
(29 exemptions), and selected 2 changed / 9 affected packages with
`force=false`. Of all 33 special flags, only `run_build_windows_recipes` and
`run_human_language_corpus` were true; optional Dart, Java and Kotlin
build-tool conformance flags were false. Its plan JSON SHA-256 is
`1a649fc199bc832d474062aa03f1fd052a735e7f9224d8b8d51f1ca570db7b6a`.
The complete-input combined-tree normal Go plan evaluated 77 Starlark BUILD
files, discovered 6,542 packages,
passed orphan checks (29 existing exemptions), and selected 2 changed / 66
affected packages with `force=false`. Of all 33 special `run_*` flags,
`run_build_windows_recipes`, `run_contracts_adj_stdlib`, and
`run_human_language_corpus` were true; optional Dart, Java and Kotlin
build-tool conformance flags were false. Plan JSON SHA-256:
`eba7a71e468c5f9b67ef6621cb3e69160f0bb28aff42237ec04941013a345116`.
The ADJ selection is inherited from the broad `code/scripts/tests/**` input:
it matches the corpus prerequisite's test. The queued ADJ direct-input head
removes that broad path while retaining the four ADJ tests.

A disposable ancestor-valid merge of the Lua feature with guard `8172615f`
produced tree `c1f7d60abc16f6cdb13c6932f311e1731b46a3ce`; merging corpus
`62a4ae10` onto that commit produced tree
`e719e3e33b53027b6679c547c7afa8653d4690c4` in virtual commit
`0307b2b952`. Both merges were conflict-free. On that combined tree, the
compiled global doc-shard `--check`, focused 1,041-test doc-shard Vitest
suite, both Lua BUILD recipes, boundary sync, corpus validation and focused
corpus consumer tests passed. The complete-input one-worker Vitest run on
this exact combined tree finished in 4,841.14 seconds: 255 files passed,
one failed; 5,257 tests passed, one skipped, and one failed. The sole failure
was the committed-corpus `literal-markup.test.ts:167` gate exceeding its
existing 360-second timeout (366.225 seconds reported). The test and corpus
source blobs were unchanged from `main@55be222c`; a Go planner briefly
overlapped the failing test. This is a full-suite failure, not a passing gate.
Full log SHA-256:
`70eaaa393775243a7cc234f79ebf6e5d6202b136cb807be3017070d54da18d6a`.
An isolated rerun at the unchanged timeout with `npx vitest run
tests/literal-markup.test.ts --maxWorkers=1 -t 'THE GATE'` passed: one test
passed and 18 were skipped, with 286.82 seconds of test time and 307.55
seconds total. Log SHA-256:
`bc0df2623dd1a6acce3588b934a1c3fa0d387647c7e12a8c38033ca05dd47c23`.
This bounded result resolves the isolated gate under low contention; it does
not convert the full-suite timeout into a full-suite PASS.

The queued ADJ selector head `d9e64c6973` also merged without conflict onto
`0307b2b952`, producing tree `b42e922a09e5a6f758500cfa55f7c10b7c599fc5`.
For a current-main comparison, the clean merges of release head `04ef222932`
with guard, corpus, and ADJ produced tree
`c9475aa475a492c592136d091c96aba453150a8a`; merging `main@55be222c`
with ADJ alone produced tree `73584f0a9a8c69bb8060bd7c464db798d760fa8e`.
The latter virtual commit `4be8ce7505` is a parent of the former virtual
commit `3dfa54438e`, so Git's merge-base diff excludes the already-landed ADJ
selector. The normal Go plan on `3dfa54438e` against `4be8ce7505` passed:
77 BUILD files, 6,542 packages, 2 changed / 66 affected, orphan checks with
29 exemptions, `force=false`, and only `run_build_windows_recipes` and
`run_human_language_corpus` true among 33 flags. In particular,
`run_contracts_adj_stdlib` and optional build-tool port flags were false.
Plan JSON SHA-256:
`229d91b05086d66d668e5106df4cbefa79cf29fd0d5c7737051a7863c1774199`.
Using the old `main@55be222c` diff base on the post-ADJ tree selected all
33 flags because `ci-gates.json` itself changed; that is the prerequisite's
own release selection, not the Lua change selection after it lands. These
are local merge simulations only; no prerequisite was merged into the Lua
release branch.

## Execution limits

The full repository simulation used a disposable non-cone sparse checkout of
the exact virtual trees. Its initial missing documentation parents, corpus
files, root `.gitignore`/`.gitattributes`, package manifests, Starlark rules
and `code/BUILD-EXEMPTIONS` caused exploratory failures; materializing those
tracked inputs resolved the omissions. An early parallel full Vitest attempt
also hit corpus-walk timeouts while sparse checkout and the CI-S20 Git scan
were competing for CPU and I/O. The complete run used one worker with the
package's original assertion and timeout budgets. These attempts are not
counted as passing gates. Hosted CI, native Windows execution, unbounded
graph correctness, and multithreaded safety remain unverified by this item.
