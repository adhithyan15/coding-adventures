# Python minimum spanning forest verification

Status: **PASS LOCAL; independent Luna re-review passed; PR #23922 open** for the dependent stack
restacked onto exact merged main `e75046b7c5bcb1495150580b219af3fc37c83d26`
(PR #23884 squash merge, 2026-12-28 03:25:38 UTC). The source candidate was
`codex/python-graph-msf-restack@311582a07c92c833e6a1feacd0a901f5371c8294`.
The shared source checkout, index, refs, and `.codex` / shared caches were not
modified; the work and build outputs are under `/dev/shm`.

## Replay provenance

The candidate ancestry is verified as four commits after the old parity PR
head `df93e1101461dbff6f420185e5abf024f2465750`:

- `996485828385e01c76caa9108d1728c46658419f` — specify the MSF behavior.
- `3dc10812d7391b94f95738f48847456b9ade6e6a` — add the API, changelog,
  README, tests, exports, and this receipt.
- `9641be62a124994834f0dd50d87853e3cc2774b8` — freeze result constructor
  inputs and test that protection.
- `311582a07c92c833e6a1feacd0a901f5371c8294` — update endpoint-order docs,
  preserve matrix loop-variable typing, and extend parity and replay tests.

The cumulative binary delta from `df93e110` to `311582a` has SHA-256
`89582aa228dd12740c97451fbd8ea196d01f0f59dbcf09fc046c63b14f371809`.
It was applied to `e75046b7` in an isolated sparse clone. Application was clean
for the package files and DT00 spec. The old backlog row had become stale after
the squash merge, so it was composed on the merged backlog: the Python matrix
parity item now records #23884 as merged, and the MSF item records this local
restack as pending independent review. The merged matrix changelog, receipt,
and 2,048-action corpus remain present. In `graph.py`, the dependent change
only renames two local presence-row variables to satisfy strict MyPy.

## Verification

On Python 3.13.17, the exact restacked source passed the graph test harness:
**165/165 tests**. Ruff check and format check passed. Strict MyPy passed on
`src`; Ruff reports that configured `ANN101` and `ANN102` rules are retired.

The test suite includes the exhaustive MSF edge-subset oracle over all 729 K3
assignments per representation, 120 seeded K4 oracle mutations, and the
merged matrix parity checks, including the replayable 2,048-action binary
corpus. The K3 oracle checks minimum cost and components for absent, zero, and
positive edges, loops, disconnected graphs, and isolates. Connected cases
also check the connected-only MST behavior. Constructor validation covers
mutable input copying, structural invalidity, and rejection of boolean edge
weights and totals.

`uv build` produced both a wheel and source distribution. The wheel was
installed into a fresh target under `/dev/shm` and imported from outside the
source tree. The consumer checked zero-weight edges, disconnected components,
component totals, and the legacy MST disconnected-graph exception for both
representations.

The first wheel build attempt used the full overlay’s default cache and failed
with ENOSPC; it was rerun successfully with `UV_CACHE_DIR` and `TMPDIR` under
`/dev/shm`. No shared-cache result is claimed. The initial independent Luna review found no must-fix issue and flagged direct
constructor acceptance of boolean weights/totals. The constructor and
regression tests now reject those values; Luna re-reviewed the updated source
and receipt and found no must-fix issue.

The oracle is bounded to the stated finite graph state spaces; this is not a
SAT result or proof. Endpoint ordering uses `(module, qualified type name,
repr)`; distinct custom nodes with identical keys have no universal tie order.
PR #23922 is open against main at the recorded base. Its hosted workflows are queued; no hosted result, merge, or package publication is claimed.
