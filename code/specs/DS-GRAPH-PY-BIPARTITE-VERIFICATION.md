# Python graph bipartite query: bounded verification

Status: independent final correctness/security review passed exact staged tree
`1fc120744d767d2ee94f5a056e94624af56bc1cb` for warehouse-only delivery.
Implementation commit `5887117aa5f35579d43391db5afe390fe7634639`
passed CI-S19 exact-history/security review and independent fresh remote fetch
at `warehouse/python-graph-bipartite-main`; its tree is the narrow-reviewed
`b84b21281b93b1707ff5512a84b500e377c7d2bf`. Hosted CI and merge remain
pending.

The durable backlog pin and this receipt passed independent exact-tree review
at staged tree `f9d4822eb0c0e9fe4f1c79ccac8c801fe4eb441e` for warehouse-only
delivery. Metadata CI-S19 and final remote verification remain pending.

The main-rooted branch `warehouse/python-graph-bipartite-main` starts at
`main@f8647e056f7717fa5a18a23b6a57d26de046df0d`. Ordinary `graph.py`
`1fb04c6d`, `algorithms.py` `15761443`, and manifests are unchanged. The
query is isolated in `bipartite.py`, exported through `__init__.py`, and both
BUILD recipes append its test. Spec DT00AC was reviewed before source. The
separate changelog migration commit `d57df4d6e5b9455a2225cfafcb4e5d3b8688a6af`
preserves the tracked monolith byte-for-byte: original and ignored rendered
SHA-256 are both
`e4b23ba24d8113160639ddd3d19004f9d1a026d7994c137263d56033f5964493`.
Its complete sim `8eca8e1805251213ab440e38031781ea51aaf908` has reviewed
tree `32e984fef8bb943a646ef12f255c66afbc8c0d70`.

The nine graph-package feature blobs match complete disposable source sim
`a2aec8186d8fa4376fdee38c260dd641f57cd429` at tree
`ff7bc39c6d4be8dd255bc8ab62afdb2ecd28de14`, with actual sim migration
diff-base `8eca8e18`. Production module, export, model test and rank-30 shard
blobs are `2403d809`, `548382b3`, `c7e1dbb9`, `a9c9eaec`. The module only
colors Graph-supplied hash/equality keys with a queue; it leaves Graph and the
separately unreleased `algorithms.py` bridges work unchanged.

The test-owned model stores nodes and unordered edges independently of Graph
reads, then enumerates every two-color assignment. It covers 1,024 simple K5
masks in two registration orders and two representations (4,096 finite
cases), 128 seeds × 24 mutation steps per representation, and a separate
256-byte-seed × 16-step corpus per representation. Seed 91 replayed through
`GRAPH_BIPARTITE_FUZZ_SEED` (log SHA-256 `c346f122`). The same predicate
rejects fabricated skipped, stale-after-write and extra-cycle outcomes.
Direct tests include `None`, distinct unequal keys with equal `repr`,
empty/isolate/disconnected graphs, zero weights, loops and remove/re-add.
A 12,000-node list path exercises nonrecursive depth; matrix finite tests
remain small. A controlled `==` to `!=` mutant failed the finite oracle (exit
1, log SHA-256 `5d75913a`); source and cached bytecode were restored before
final package gates.

On CPython 3.12, the official Linux BUILD passed 165 existing checks and six
new unit tests (log SHA-256
`2f111cde78d0dbd23f735a59a2afded3531d478064777b90c96457c1afe4c219`).
Ruff and MyPy passed (logs `09b7b510` / `71144743`). Combined source-mapped
coverage is 96% overall and 100% of `bipartite.py` (report SHA-256
`5f735188dfc8473fc59d285162d07cb07bce6c7a3537d3e2ca88fcf091c60d27`).
A package-owned script built a wheel, installed it noneditably with
`--no-index --no-deps` into a fresh venv, and ran an isolated consumer that
asserted its import came from that venv. Both representations, `None`,
equal-`repr` unequal labels, zero weights, odd cycles, deletion and loops
passed (log SHA-256
`7b7d90eda8524322d5b31f1a6d6213bc264b357239f58f573edf76ee3436d5b9`).
`BUILD_windows` has the matching test command but was not run on native Windows.

On the exact source sim, compiled scoped/global doc-shard checks passed with
empty SHA-256 `e3b0c442`; CI-S20 had no new violation (log SHA-256
`dacbc68a29739f3adf9c5381d13d7ea3853b0ec54f5099f2ad5ee39b5f643f47`,
with inherited baseline warnings). Source-boundary sync passed (log
`7f18a34b`), and the non-execution build-tool corpus validated 210 cases/328
files (log `7f97a48e`). The exact-stack human-language corpus guard failed
1/4 tests on the inherited engram-docs comment-only mention (log SHA-256
`c224ab70320c4f1aea513e3f2f044881364afde4e6b0a423b50f6b4b6a6f99f4`).
This remains a release hold. A disposable merge sim
`09af2e476bfe267b1801d8d305e8b40565bddf02` with parents exact feature
sim `a2aec818` and independently reviewed remote P0 corpus fix
`62a4ae10442c7fea45c9475d327f90254108954f` had tree `4bedcfc2`;
the bipartite and detector blobs matched their respective parents and the
human corpus guard passed 6/6 (log SHA-256
`d43b6694dc0129163dcda64ef418073b385102b3e0dfed2c9d14bfd0e50419ff`).
That is integration evidence, not an exact-stack or merged-main PASS.

The normal validated feature-only plan on source sim `a2aec818` against its
actual migration parent found 6,538 packages, one changed/206 affected, and
only Windows recipes true among 33 special jobs, orphan checks OK (log/JSON
SHA-256 `daeb9c6c` / `6b1b4cce`). A normal validated combined plan against
fresh `main@f8647e056f7717fa5a18a23b6a57d26de046df0d` found 6,538
packages, two changed/214 affected, and only Windows recipes plus
human-language corpus true (2/33), orphan checks OK (log/JSON SHA-256
`3ab98edb` / `53901890`). These are planner selections, not executed BUILDs
or hosted CI.

After independent remote verification of the implementation, a separate
docs-only sim `2b0abb8fa4f077b295300b0b40f61db6918106ec` used that exact
implementation commit as its parent. Its tree `b57f3e1410a99b6b09b966cf2120b3e5f8fb3b47`
matches the staged backlog and receipt before this plan account. The normal
validated plan discovered 6,538 packages, found no package files changed,
selected no build package and no special job (0/33), and passed orphan checks
(log/JSON SHA-256 `47863903` / `b28c1d24`). This is a planner result, not
an executed BUILD or hosted CI run.

Finite two-coloring can be encoded in SAT, but no solver or certificate ran;
bounded enumeration, replay, byte corpus and depth checks are not an
unbounded proof. The implementation CI-S19 scan yielded only eight generated
Codex author/committer email hits (log SHA-256 `1a0a211c`); private, branch
trigger and open-PR gates passed before the reviewed warehouse upload. PR and
merge remain pending. No second
queue request is made while the P0 corpus request remains open.
