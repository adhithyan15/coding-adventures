# Python concurrent graph current-main verification

## Scope and base

This local candidate restacks the Python concurrent owner, bounded history
model, and free-threaded verification work onto live main
`49609ddb118dcbf307b43a9433c5b88abe2f2fb7`. It carries the owner/history
files and the necessary package BUILD, exports, tests, and specification
updates. It does not carry the old branch's `graph.py`, `algorithms.py`, or
`test_graph.py` changes; those remain the versions from the exact current-main
base, except for the one local test annotation needed by strict mypy.

Live main later advanced to `d567eff5d620dd1568469c780c0c2e518c328cbb`.
The exact path comparison against `49609ddb` showed no changes in this
candidate's Python graph package or the scoped Python graph specs/backlog, so
the post-fix evidence remains path-disjoint from that main advance.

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
current-main graph bootstrap test. The annotation was added without changing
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
`UV_CACHE_DIR`, `TMPDIR`, and venv paths under `/dev/shm`. The system regular
interpreter was CPython 3.13.17. No SAT solver was used or needed for these
bounded concurrency checks. No hosted CI result is claimed.
