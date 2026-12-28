# DT00B-PY free-threaded verification profile

## Purpose

This opt-in local profile checks the existing Python `ConcurrentGraph` owner on
an actual CPython 3.13 free-threaded runtime. It adds verification only; the
owner implementation and normal `BUILD` behavior do not change.

## Gate and scope

`BUILD_free_threaded` provisions its interpreter and environment under
`/dev/shm`, then refuses to run unless `sys._is_gil_enabled() is False` and
`sysconfig.get_config_var("Py_GIL_DISABLED") == 1`. It reports runtime version,
implementation, free-threaded build metadata, and GIL state before tests.

The bounded suite runs the existing deterministic owner lock/barrier and
detached snapshot tests, plus bounded sequential-model histories and their
final-snapshot checks, for adjacency-list and adjacency-matrix representations.
The seeded histories use the existing fixed seed set. Every existing worker
join and barrier timeout remains active. The profile is opt-in and does not
affect default CI or ordinary `BUILD`.

Passing establishes only that these finite schedules and histories passed on
the reported local runtime. It is not a proof of general thread safety,
linearizability for all histories, deadlock freedom, a race-detector result, or
hosted CI evidence.

## Local execution record

On CPython 3.13.17 experimental free-threading build (Clang 23.1.3), the gate
reported `Py_GIL_DISABLED=1` and `sys._is_gil_enabled()=False`. The targeted
profile passed 25 checks and deselected 12 other tests; it includes both graph
representations, five mixed-history seeds, join/barrier timeouts, and the
matrix zero-weight presence-sidecar snapshot regression.

The ordinary CPython 3.13.17 package `BUILD` passed Ruff, formatting, strict
mypy, all 165 test-bootstrap graph tests, and 37 concurrent pytest tests. The
combined source coverage was 97%. The build now fails fast and runs both the
current-main bootstrap suite and the concurrent modules; strict mypy exposed a
missing local `dict[int, set[int]]` annotation in the existing graph test, which
was added. A non-editable wheel built from this candidate was installed into a
separate CPython 3.13.17t environment. The consumer verified that the imported
module came from `site-packages`, confirmed `Py_GIL_DISABLED=1` and GIL disabled
after import, and checked a detached matrix snapshot containing a zero-weight
edge. The wheel SHA-256 was
`9d7ed85e9ec2f2bfc3734391d5ab19bead3985a590fd9a678ec4352545c37508`.

The histories include five deterministic seeds and an impossible-history
negative control. Concurrent calls in the ordinary generated histories are
timestamped before one shared start barrier, so they establish overlap and
model compatibility but do not impose response-before-invocation ordering.
Only the separate staggered history checks that real-time constraint. These
finite schedules are not a general linearizability proof, race-detector result,
or hosted CI evidence. Windows BUILD scripts were updated but not run on this
Linux host.
