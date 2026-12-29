# Python concurrent graph current-main verification

## Scope and base

This local warehouse restacks the Python concurrent owner, bounded history
model, and free-threaded verification work from candidate
`dc98bd1debee202ad63f02a0dbb72a41707e4cc7` onto durable optional-selector fix
`456694994b60596e862cd8209087fb9a5b6b2021`, which is based on exact main
`b674d4713b34257f629c733c04d2e6391260998f`. The candidate parent
`49609ddb118dcbf307b43a9433c5b88abe2f2fb7` is an ancestor of main.

The restack carries the owner/history files and the necessary package BUILD, exports, tests, and specification
updates. The current-main `graph.py` and `algorithms.py` remain untouched. The only
change to the existing bootstrap test is a local type annotation needed by
strict mypy.

The exact candidate-parent-to-main path comparison showed no changes in the
Python graph package or scoped Python concurrent specs. The shared data
structures backlog did advance, so its row is restated on the current main.
All candidate package source/test blobs except its monolithic changelog match
the historical candidate. The changelog was migrated byte-exactly in separate
`0e7f11dd024` over the selector fix before adding one `CHANGELOG.d` entry.
The tracked aggregate was removed and the local rendered view is ignored.

Current main stores matrix edge presence in a `_present` sidecar. The owner
snapshot copies that sidecar together with matrix cells, node indexes, nodes,
and properties while holding the owner lock. A regression checks a zero-weight
matrix edge through `has_edge`, `edge_weight`, `edges`, `neighbors`, and
`neighbors_weighted` on the detached snapshot.

## Ordinary package gates

On CPython 3.13.17, `code/packages/python/graph/BUILD` passed with fail-fast
execution. It ran the existing repository test-bootstrap graph suite (165
tests) and the concurrent pytest modules (37 tests), for 202 tests total.
Ruff check, Ruff format check, and strict mypy passed. Combined source coverage
was 97% (17 of 634 statements uncovered). This coverage is the measured package
result; it is not a claim that every branch or schedule was exercised.

Strict mypy identified a missing local `dict[int, set[int]]` annotation in the
current-main graph bootstrap test. The candidate annotation was transplanted without changing
the test's behavior. BUILD and BUILD_windows preserve the current-main
bootstrap suite and add the concurrent suites; both scripts now stop on the
first failed command. Windows BUILD was not run on this Linux host.

## Bounded histories and limitations

The independent sequential model runs for adjacency-list and adjacency-matrix
representations. It checks five fixed seeds (`1701`, `8831`, `20261204`,
`0xC0FFEE`, and `91771`) with four calls each, plus a four-call tiny history
whose schedules are enumerated and an impossible-history negative control.
Another model fuzz test uses three explicit byte seeds and 80 replayable native
fuzz iterations. Tests also cover barrier coordination, owner locking,
detached snapshots, and the current-main matrix zero-weight sidecar regression.

Each generated four-call history stamps calls before releasing all workers on
one shared start barrier. Those histories establish overlap and model
compatibility but do not impose response-before-invocation precedence. Only
the separate staggered two-call test checks that real-time ordering rule. This
is bounded test evidence, not a general linearizability proof, race-detector
result, or proof of deadlock freedom.

## Actual free-threaded runtime and installed consumer

The opt-in `BUILD_free_threaded` gate ran on CPython 3.13.17 experimental
free-threading build, Clang 23.1.3. Runtime checks reported
`Py_GIL_DISABLED=1` and `sys._is_gil_enabled() is False`. Its targeted suite
passed 25 tests and deselected 12. This includes the zero-weight matrix
snapshot regression.

The gate built a wheel and installed it non-editably into a separate
CPython 3.13.17t environment. The external consumer confirmed the imported
module was under `site-packages`, checked the runtime remained GIL-disabled
after import, and exercised a detached matrix snapshot containing a
zero-weight edge. Wheel SHA-256:

```text
9d7ed85e9ec2f2bfc3734391d5ab19bead3985a590fd9a678ec4352545c37508
```

Provisioning used uv 0.13.9 with task-local `UV_PYTHON_INSTALL_DIR`,
`UV_CACHE_DIR`, `TMPDIR`, and venv paths under `/dev/shm/py-concurrent-tools`. The system regular
interpreter was CPython 3.13.17. No SAT solver was used or needed for these
bounded concurrency checks. No hosted CI result is claimed.

## Changelog migration and repository integration

The legacy graph `CHANGELOG.md` was sharded byte-exactly in separate commit
`0e7f11dd024` after the spec commit and before the concurrent feature. Its
rendered SHA-256 was `e4b23ba24d8113160639ddd3d19004f9d1a026d7994c137263d56033f5964493`
both before and after migration. The document now has 15 legacy shards, one
new `ConcurrentGraph` shard at rank `00150`, and an ignored local rendered
view. The scoped and global `doc-shard-cli --check` gates, scoped strict
TypeScript compile of the CLI and shard library, and compiled Node CLI check
passed. A broad `npm run build` of human-language-data after isolated `npm ci`
failed in its unbuilt paint-vm-svg sibling; it is not reported as a pass for
this scoped migration.

The regenerated current-stack source-input boundary passed `sync-boundary
--check`; the 210-case corpus validated. The Go `internal/graphdiff` and
`internal/cigates` tests and Python conformance-runner tests (107) passed.
The actual full-checkout Go plan used disposable commit `c52c38b0513b8cae593b75d4b1781f18d3b12bbe`
with tree `ad1724456c5e0e76f7418d6b42bb628e73f1a883`, `-diff-base
456694994b60596e862cd8209087fb9a5b6b2021`, `-validate-build-files`,
and `-detect-languages`. It discovered 6,535 packages, found 15 changed and
262 affected, and passed orphan checks (29 pending repository exemptions).
Neutral `contracts-build-tool-conformance` was selected; optional Dart, Java,
and Kotlin build-tool conformance were not. Comparing the combined selector
fix plus Python change to main selects all lanes because a change to the CI
gate registry deliberately self-tests every gate; that is a one-time selector
fix effect, not the Python-only selection result. The plan was run before the
receipt-only evidence update; the selected source paths are unchanged.

Independent correctness and security review passed at staged tree
`07da8338ef063a40dc3805d925c09f6f7cbd6bce`; warehouse upload remains pending. This local
verification does not claim hosted CI, a native Windows run, a race detector,
or publication.
